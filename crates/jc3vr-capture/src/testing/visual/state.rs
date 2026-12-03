//! The visual control's state machine: the queued requests, the operation in flight, and the
//! readiness of the completed frames the configuration renders.

use std::{collections::VecDeque, time::Instant};

use jc3vr_core::config::{Invalid, Snapshot};
use jc3vr_render::{
    hooks::graphics_engine::{shader, tone_mapping},
    stereo::single_pass,
    tuning::{RENDER, TaaTuning},
};
use jc3vr_view::vr::{ResolutionProgress, pose_control, pose_control::PoseValues};

use crate::testing::visual::{
    AdvanceOutcome, DiagnosticProfile, EnvironmentControl, EnvironmentError, EnvironmentMetadata,
    EnvironmentRequest, FrameObservation, Mode, MotionRequest, MotionState, PoseEvidence,
    PoseRequest, Request, RequestId, ResultState, TIMEOUT, VisualMetadata, VisualOverrides,
    WorldTimeSnapshot, anchor_matches, environment, headset, pose_matches, publish,
};

pub(super) struct State {
    pub(super) pending: VecDeque<Request>,
    pub(super) saved: Option<Snapshot>,
    /// The temporal resolve's data weights before an override staged others in their place.
    pub(super) shipped_taa: Option<TaaTuning>,
    pub(super) operation: Operation,
    pub(super) mode: Option<Mode>,
    pub(super) visual_overrides: Option<VisualOverrides>,
    pub(super) generation: u64,
    pub(super) ready: bool,
    pub(super) warmup_frames: u32,
    pub(super) completed_frames: u32,
    pub(super) configure_frames: u32,
    pub(super) last_dimensions: Option<(u32, u32)>,
    pub(super) last_frame: Option<i64>,
    pub(super) paused: bool,
    pub(super) frozen: bool,
    pub(super) error: Option<String>,
    pub(super) requested_pose: Option<PoseRequest>,
    pub(super) pose: Option<PoseEvidence>,
    pub(super) requested_motion: Option<MotionRequest>,
    pub(super) motion: Option<MotionState>,
    pub(super) environment: Option<EnvironmentControl>,
}

pub(super) struct Active {
    pub(super) id: RequestId,
    pub(super) started: Instant,
}

pub(super) enum Operation {
    Idle,
    Configuring(Active),
    Restoring(Active),
    RestoreFailed(RequestId),
}

impl Operation {
    pub(super) fn id(&self) -> Option<&RequestId> {
        match self {
            Self::Idle => None,
            Self::Configuring(active) | Self::Restoring(active) => Some(&active.id),
            Self::RestoreFailed(id) => Some(id),
        }
    }

    pub(super) fn is_restoring(&self) -> bool {
        matches!(self, Self::Restoring(_) | Self::RestoreFailed(_))
    }
}

impl State {
    pub(super) const fn new() -> Self {
        Self {
            pending: VecDeque::new(),
            saved: None,
            shipped_taa: None,
            operation: Operation::Idle,
            mode: None,
            visual_overrides: None,
            generation: 0,
            ready: false,
            warmup_frames: 0,
            completed_frames: 0,
            configure_frames: 0,
            last_dimensions: None,
            last_frame: None,
            paused: false,
            frozen: false,
            error: None,
            requested_pose: None,
            pose: None,
            requested_motion: None,
            motion: None,
            environment: None,
        }
    }

    pub(super) fn metadata(&self) -> VisualMetadata {
        VisualMetadata {
            generation: self.generation,
            mode: self.mode,
            profile: if self.mode.is_some() {
                DiagnosticProfile::ControlledV3
            } else {
                DiagnosticProfile::Native
            },
            shader_identity: single_pass::shader_identity::status(),
            visual_overrides: self.visual_overrides,
            shader_build: shader::built_with(),
            ready: self.is_ready(),
            paused: self.paused,
            frozen: self.frozen,
            error: self.error.clone(),
            warmup_frames: self.warmup_frames,
            completed_frames: self.completed_frames,
            configure_frames: self.configure_frames,
            engine_dimensions: self.last_dimensions,
            pose: self.pose.clone(),
            motion: self
                .motion
                .as_ref()
                .map(|motion| motion.metadata(self.last_frame.unwrap_or(0))),
            environment: self
                .environment
                .as_ref()
                .and_then(EnvironmentControl::observed),
            exposure: tone_mapping::applied_exposure(),
            headset: headset::active(),
        }
    }

    pub(super) fn begin_environment(
        &mut self,
        request: EnvironmentRequest,
    ) -> Result<(), EnvironmentError> {
        environment::available()?;
        let saved = match self.environment.as_ref() {
            Some(control) => control.saved(),
            None => WorldTimeSnapshot::capture()?,
        };
        match environment::apply(&request) {
            Ok(observed) => {
                self.record_environment(saved, observed);
                Ok(())
            }
            Err(error) => {
                if self.environment.is_none() {
                    self.environment = Some(EnvironmentControl::pending(saved));
                }
                Err(error)
            }
        }
    }

    pub(super) fn record_environment(
        &mut self,
        saved: WorldTimeSnapshot,
        observed: EnvironmentMetadata,
    ) {
        match self.environment.as_mut() {
            Some(control) => control.update(observed),
            None => self.environment = Some(EnvironmentControl::new(saved, observed)),
        }
    }

    pub(super) fn refresh_environment_observation(&mut self) {
        let Some(control) = self.environment.as_mut() else {
            return;
        };
        let Some(weather_control) = control.observed().map(|observed| observed.weather_control)
        else {
            return;
        };
        if let Some(observed) = environment::observe(weather_control) {
            control.update(observed);
        }
    }

    pub(super) fn environment_restore_target(&self) -> Option<WorldTimeSnapshot> {
        self.environment
            .as_ref()
            .filter(|control| control.needs_restore())
            .map(EnvironmentControl::saved)
    }

    pub(super) fn environment_restored(&mut self, observed: EnvironmentMetadata) {
        if let Some(control) = self.environment.as_mut() {
            control.restored(observed);
        }
    }

    pub(super) fn cleanup_environment(&mut self) -> Option<EnvironmentError> {
        let Some(saved) = self.environment_restore_target() else {
            self.environment = None;
            return None;
        };
        match environment::restore(saved) {
            Ok(_) => {
                self.environment = None;
                None
            }
            Err(error) => Some(error),
        }
    }

    /// Stages the overrides' temporal resolve weights over the data file's, or the file's own when
    /// a later configuration leaves them alone. The weights apply at the next frame, inside the
    /// warm-up.
    pub(super) fn apply_taa_weights(
        &mut self,
        overrides: Option<VisualOverrides>,
    ) -> Result<(), Invalid> {
        let shipped = *self.shipped_taa.get_or_insert_with(|| RENDER.get().taa);
        let wanted = overrides
            .and_then(|overrides| overrides.taa_weights(shipped))
            .unwrap_or(shipped);
        RENDER.replace(RENDER.get().with_taa(wanted))
    }

    /// Puts the data file's own weights back after the overrides.
    pub(super) fn restore_taa_weights(&mut self) {
        if let Some(shipped) = self.shipped_taa.take() {
            let _ = RENDER.replace(RENDER.get().with_taa(shipped));
        }
    }

    pub(super) fn restore_environment_for_end(&mut self) -> Result<(), EnvironmentError> {
        let Some(saved) = self.environment_restore_target() else {
            return Ok(());
        };
        let observed = environment::restore(saved)?;
        self.environment_restored(observed);
        Ok(())
    }

    pub(super) fn complete(&mut self, observed: FrameObservation, paused: bool) {
        if observed.generation != self.generation {
            return;
        }
        if observed.frame_identity.is_some() && observed.frame_identity == self.last_frame {
            return;
        }
        self.last_frame = observed.frame_identity;
        self.paused = paused;
        self.frozen = observed.camera_frozen;
        self.last_dimensions = Some(observed.engine_dimensions);
        let pose = if let Some(requested) = self.requested_pose.as_ref() {
            observed
                .pose
                .clone()
                .filter(|evidence| requested.matches_evidence(evidence))
        } else {
            None
        };
        let matches = observed.frame_identity.is_some()
            && self.mode == Some(observed.mode)
            && observed.single_pass == (observed.mode == Mode::SinglePass)
            && observed.engine_dimensions.0 > 0
            && observed.engine_dimensions.1 > 0
            && observed.engine_dimensions == observed.target_dimensions
            && paused
            && observed.camera_frozen
            && observed.horizon_map_ready
            && observed.shaders_current
            && (self.requested_pose.is_none() || pose.is_some());
        if !matches {
            self.completed_frames = 0;
            self.ready = false;
            self.pose = None;
            return;
        }
        if self.error.is_none() {
            self.completed_frames = self.completed_frames.saturating_add(1);
            self.ready = self.completed_frames >= self.warmup_frames.max(1);
            self.pose = pose;
        } else {
            self.pose = None;
        }
    }

    pub(super) fn complete_motion(
        &mut self,
        request: &MotionRequest,
        observed: FrameObservation,
        rendered: Option<(PoseValues, PoseValues)>,
        paused: bool,
    ) {
        if observed.generation != self.generation {
            return;
        }
        if observed.frame_identity.is_some() && observed.frame_identity == self.last_frame {
            return;
        }
        let running = self.motion.as_ref().is_some_and(MotionState::running);
        let Some(frame_identity) = observed.frame_identity else {
            if running {
                self.fail("visual motion: the completed frame has no rendered stamp".to_owned());
            } else {
                self.completed_frames = 0;
                self.ready = false;
                self.pose = None;
            }
            return;
        };
        let Some((base, applied)) = rendered else {
            if running {
                self.fail(format!(
                    "visual motion: frame {frame_identity} has no rendered camera stamp"
                ));
            } else {
                self.last_frame = Some(frame_identity);
                self.completed_frames = 0;
                self.ready = false;
                self.pose = None;
            }
            return;
        };
        let matches = self.mode == Some(observed.mode)
            && observed.single_pass == (observed.mode == Mode::SinglePass)
            && observed.engine_dimensions.0 > 0
            && observed.engine_dimensions.1 > 0
            && observed.engine_dimensions == observed.target_dimensions
            && paused
            && observed.camera_frozen
            && observed.horizon_map_ready
            && observed.shaders_current;
        if !running {
            if !matches {
                self.last_frame = Some(frame_identity);
                self.completed_frames = 0;
                self.ready = false;
                self.pose = None;
                return;
            }
            if !pose_matches(applied, base) {
                self.fail(format!(
                    "visual motion: warmup frame {frame_identity} did not hold the anchor pose"
                ));
                return;
            }
            self.last_frame = Some(frame_identity);
            self.paused = paused;
            self.frozen = observed.camera_frozen;
            self.last_dimensions = Some(observed.engine_dimensions);
            if self.error.is_some() {
                self.pose = None;
                return;
            }
            self.completed_frames = self.completed_frames.saturating_add(1);
            if self.completed_frames >= self.warmup_frames.max(1) {
                let Some(motion) = self.motion.as_mut() else {
                    return;
                };
                motion.begin(base);
                // The motion's phases then fall on the same FSR jitter offsets in every
                // configuration, for a period that is a whole number of the jitter's sequences
                // (the configs' 120 frames are fifteen of them).
                jc3vr_view::fsr::jitter::reset_phase();
                pose_control::set_current(request.target(base, 0));
                self.pose = Some(request.evidence(base, 0, applied));
                self.ready = true;
            }
            return;
        }
        if !matches {
            self.fail(format!(
                "visual motion: frame {frame_identity} did not complete a matching frame"
            ));
            return;
        }
        let anchor = self
            .motion
            .as_ref()
            .and_then(MotionState::anchor)
            .unwrap_or(base);
        if !anchor_matches(anchor, base) {
            self.fail(format!(
                "visual motion: frame {frame_identity} rendered a different anchor"
            ));
            return;
        }
        let phase = self.motion.as_ref().map(MotionState::phase).unwrap_or(0);
        let outcome = match self
            .motion
            .as_mut()
            .expect("running motion has state")
            .advance(frame_identity, applied)
        {
            Ok(outcome) => outcome,
            Err(error) => {
                self.fail(error.to_string());
                return;
            }
        };
        let AdvanceOutcome::Advanced(next) = outcome else {
            return;
        };
        pose_control::set_current(next);
        self.pose = Some(request.evidence(anchor, phase, applied));
        self.last_frame = Some(frame_identity);
        self.paused = paused;
        self.frozen = observed.camera_frozen;
        self.last_dimensions = Some(observed.engine_dimensions);
        self.completed_frames = self.completed_frames.saturating_add(1);
        self.ready = true;
    }

    pub(super) fn defer_for_pose(&mut self, frame_identity: Option<i64>) {
        self.last_frame = frame_identity;
        self.completed_frames = 0;
        self.ready = false;
        self.pose = None;
    }

    pub(super) fn clear_pose(&mut self) {
        self.requested_pose = None;
        self.pose = None;
        self.requested_motion = None;
        self.motion = None;
    }

    pub(super) fn is_ready(&self) -> bool {
        (self.mode.is_none() || self.ready)
            && !self.operation.is_restoring()
            && self.error.is_none()
            && self.pending.is_empty()
    }

    pub(super) fn is_active(&self) -> bool {
        self.mode.is_some()
    }

    pub(super) fn requires_inline_tail(&self) -> bool {
        self.mode.is_some() || self.operation.is_restoring() || !self.pending.is_empty()
    }

    pub(super) fn contains_id(&self, id: &RequestId) -> bool {
        self.pending.iter().any(|pending| pending.id() == id) || self.operation.id() == Some(id)
    }

    pub(super) fn start(&mut self, operation: Operation) -> Option<(Active, VisualMetadata)> {
        let superseded = self
            .fail_operation("visual control: superseded by another request".to_owned())
            .map(|active| (active, self.metadata()));
        self.operation = operation;
        self.generation += 1;
        self.ready = false;
        self.error = None;
        self.completed_frames = 0;
        self.configure_frames = 0;
        self.last_dimensions = None;
        self.last_frame = None;
        self.pose = None;
        self.requested_motion = None;
        self.motion = None;
        superseded
    }

    pub(super) fn complete_restore(
        &mut self,
        resolution: ResolutionProgress,
        paused: Option<bool>,
        expected_paused: bool,
        frozen: bool,
    ) -> Option<Active> {
        if !matches!(self.operation, Operation::Restoring(_))
            || self.error.is_some()
            || !resolution.settled()
            || paused != Some(expected_paused)
        {
            return None;
        }
        self.saved = None;
        self.paused = expected_paused;
        self.frozen = frozen;
        self.last_dimensions = resolution.engine;
        self.ready = true;
        let Operation::Restoring(active) = std::mem::replace(&mut self.operation, Operation::Idle)
        else {
            unreachable!();
        };
        Some(active)
    }

    pub(super) fn expire(&mut self, now: Instant) -> Option<Active> {
        let error = match &self.operation {
            Operation::Configuring(active) if now.duration_since(active.started) > TIMEOUT => {
                "visual control: timed out waiting for matching completed world frames"
            }
            Operation::Restoring(active) if now.duration_since(active.started) > TIMEOUT => {
                "visual control: timed out waiting for restoration"
            }
            _ => return None,
        };
        self.fail_operation(error.to_owned())
    }

    pub(super) fn fail(&mut self, error: String) {
        let error = match self.cleanup_environment() {
            Some(restore) => format!("{error}; {restore}"),
            None => error,
        };
        self.fail_without_environment_retry(error);
    }

    pub(super) fn fail_without_environment_retry(&mut self, error: String) {
        if let Some(active) = self.fail_operation(error) {
            publish(&active.id, ResultState::Failed, &self.metadata());
        }
    }

    pub(super) fn fail_operation(&mut self, error: String) -> Option<Active> {
        self.ready = false;
        self.error = Some(error);
        self.requested_pose = None;
        self.pose = None;
        self.requested_motion = None;
        self.motion = None;
        pose_control::reset();
        let operation = std::mem::replace(&mut self.operation, Operation::Idle);
        let active = match operation {
            Operation::Configuring(active) => active,
            Operation::Restoring(active) => {
                self.operation = Operation::RestoreFailed(active.id.clone());
                active
            }
            operation => {
                self.operation = operation;
                return None;
            }
        };
        Some(active)
    }
}
