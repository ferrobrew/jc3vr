use std::{
    path::{Path, PathBuf},
    sync::{
        atomic::Ordering,
        mpsc::{Receiver, TryRecvError},
    },
    time::{Duration, Instant},
};

use anyhow::Context as _;
use parking_lot::Mutex;

pub(crate) mod bound_buffer;
mod capture;
pub(crate) mod constants;
pub(crate) mod draw_census;
mod kept_shaders;
mod options;
pub(crate) mod patch_draw;
mod queries;
pub(crate) mod register_probes;
pub(crate) mod resolve_probe;
pub(crate) mod rewrites;
mod sidecar;
pub mod snapshot;
pub(crate) mod stages;
mod sun_probe;
pub(crate) mod types;
pub(crate) mod water_gpu_probe;

use jc3vr_render::{
    image_writer::WriteOutcome,
    probes::{Arming, arm},
};
use jc3vr_view::stereo::{dispatch, dispatch::RenderMode};

pub use crate::harness::options::{CaptureRequest, CascadeScale, SunDepthClip, WaterReflection};
pub(crate) use crate::harness::{
    capture::{capture, eyes_fresh, motion_capture_gate, note_eye},
    queries::*,
};
use crate::harness::{
    sidecar::CaptureSidecar,
    types::{CaptureMetadata, CaptureState, Readiness},
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RequestId(String);

impl RequestId {
    pub fn parse(id: &str) -> Result<Self, &'static str> {
        if id.is_empty() || id.len() > 64 {
            return Err("expected 1–64 ASCII letters, digits, underscores, or hyphens");
        }
        if !id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
        {
            return Err("expected only ASCII letters, digits, underscores, or hyphens");
        }
        Ok(Self(id.to_owned()))
    }

    pub(crate) fn as_str(&self) -> &str {
        &self.0
    }
}

pub fn request(id: RequestId, options: CaptureRequest) {
    if let Err(why) = admissible(&options, false) {
        reject(&id, &why);
        return;
    }
    if options.resolve_eye_camera.is_some() && dispatch::mode() != RenderMode::SinglePass {
        reject(&id, "resolve camera: requires the single-pass mode");
        return;
    }
    if options.cascade_scale.is_some()
        && (dispatch::mode() != RenderMode::Multipass
            || jc3vr_render::stereo::single_pass::shader_identity::status().status != "complete")
    {
        reject(
            &id,
            "cascade treatment: multipass and a complete census required",
        );
        return;
    }
    if let Some(treatment) = options.water_reflection {
        if !treatment.supported(dispatch::mode(), options.water_tess_draw) {
            reject(
                &id,
                "water reflection treatment: incompatible mode or draw selection",
            );
            return;
        }
        let identity = jc3vr_render::stereo::single_pass::shader_identity::status();
        if !identity.requested || identity.status != "complete" {
            reject(
                &id,
                "water reflection treatment: a complete shader identity census is required",
            );
            return;
        }
    }
    request_with_phase(id, None, options);
}

pub fn request_motion(id: RequestId, phase: u32, options: CaptureRequest) {
    if let Err(why) = admissible(&options, true) {
        reject(&id, &why);
        return;
    }
    let Some(period) = crate::testing::visual::motion_period() else {
        reject(
            &id,
            "screenshot harness: motion capture requires an active visual motion",
        );
        return;
    };
    if phase >= period {
        reject(
            &id,
            &format!(
                "screenshot harness: motion capture phase {phase} is outside the active motion \
                 period {period}"
            ),
        );
        return;
    }
    request_with_phase(id, Some(phase), options);
}

/// Whether a request's options can run in this payload: they depend on nothing the request leaves
/// out, and a payload built without the capture-only rewrites carries every rewrite they ask for.
/// `motion` says whether the request captures a motion phase.
fn admissible(options: &CaptureRequest, motion: bool) -> Result<(), String> {
    if let Some(why) = options.conflict(motion) {
        return Err(format!("screenshot options: {why}"));
    }
    if !rewrites::AVAILABLE
        && let Some(option) = options.rewriting_option()
    {
        return Err(format!(
            "screenshot options: {option} needs a payload built with the capture-rewrites feature"
        ));
    }
    Ok(())
}

fn request_with_phase(id: RequestId, target_phase: Option<u32>, options: CaptureRequest) {
    arm(Arming::Capture);
    let Some(folder) = jc3vr_core::config::paths::dir().map(|dir| dir.join("captures")) else {
        tracing::error!("screenshot harness: no configuration directory");
        return;
    };
    let result_path = folder.join(format!("{}.json", id.0));
    if result_path.exists() {
        tracing::warn!(
            "screenshot harness: id {} already has a result; use a unique id",
            id.0
        );
        return;
    }
    let result = readiness();
    let after = frame_identity();
    let mut state = STATE.lock();
    let was_idle = state.active.is_none();
    admit(&mut state, id, folder, after, result, target_phase);
    if was_idle && let Some(active) = state.active.as_mut() {
        active.options = options;
    }
    sync_pending(&state);
}

fn reject(id: &RequestId, error: &str) {
    let Some(folder) = jc3vr_core::config::paths::dir().map(|dir| dir.join("captures")) else {
        tracing::error!("screenshot harness: no configuration directory");
        return;
    };
    let result_path = folder.join(format!("{}.json", id.0));
    if result_path.exists() {
        tracing::warn!(
            "screenshot harness: id {} already has a result; use a unique id",
            id.0
        );
        return;
    }
    if STATE
        .lock()
        .active
        .as_ref()
        .is_some_and(|active| &active.id == id)
    {
        tracing::warn!(
            "screenshot harness: id {} is already outstanding; not overwriting it",
            id.0
        );
        return;
    }
    let result = CaptureMetadata {
        id: id.0.clone(),
        state: CaptureState::Failed,
        readiness: readiness(),
        capture: None,
        error: Some(error.to_owned()),
    };
    publish_logged(&result_path, &result);
}

fn sync_pending(state: &State) {
    let pending = match state.active.as_ref() {
        Some(active) if matches!(active.phase, Phase::Pending) => match active.target_phase {
            Some(phase) => phase,
            None => ANY_PHASE,
        },
        _ => NO_PENDING,
    };
    PENDING_STATE.store(pending, Ordering::Release);
}

fn admit(
    state: &mut State,
    id: RequestId,
    folder: PathBuf,
    after: Option<i64>,
    readiness: Readiness,
    target_phase: Option<u32>,
) {
    let result_path = folder.join(format!("{}.json", id.0));
    let mut result = CaptureMetadata {
        id: id.0.clone(),
        state: CaptureState::Failed,
        readiness,
        capture: None,
        error: None,
    };
    if state.active.as_ref().is_some_and(|active| active.id == id) {
        tracing::warn!(
            "screenshot harness: duplicate outstanding id {} is rejected",
            id.0
        );
        return;
    }
    if state.active.is_some() {
        result.error = Some("screenshot harness: another capture is outstanding".to_owned());
        publish_logged(&result_path, &result);
        return;
    }
    if let Err(error) = std::fs::create_dir_all(&folder) {
        result.error = Some(format!(
            "screenshot harness: creating capture directory: {error}"
        ));
        publish_logged(&result_path, &result);
        return;
    }
    constants::reset();
    resolve_probe::reset();
    state.active = Some(Active {
        id,
        folder,
        started: Instant::now(),
        after,
        phase: Phase::Pending,
        result,
        reported: false,
        target_phase,
        options: CaptureRequest::default(),
        diagnostic_frame: None,
    });
}

pub fn tick() {
    snapshot::tick();
    let latest_readiness = screenshot_wants_eyes().then(readiness);
    let mut state = STATE.lock();
    advance(&mut state, Instant::now(), latest_readiness);
    sync_pending(&state);
}

fn advance(state: &mut State, now: Instant, latest_readiness: Option<Readiness>) {
    let Some(active) = state.active.as_mut() else {
        return;
    };
    if let Phase::Writing(receiver) = &active.phase {
        let outcome = match receiver.try_recv() {
            Ok(outcome) => Some(outcome),
            Err(TryRecvError::Disconnected) => {
                Some(Err("image writer disconnected".to_owned()).into())
            }
            Err(TryRecvError::Empty) => None,
        };
        if let Some(outcome) = outcome {
            if !active.reported {
                let written = CaptureSidecar::take_written(outcome.sidecar);
                if let Some(capture) = &mut active.result.capture
                    && !written.stages.is_empty()
                {
                    capture.stages = written.stages;
                }
                match outcome.result {
                    Ok(_) => {
                        if let Some(capture) = &mut active.result.capture {
                            capture.resolve_inputs = written.resolve_inputs;
                        }
                        let stage_error = active.result.capture.as_ref().is_some_and(|capture| {
                            capture.stages.iter().any(|stage| stage.error.is_some())
                        });
                        if stage_error {
                            active.result.error = Some(
                                "screenshot harness: stage artifact capture or write failed"
                                    .to_owned(),
                            );
                        } else {
                            active.result.state = CaptureState::Completed;
                        }
                    }
                    Err(error) => {
                        fail_unwritten_stages(&mut active.result, &error);
                        active.result.error = Some(error);
                    }
                }
                publish_logged(&active.result_path(), &active.result);
            }
            state.active = None;
            return;
        }
    }
    if !active.reported && now.duration_since(active.started) >= TIMEOUT {
        let pending = matches!(active.phase, Phase::Pending);
        if pending && let Some(latest) = latest_readiness {
            active.result.readiness = latest;
        }
        active.result.state = CaptureState::Failed;
        active.result.error = Some(
            if pending {
                "screenshot harness: timed out waiting for gameplay and a fresh rendered XR pair"
            } else {
                "screenshot harness: timed out waiting for PNG and metadata writes"
            }
            .to_owned(),
        );
        if !pending {
            fail_unwritten_stages(
                &mut active.result,
                "image writer: stage write completion timed out",
            );
        }
        publish_logged(&active.result_path(), &active.result);
        active.reported = true;
        if pending {
            state.active = None;
        }
    }
}

const TIMEOUT: Duration = Duration::from_secs(30);
const NO_PENDING: u32 = u32::MAX;
const ANY_PHASE: u32 = u32::MAX - 1;
static PENDING_STATE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(NO_PENDING);
static STATE: Mutex<State> = Mutex::new(State {
    active: None,
    eyes: [None; 2],
    ordinal: 0,
});

struct State {
    active: Option<Active>,
    eyes: [Option<i64>; 2],
    ordinal: u64,
}

struct Active {
    id: RequestId,
    folder: PathBuf,
    started: Instant,
    after: Option<i64>,
    phase: Phase,
    result: CaptureMetadata,
    reported: bool,
    target_phase: Option<u32>,
    options: CaptureRequest,
    diagnostic_frame: Option<i64>,
}

impl Active {
    fn result_path(&self) -> PathBuf {
        self.folder.join(format!("{}.json", self.id.0))
    }
}

enum Phase {
    Pending,
    Writing(Receiver<WriteOutcome>),
}

fn fail_unwritten_stages(result: &mut CaptureMetadata, error: &str) {
    if let Some(capture) = &mut result.capture {
        for stage in &mut capture.stages {
            if stage.png.is_none() && stage.raw.is_none() && stage.error.is_none() {
                stage.error = Some(format!("screenshot stages: {error}"));
            }
        }
    }
}

pub(crate) fn frame_identity() -> Option<i64> {
    jc3vr_view::vr::capture_views().map(|views| views.predicted_display_time_ns)
}

fn readiness() -> Readiness {
    Readiness {
        gameplay_ready: jc3vr_core::hooks::in_gameplay(),
        xr_session_running: jc3vr_view::vr::is_running_published(),
        xr_frame_rendering: frame_identity().is_some(),
        build_stamp: jc3vr_core::lifecycle::build_stamp(),
    }
}

fn publish_logged(path: &Path, result: &CaptureMetadata) {
    if let Err(error) = publish(path, result) {
        tracing::error!(
            "screenshot harness: publishing {}: {error:#}",
            path.display()
        );
    }
}

fn publish(path: &Path, result: &CaptureMetadata) -> anyhow::Result<()> {
    let temporary = path.with_extension("json.tmp");
    let bytes =
        serde_json::to_vec_pretty(result).context("screenshot harness: serializing result")?;
    std::fs::write(&temporary, bytes).context("screenshot harness: writing result")?;
    std::fs::rename(&temporary, path).context("screenshot harness: publishing result")
}

#[cfg(test)]
mod tests;
