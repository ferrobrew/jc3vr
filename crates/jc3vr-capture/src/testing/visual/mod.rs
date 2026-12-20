use std::{
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

use anyhow::Context as _;
use jc3gi::{clock::Clock, graphics_engine::graphics_engine::GraphicsEngine};
use jc3vr_render::{
    hooks::graphics_engine::config::{EXPOSURE_CONFIG, POST_FX_CONFIG},
    probes::{Arming, arm},
};
use jc3vr_view::{
    fsr::FSR_CONFIG,
    stereo::config::STEREO_CONFIG,
    vr::{FOVEATION_CONFIG, VR_CONFIG},
};
use parking_lot::Mutex;
use serde::Serialize;

pub mod environment;
pub mod explosion;
pub(crate) mod headset;
pub(crate) mod motion;
pub mod overrides;
pub(crate) mod pose;
mod state;

pub use environment::{
    EnvironmentControl, EnvironmentError, EnvironmentMetadata, EnvironmentRequest,
    EnvironmentTable, WorldTimeSnapshot,
};
pub use explosion::{ExplosionError, ExplosionRequest, ExplosionTable, detonate};
use jc3vr_core::{
    clean_view::{CLEAN_VIEW_CONFIG, CleanViewScope},
    config::{ConfigSlot, Parts, Snapshot, lock_parts},
};
use jc3vr_render::{
    hooks::graphics_engine::shader,
    stereo::{single_pass, switches::ShaderBuild},
};
pub use jc3vr_view::stereo::dispatch::RenderMode;
use jc3vr_view::{
    fsr::AntiAliasing,
    stereo::{
        config::{SinglePassConfig, StereoConfig, set_single_pass_feature},
        dispatch, layout,
    },
    vr::{FreezeMode, harness, pose_control},
};
pub use motion::{
    AdvanceOutcome, HISTORY_FRAMES, MotionError, MotionMetadata, MotionRequest, MotionState,
    MotionTable, anchor_matches,
};
pub use overrides::{OverrideError, VisualOverrides, VisualOverridesTable};
pub use pose::{
    AnchorPin, AnchorTable, OrientationOffset, PoseError, PoseEvidence, PoseFrame, PoseRequest,
    PoseTable, PoseTransform, TranslationOffset, pose_frame, pose_matches,
};

use crate::testing::visual::state::{Active, Operation, State};

/// Whether the game is paused, `director.paused` in the settings file, which a capture pins. The
/// directing settings in the tooling layer carry the slot as a child of theirs.
pub static PAUSED: ConfigSlot<bool> = ConfigSlot::new("director.paused");
pub(crate) type Mode = RenderMode;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum DiagnosticProfile {
    Native,
    ControlledV3,
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct VisualMetadata {
    pub generation: u64,
    pub mode: Option<RenderMode>,
    pub profile: DiagnosticProfile,
    pub shader_identity: jc3vr_render::stereo::single_pass::shader_identity::CensusStatus,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub visual_overrides: Option<VisualOverrides>,
    /// The state the live shaders were created under, so a capture shows which creation-time
    /// single-pass rewrites its bytecode carried; `None` when no completed reload established one.
    pub(crate) shader_build: Option<ShaderBuild>,
    pub ready: bool,
    pub paused: bool,
    pub frozen: bool,
    pub error: Option<String>,
    pub warmup_frames: u32,
    pub(crate) completed_frames: u32,
    /// The frames rendered since the configuration started, including those that did not yet match
    /// it (a shader reload, a resize, a pose still applying): how long the switch took to be ready.
    pub(crate) configure_frames: u32,
    pub(crate) engine_dimensions: Option<(u32, u32)>,
    pub pose: Option<PoseEvidence>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub motion: Option<MotionMetadata>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub environment: Option<EnvironmentMetadata>,
    /// The exposure the post chain applied, so captures taken with the engine's own metering can be
    /// checked for one shared exposure.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exposure: Option<f32>,
    /// The headset-like rig substituted for the located views, when a configuration names one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub headset: Option<headset::HeadsetGeometry>,
}

#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
enum ResultState {
    Ready,
    Restored,
    Failed,
}

#[derive(Debug, Serialize)]
struct VisualResult<'a> {
    id: &'a str,
    state: ResultState,
    metadata: &'a VisualMetadata,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(transparent)]
pub struct RequestId(String);

impl RequestId {
    pub fn parse(id: &str) -> Result<Self, &'static str> {
        if id.is_empty() || id.len() > 64 {
            return Err("expected 1-64 ASCII letters, digits, underscores, or hyphens");
        }
        if !id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
        {
            return Err("expected only ASCII letters, digits, underscores, or hyphens");
        }
        Ok(Self(id.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Request {
    Configure {
        id: RequestId,
        mode: Mode,
        warmup_frames: u32,
        pose: Option<PoseRequest>,
        /// The base the full-camera freeze holds, in place of the live camera it would capture.
        anchor: Option<Box<AnchorPin>>,
        motion: Option<MotionRequest>,
        environment: Option<EnvironmentRequest>,
        shader_identity: bool,
        visual_overrides: Option<Box<VisualOverrides>>,
    },
    End {
        id: RequestId,
    },
}

#[derive(Debug, Clone)]
pub(crate) struct FrameObservation {
    pub mode: Mode,
    pub(crate) engine_dimensions: (u32, u32),
    pub(crate) target_dimensions: (u32, u32),
    pub single_pass: bool,
    pub(crate) camera_frozen: bool,
    pub(crate) horizon_map_ready: bool,
    /// Whether the live shaders were created under the state the configuration asks for now.
    pub(crate) shaders_current: bool,
    pub(crate) frame_identity: Option<i64>,
    pub generation: u64,
    pub pose: Option<PoseEvidence>,
}

pub fn enqueue(request: Request) {
    arm(Arming::Capture);
    let mut state = STATE.lock();
    let id = request.id();
    if state.contains_id(id) || result_path(id).is_some_and(|path| path.exists()) {
        tracing::warn!(id = id.0, "visual control: duplicate request id");
        return;
    }
    if state.pending.len() >= MAX_PENDING {
        let mut result = state.metadata();
        result.ready = false;
        result.error = Some("visual control: the request queue is full".to_owned());
        publish(id, ResultState::Failed, &result);
        return;
    }
    state.pending.push_back(request);
}

pub fn has_pending() -> bool {
    !STATE.lock().pending.is_empty()
}

pub fn requires_inline_tail() -> bool {
    let state = STATE.lock();
    state.requires_inline_tail()
}

pub(crate) fn ready() -> bool {
    let state = STATE.lock();
    state.is_ready()
}

pub fn is_active() -> bool {
    STATE.lock().is_active()
}

pub(crate) fn metadata() -> VisualMetadata {
    STATE.lock().metadata()
}

pub(crate) fn motion_period() -> Option<u32> {
    let state = STATE.lock();
    state.mode?;
    state
        .requested_motion
        .as_ref()
        .map(MotionRequest::period_frames)
}

pub(crate) fn capture_phase_due(target: u32) -> bool {
    STATE
        .lock()
        .motion
        .as_ref()
        .is_some_and(|motion| motion.capture_due(target))
}

pub(crate) fn capture_metadata(frame: i64) -> VisualMetadata {
    let state = STATE.lock();
    let Some(motion) = state.motion.as_ref() else {
        return state.metadata();
    };
    let mut metadata = state.metadata();
    metadata.motion = Some(motion.metadata(frame));
    metadata.pose = None;
    if !motion.running() {
        metadata.ready = false;
        return metadata;
    }
    let Some(anchor) = motion.anchor() else {
        metadata.ready = false;
        metadata.error = Some("visual motion: the scheduler has no anchor".to_owned());
        return metadata;
    };
    let Some((base, applied)) = pose_control::rendered_full_camera(frame) else {
        metadata.ready = false;
        metadata.error = Some(format!(
            "visual motion: frame {frame} has no rendered camera stamp"
        ));
        return metadata;
    };
    let phase = motion.phase();
    let expected = motion.request().target(anchor, phase);
    if !anchor_matches(anchor, base) || !pose_matches(applied, expected) {
        metadata.ready = false;
        metadata.error = Some(format!(
            "visual motion: frame {frame} did not render phase {phase}'s pose"
        ));
        return metadata;
    }
    metadata.pose = Some(motion.request().evidence(anchor, phase, applied));
    metadata
}

pub fn process_pending() {
    let mut state = STATE.lock();
    let Some(request) = state.pending.pop_front() else {
        return;
    };
    let previous_error = state.error.is_some();
    let previous_pose = state.requested_pose.is_some();
    let previous_motion = state.requested_motion.is_some();
    let active = Active {
        id: request.id().clone(),
        started: Instant::now(),
    };
    if let Some((active, metadata)) = state.start(match &request {
        Request::Configure { .. } => Operation::Configuring(active),
        Request::End { .. } => Operation::Restoring(active),
    }) {
        publish(&active.id, ResultState::Failed, &metadata);
    }
    match request {
        Request::Configure {
            mode,
            warmup_frames,
            pose,
            anchor,
            motion,
            environment,
            shader_identity,
            visual_overrides,
            ..
        } => {
            let visual_overrides = visual_overrides.map(|overrides| *overrides);
            if let Some(environment) = environment
                && let Err(error) = state.begin_environment(environment)
            {
                state.fail(error.to_string());
                return;
            }
            if state.saved.is_none() {
                state.saved = Some(Snapshot::take());
                pose_control::clear();
            }
            let reset_pose =
                (previous_pose || previous_motion) && (motion.is_some() || pose.is_none());
            if motion.is_some() {
                state.requested_pose = None;
                state.motion = motion.clone().map(MotionState::new);
                state.requested_motion = motion;
            } else {
                state.requested_pose = pose;
                state.requested_motion = None;
                state.motion = None;
            }
            if reset_pose {
                pose_control::reset();
            }
            if let Some(anchor) = anchor {
                pose_control::pin_full_camera(anchor.values());
            }
            let newly_armed = if shader_identity {
                match single_pass::shader_identity::arm_with_detours() {
                    Ok(newly) => newly,
                    Err(why) => {
                        state.fail(format!("shader identity: {why}"));
                        return;
                    }
                }
            } else {
                single_pass::shader_identity::disarm();
                false
            };
            let first = state.mode.is_none();
            let previous_sps = STEREO_CONFIG.lock().single_pass.enabled;
            {
                let mut config = lock_parts();
                // The profile keeps the session's resolution scale, which an earlier
                // configuration's override may have replaced.
                if let Some(saved) = state.saved.as_ref() {
                    config.part_mut(&VR_CONFIG).resolution_scale =
                        saved.part(&VR_CONFIG).resolution_scale;
                }
                apply_profile_with_overrides(&mut config, mode, visual_overrides);
            }
            if let Err(error) = state.apply_taa_weights(visual_overrides) {
                state.fail(format!("visual control: {error}"));
                return;
            }
            // Every configuration accumulates FSR's history from its own warm-up, so modes compared
            // against each other start from the same number of frames.
            jc3vr_render::fsr::request_history_reset();
            state.visual_overrides = visual_overrides;
            headset::set_active(visual_overrides.and_then(|overrides| overrides.headset));
            crate::harness::stages::set_geometry_only(
                visual_overrides.is_some_and(|overrides| overrides.stages.is_some()),
            );
            CLOCK_HELD.store(true, Ordering::Release);
            unsafe {
                if let Some(clock) = Clock::get() {
                    clock.Pause(true);
                }
            }
            state.mode = Some(mode);
            harness::set_visual_active(true);
            dispatch::set_mode(mode);
            state.warmup_frames = warmup_frames;
            single_pass::refresh_config_flags();
            if mode == Mode::SinglePass
                && layout::probe_if_needed() != layout::Capability::Supported
            {
                state.fail(
                    "visual control: the device does not support single-pass viewport routing"
                        .to_owned(),
                );
                return;
            } else if (first
                || previous_error
                || newly_armed
                || previous_sps != (mode == Mode::SinglePass)
                || !shaders_current())
                && let Err(error) = shader::reload_now()
            {
                state.fail(error.to_string());
                return;
            }
            if !shaders_current() {
                state.fail(
                    "visual control: the shaders were not re-created under the requested switches"
                        .to_owned(),
                );
                return;
            }
            if shader_identity && single_pass::shader_identity::status().status != "complete" {
                state.fail("shader identity: shader census is incomplete after reload".to_owned());
            }
        }
        Request::End { .. } => {
            single_pass::shader_identity::disarm();
            if let Err(error) = state.restore_environment_for_end() {
                state.fail_without_environment_retry(error.to_string());
                return;
            }
            state.mode = None;
            harness::set_visual_active(false);
            state.visual_overrides = None;
            headset::set_active(None);
            crate::harness::stages::set_geometry_only(false);
            state.clear_pose();
            CLOCK_HELD.store(false, Ordering::Release);
            dispatch::set_mode(RenderMode::Native);
            state.restore_taa_weights();
            if let Some(saved) = state.saved.as_ref() {
                saved.restore();
                single_pass::refresh_config_flags();
                if let Err(error) = shader::reload_now() {
                    state.fail(error.to_string());
                    return;
                }
                pose_control::clear();
            }
            state.warmup_frames = 1;
        }
    }
}

pub fn frame_complete() {
    let mut state = STATE.lock();
    state.refresh_environment_observation();
    if state.mode.is_none() {
        if matches!(state.operation, Operation::Restoring(_)) {
            let resolution = jc3vr_view::vr::resolution_progress();
            let config = lock_parts();
            let paused = unsafe { Clock::get().map(|clock| clock.m_Stop) };
            if let Some(active) = state.complete_restore(
                resolution,
                paused,
                *config.part(&PAUSED),
                config.part(&VR_CONFIG).freeze_mode != FreezeMode::Off,
            ) {
                let metadata = state.metadata();
                state.environment = None;
                publish(&active.id, ResultState::Restored, &metadata);
            }
        }
        return;
    }
    if matches!(state.operation, Operation::Configuring(_)) {
        state.configure_frames = state.configure_frames.saturating_add(1);
    }
    let resolution = jc3vr_view::vr::resolution_status();
    let frame_identity = (jc3vr_core::hooks::in_gameplay()
        && jc3vr_view::vr::is_running_published())
    .then(jc3vr_view::vr::capture_views)
    .flatten()
    .map(|views| views.predicted_display_time_ns);
    let rendered = frame_identity.and_then(pose_control::rendered_full_camera);
    let live = pose_control::current();
    let paused = unsafe {
        Clock::get().is_some_and(|clock| clock.m_Stop && clock.GetSPF(false) <= Clock::PAUSED_SPF)
    };
    if let Some(request) = state.requested_motion.clone() {
        let observed = FrameObservation {
            mode: dispatch::mode(),
            engine_dimensions: resolution.engine.unwrap_or_default(),
            target_dimensions: resolution.target.unwrap_or_default(),
            single_pass: single_pass::active() && layout::double_wide_active(),
            camera_frozen: live.is_some()
                && VR_CONFIG.query(|config| config.freeze_mode == FreezeMode::FullCamera),
            horizon_map_ready: horizon_map_ready(),
            shaders_current: shaders_current(),
            frame_identity,
            generation: state.generation,
            pose: None,
        };
        state.complete_motion(&request, observed, rendered, paused);
    } else {
        let requested = state.requested_pose.clone();
        let pose = match pose_frame(requested.as_ref(), frame_identity, rendered, live) {
            PoseFrame::NotRequested => None,
            PoseFrame::Defer => {
                state.defer_for_pose(frame_identity);
                return;
            }
            PoseFrame::Apply(target) => {
                pose_control::set_current(target);
                state.defer_for_pose(frame_identity);
                return;
            }
            PoseFrame::Observed(evidence) => Some(evidence),
        };
        let observed = FrameObservation {
            mode: dispatch::mode(),
            engine_dimensions: resolution.engine.unwrap_or_default(),
            target_dimensions: resolution.target.unwrap_or_default(),
            single_pass: single_pass::active() && layout::double_wide_active(),
            camera_frozen: live.is_some()
                && VR_CONFIG.query(|config| config.freeze_mode == FreezeMode::FullCamera),
            horizon_map_ready: horizon_map_ready(),
            shaders_current: shaders_current(),
            frame_identity,
            generation: state.generation,
            pose,
        };
        state.complete(observed, paused);
    }
    if state.ready && matches!(state.operation, Operation::Configuring(_)) {
        let Operation::Configuring(active) =
            std::mem::replace(&mut state.operation, Operation::Idle)
        else {
            unreachable!();
        };
        publish(&active.id, ResultState::Ready, &state.metadata());
    }
}

pub fn tick() {
    let mut state = STATE.lock();
    if let Some(active) = state.expire(Instant::now()) {
        if let Some(error) = state.cleanup_environment() {
            tracing::warn!("{error}");
        }
        pose_control::reset();
        publish(&active.id, ResultState::Failed, &state.metadata());
    }
}

pub(crate) fn clock_held() -> bool {
    CLOCK_HELD.load(Ordering::Acquire)
}

pub fn shutdown() {
    single_pass::shader_identity::disarm();
    headset::set_active(None);
    crate::harness::stages::set_geometry_only(false);
    CLOCK_HELD.store(false, Ordering::Release);
    let mut state = STATE.lock();
    while let Some(request) = state.pending.pop_front() {
        let mut metadata = state.metadata();
        metadata.ready = false;
        metadata.error = Some("visual control: the payload is shutting down".to_owned());
        publish(request.id(), ResultState::Failed, &metadata);
    }
    if let Some(error) = state.cleanup_environment() {
        tracing::warn!("{error}");
    }
    state.restore_taa_weights();
    if let Some(saved) = state.saved.take() {
        saved.restore();
        pose_control::clear();
    }
    state.mode = None;
    harness::set_visual_active(false);
    state.clear_pose();
    dispatch::set_mode(RenderMode::Native);
    state.ready = false;
    state.fail_without_environment_retry("visual control: the payload is shutting down".to_owned());
    state.operation = Operation::Idle;
}

const MAX_PENDING: usize = 16;
const TIMEOUT: Duration = Duration::from_secs(60);

static CLOCK_HELD: AtomicBool = AtomicBool::new(false);
static STATE: Mutex<State> = Mutex::new(State::new());

impl Request {
    fn id(&self) -> &RequestId {
        match self {
            Self::Configure { id, .. } | Self::End { id } => id,
        }
    }
}

/// Whether both horizon-map slices are loaded for both frame parities.
///
/// The engine keeps two asynchronously loaded slices per parity and stages them as the two
/// `m_HorizonMaps` entries. While one slice is still loading it substitutes the other for both
/// entries (or the fallback texture when neither is loaded), so a capture taken then shades the sky
/// differently from one taken after the load completes. Two distinct, non-fallback maps are the
/// settled state; the blend time is deliberately not consulted because it is legitimately zero at
/// an exact slice boundary.
fn horizon_maps_ready<T: Copy + PartialEq>(
    enabled: bool,
    fallback: Option<T>,
    maps: [[Option<T>; 2]; 2],
) -> bool {
    if !enabled {
        return true;
    }
    let Some(fallback) = fallback else {
        return false;
    };
    (0..2).all(|parity| {
        let (Some(map0), Some(map1)) = (maps[0][parity], maps[1][parity]) else {
            return false;
        };
        map0 != fallback && map1 != fallback && map0 != map1
    })
}

/// The live [`horizon_maps_ready`] state, read from the engine's shadow manager.
fn horizon_map_ready() -> bool {
    let Some(engine) = (unsafe { GraphicsEngine::get() }) else {
        return false;
    };
    let Some(shadow) = (unsafe { engine.m_ShadowManager.as_ref() }) else {
        return false;
    };
    let present = |pointer: *mut jc3gi::graphics_engine::texture::Texture| {
        (!pointer.is_null()).then_some(pointer)
    };
    horizon_maps_ready(
        shadow.m_EnableHorizonMapping,
        present(shadow.m_HorizonMapFallback),
        [
            [
                present(shadow.m_HorizonMaps[0][0]),
                present(shadow.m_HorizonMaps[0][1]),
            ],
            [
                present(shadow.m_HorizonMaps[1][0]),
                present(shadow.m_HorizonMaps[1][1]),
            ],
        ],
    )
}

/// Whether the live shaders were created under the state the configuration asks for now: a
/// configuration that changes a creation-time rewrite (a single-pass switch that rebuilds shaders,
/// or the mode itself) is not captured until a reload has re-created the shader set under it.
fn shaders_current() -> bool {
    shader::built_with() == Some(ShaderBuild::current())
}

fn apply_profile_with_overrides(
    config: &mut impl Parts,
    mode: Mode,
    overrides: Option<VisualOverrides>,
) {
    apply_profile(config, mode);
    if let Some(overrides) = overrides {
        overrides.apply(config);
    }
}

/// The controlled capture profile: everything that varies with time, input, or the headset is
/// pinned or off, and every scene effect the game ships with stays on, so a capture exercises the
/// shaders a player sees. Bloom, the sun halo, ambient occlusion, screen-space reflections, and
/// global illumination all run; skipping the bloom would leave the composite reading bloom textures
/// nothing refreshes, whose contents depend on the previous capture set.
fn apply_profile(config: &mut impl Parts, mode: Mode) {
    *config.part_mut(&PAUSED) = true;
    let clean_view = config.part_mut(&CLEAN_VIEW_CONFIG);
    clean_view.on = true;
    clean_view.scope = CleanViewScope::Everything;
    let vr = config.part_mut(&VR_CONFIG);
    vr.freeze_mode = FreezeMode::FullCamera;
    vr.native_resolution = true;
    config.part_mut(&FSR_CONFIG).antialiasing = AntiAliasing::Engine;
    config.part_mut(&FOVEATION_CONFIG).enabled = false;
    let exposure = config.part_mut(&EXPOSURE_CONFIG);
    exposure.force = true;
    exposure.forced_value = 0.11;
    let post_fx = config.part_mut(&POST_FX_CONFIG);
    post_fx.skip_motion_blur = true;
    post_fx.skip_motion_blur_recon = true;
    post_fx.skip_dof = false;
    post_fx.dof_no_reproject = true;
    post_fx.skip_fade = true;
    post_fx.skip_glare = false;
    post_fx.skip_player_damage = true;
    post_fx.skip_sun_halo = false;
    post_fx.skip_histogram = true;
    // Every mode states single-pass explicitly: the isolated eyes and multipass turn the group off,
    // whatever the defaults are, and single-pass turns it on over the default production switches.
    // The sun-shadow switches and the near-eye stipple are put back at the shipped values too, so an
    // override of them lasts exactly as long as the configuration that names it.
    let shipped = StereoConfig::new();
    let stereo = config.part_mut(&STEREO_CONFIG);
    stereo.single_pass = SinglePassConfig::new();
    stereo.shadow_anchor_to_fit = shipped.shadow_anchor_to_fit;
    stereo.shadow_fit_unpadded = shipped.shadow_fit_unpadded;
    stereo.shadow_update_every_frame = shipped.shadow_update_every_frame;
    stereo.near_stipple = shipped.near_stipple;
    set_single_pass_feature(config, mode == Mode::SinglePass);
}

fn result_path(id: &RequestId) -> Option<std::path::PathBuf> {
    jc3vr_core::config::paths::dir().map(|dir| dir.join("visual").join(format!("{}.json", id.0)))
}

fn publish(id: &RequestId, state: ResultState, metadata: &VisualMetadata) {
    let Some(path) = result_path(id) else {
        tracing::error!("visual control: no configuration directory for the result");
        return;
    };
    let result = VisualResult {
        id: &id.0,
        state,
        metadata,
    };
    if let Err(error) = write_result(&path, &result) {
        tracing::error!(path = %path.display(), "visual control: {error:#}");
    }
}

fn write_result(path: &Path, result: &VisualResult<'_>) -> anyhow::Result<()> {
    let parent = path
        .parent()
        .context("visual control: the result has no parent directory")?;
    std::fs::create_dir_all(parent).context("visual control: create the result directory")?;
    let temporary = path.with_extension("json.tmp");
    let bytes = serde_json::to_vec_pretty(result).context("visual control: encode the result")?;
    std::fs::write(&temporary, bytes).context("visual control: write the temporary result")?;
    std::fs::rename(&temporary, path).context("visual control: publish the result")?;
    Ok(())
}

#[cfg(test)]
mod tests;
