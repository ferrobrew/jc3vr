//! The frame-time benchmark: render the live game for a while in one render mode and record what
//! every frame cost, for the harness's `benchmark` command (`tools/rendering/benchmark/`).
//!
//! A run applies its mode the way a player would (the debug UI's single-pass button, and FSR and
//! the foveation at their shipped settings), holds the camera at a fixed pose or moves it along a
//! gentle path while the clock and the world run on, waits for the shaders and the render size to
//! apply, warms up, and then records each frame: the frame interval and the always-on frame
//! breakdown's per-thread and per-slot times (`jc3vr_core::frame_timing`), the engine's draw calls
//! and the stereo draw path's submissions, the draw detours' own cost when asked, and the GPU time
//! of each dispatch from timestamp queries (`jc3vr_render::profiler::gpu`). The acknowledgement
//! carries every frame, so the statistics are computed off line. See
//! `docs/mod/testing/benchmark.md`.
//!
//! Threading: [`request()`] and [`tick`] run on the game thread, from the request poll and the top
//! of the game's update. The GPU records arrive from the draw thread through `record_gpu_dispatch`
//! (with the `profiler` feature), and the draw-thread naming through [`note_draw_thread`].

mod ack;
mod request;
mod sample;
pub(crate) mod sampler;

use std::{
    cell::Cell,
    sync::atomic::{AtomicBool, AtomicU64, Ordering},
    time::{Duration, Instant},
};

use jc3vr_core::{
    config::{Parts, Snapshot, lock_parts},
    frame_timing,
    frame_timing::{
        Slot,
        trace::{self, Trace},
    },
    published::Stamp,
};
use jc3vr_render::{
    hooks::{draw_count, graphics_engine::shader},
    probes::{Arming, arm, submission_total},
    profiler::{gpu_samples, gpu_samples::GpuDispatchSample},
    stereo::{single_pass, single_pass::detour_timing, switches::ShaderBuild},
    views::config::VIEWS_CONFIG,
};
use jc3vr_view::{
    fsr::{AntiAliasing, FSR_CONFIG, FsrConfig},
    gpu_passes::{self, GpuPassTotal},
    hooks::camera::config::CAMERA_CONFIG,
    stereo::{
        config::{STEREO_CONFIG, set_single_pass_feature},
        layout,
    },
    vr::{
        FOVEATION_CONFIG, FoveationConfig, FreezeMode, VR_CONFIG, pose_control,
        pose_control::PoseValues,
    },
};
use parking_lot::Mutex;
use windows::{
    Win32::System::Threading::{GetCurrentThread, SetThreadDescription},
    core::HSTRING,
};

pub use crate::testing::benchmark::request::{BenchmarkError, BenchmarkRequest, BenchmarkTable};
use crate::testing::{
    benchmark::{
        ack::{
            ClockPair, Environment, RunTiming, SlotTotal, epoch_seconds, publish, publish_failure,
            slot_totals,
        },
        request::{BenchmarkMode, CameraPath},
        sample::{COLUMN_COUNT, FrameSpan, Reading, frame_row, slot_row},
        sampler::{DrawTaskSamples, Sampler},
    },
    visual::{OrientationOffset, TranslationOffset},
};

/// Queue a benchmark run. One runs at a time; a request while another is queued or running is
/// refused with a failed acknowledgement.
pub fn request(request: BenchmarkRequest) {
    arm(Arming::Benchmark);
    let mut state = STATE.lock();
    if state.pending.is_some() || state.run.is_some() {
        drop(state);
        publish_failure(
            &request,
            "benchmark: another run is queued or running".to_owned(),
        );
        return;
    }
    state.pending = Some(request);
}

/// Advance the queued or running benchmark by one frame. Game thread, once per frame, from the top
/// of the game's update.
pub fn tick() {
    let now = Instant::now();
    let mut state = STATE.lock();
    if state.run.is_none()
        && let Some(request) = state.pending.take()
    {
        match start(&mut state, request.clone(), now) {
            Ok(run) => state.run = Some(run),
            Err(error) => {
                drop(state);
                publish_failure(&request, error);
                return;
            }
        }
    }
    let Some(run) = state.run.as_mut() else {
        return;
    };
    let Some(outcome) = run.advance(now) else {
        return;
    };
    let run = state.run.take().expect("advanced above");
    disarm();
    let restore = run.request.restore;
    match outcome {
        Ok(result) => publish(&run.request, &result),
        Err(error) => publish_failure(&run.request, error),
    }
    if restore {
        restore_config(&mut state);
    }
}

/// File one resolved GPU dispatch with the recording run, if one records. The GPU timestamp lane's
/// dispatch sink, with [`note_gpu_dispatch_dropped`].
#[cfg(feature = "profiler")]
pub(crate) fn record_gpu_dispatch(sample: GpuDispatchSample) {
    if !GPU_RECORDING.load(Ordering::Relaxed) {
        return;
    }
    let mut samples = GPU_SAMPLES.lock();
    if samples.len() < MAX_GPU_DISPATCHES {
        samples.push(sample);
    }
}

/// Count a dispatch whose GPU timestamps were dropped unread.
#[cfg(feature = "profiler")]
pub(crate) fn note_gpu_dispatch_dropped() {
    GPU_DROPPED.fetch_add(1, Ordering::Relaxed);
}

/// Name the draw task's thread while a run is active, once per thread, so the harness can find its
/// CPU time among the process's threads.
pub(crate) fn note_draw_thread() {
    if !NAME_THREADS.load(Ordering::Relaxed) {
        return;
    }
    DRAW_THREAD_NAMED.with(|named| {
        if !named.replace(true) {
            name_current_thread("jc3-draw-task");
        }
    });
}

/// Stop any run, for eject, putting the configuration back.
pub fn shutdown() {
    disarm();
    let mut state = STATE.lock();
    state.pending = None;
    state.run = None;
    restore_config(&mut state);
}

struct State {
    pending: Option<BenchmarkRequest>,
    run: Option<Run>,
    /// The configuration before the first run since the last restoration.
    saved: Option<Snapshot>,
}

static STATE: Mutex<State> = Mutex::new(State {
    pending: None,
    run: None,
    saved: None,
});

static GPU_RECORDING: AtomicBool = AtomicBool::new(false);
static GPU_SAMPLES: Mutex<Vec<GpuDispatchSample>> = Mutex::new(Vec::new());
static GPU_DROPPED: AtomicU64 = AtomicU64::new(0);
static NAME_THREADS: AtomicBool = AtomicBool::new(false);

thread_local! {
    static DRAW_THREAD_NAMED: Cell<bool> = const { Cell::new(false) };
}

/// The most frames and GPU dispatches a run keeps: a minute at well over a hundred frames a second.
const MAX_FRAMES: usize = 20_000;
#[cfg(feature = "profiler")]
const MAX_GPU_DISPATCHES: usize = 60_000;
/// The most timeline events a run keeps: about a minute of frames at a hundred and fifty scopes
/// each and well over a hundred frames a second.
const MAX_TIMELINE_EVENTS: usize = 1_000_000;
/// How long a run may wait for its configuration to apply before it fails.
const SETTLE_TIMEOUT: Duration = Duration::from_secs(90);
/// The frames a run renders under its configuration before it may warm up, past the reload.
const MIN_SETTLE_FRAMES: u32 = 10;

struct Run {
    request: BenchmarkRequest,
    phase: Phase,
    began: Instant,
    /// Whether the run asked for a shader reload, which must complete before it settles.
    reloaded: bool,
    settle_frames: u32,
    settled_after: Duration,
    /// When the camera path's time starts: the warm-up's beginning.
    path_origin: Option<Instant>,
    frames: Vec<[u64; COLUMN_COUNT]>,
    /// Each frame's self time per slot, beside [`Self::frames`].
    slot_frames: Vec<[u64; Slot::COUNT]>,
}

enum Phase {
    Settling,
    WarmingUp { until: Instant },
    Recording(Box<Recording>),
}

/// A recording run's state: the readings it differences, boxed since they are large.
struct Recording {
    started: Instant,
    /// [`Self::started`] on the wall clock: the moment the run's times are reported after.
    origin: Stamp,
    /// The wall clock against the Unix epoch's clock when the recording started.
    clock_start: ClockPair,
    epoch_start: f64,
    first: Reading,
    previous: Reading,
    previous_at: Instant,
    dropped_before: u64,
    sampler: Option<Sampler>,
}

/// What a completed run publishes besides its request.
struct RunResult {
    origin: Stamp,
    frames: Vec<[u64; COLUMN_COUNT]>,
    slot_frames: Vec<[u64; Slot::COUNT]>,
    timeline: Option<Trace>,
    gpu: Vec<GpuDispatchSample>,
    gpu_dropped: u64,
    gpu_passes: Vec<GpuPassTotal>,
    slots: Vec<SlotTotal>,
    environment: Environment,
    timing: RunTiming,
    samples: Option<DrawTaskSamples>,
}

fn start(state: &mut State, request: BenchmarkRequest, now: Instant) -> Result<Run, String> {
    if !jc3vr_core::hooks::in_gameplay() || !jc3vr_view::vr::is_running_published() {
        return Err("benchmark: the game is not in gameplay with a VR session running".to_owned());
    }
    let single_pass_on = request.mode == BenchmarkMode::SinglePass;
    if single_pass_on && layout::probe_if_needed() != layout::Capability::Supported {
        return Err(
            "benchmark: the device does not support single-pass viewport routing".to_owned(),
        );
    }
    {
        let mut config = lock_parts();
        let base = state
            .saved
            .get_or_insert_with(|| Snapshot::of(&config))
            .clone();
        let mut next = base;
        // The foveation as a player runs it and FSR at its shipped settings, whatever the session
        // configured. FSR rather than the shipped choice of anti-aliasing is the baseline, so the
        // suite's variants that turn FSR's parts off measure against FSR running.
        *next.part_mut(&FSR_CONFIG) = FsrConfig {
            antialiasing: AntiAliasing::Fsr,
            ..FsrConfig::new()
        };
        *next.part_mut(&FOVEATION_CONFIG) = FoveationConfig::new();
        set_single_pass_feature(&mut next, single_pass_on);
        request
            .switches
            .apply(&mut next.part_mut(&STEREO_CONFIG).single_pass);
        if let Some(scale) = request.resolution_scale {
            next.part_mut(&VR_CONFIG).resolution_scale = scale;
        }
        if let Some(overlap) = request.overlap_render_update {
            next.part_mut(&VR_CONFIG).overlap_render_update = overlap;
        }
        if let Some(detail_distance) = request.detail_distance {
            next.part_mut(&CAMERA_CONFIG).full_detail_distance = detail_distance;
        }
        if let Some(extra_view) = request.extra_view {
            next.part_mut(&VIEWS_CONFIG).test.enabled = extra_view;
        }
        if let Some(own_models) = request.view_own_models {
            next.part_mut(&VIEWS_CONFIG).own_models = own_models;
        }
        if let Some(shared_world) = request.view_shared_world {
            next.part_mut(&VIEWS_CONFIG).shared_world = shared_world;
        }
        if let Some(effects) = request.view_effects {
            next.part_mut(&VIEWS_CONFIG).test.effects = effects;
        }
        if let Some(large_cache_cores) = request.large_cache_cores {
            next.part_mut(&VR_CONFIG).large_cache_cores = large_cache_cores;
        }
        if let Some(fsr) = request.fsr {
            next.part_mut(&FSR_CONFIG).antialiasing = if fsr {
                AntiAliasing::Fsr
            } else {
                AntiAliasing::Engine
            };
        }
        if request.taa == Some(true) {
            next.part_mut(&FSR_CONFIG).antialiasing = AntiAliasing::Taa;
        }
        if request.antialiasing == Some(false) {
            next.part_mut(&FSR_CONFIG).antialiasing = AntiAliasing::None;
        }
        if let Some(hybrid) = request.fsr_hybrid_velocity {
            next.part_mut(&FSR_CONFIG).hybrid_velocity = hybrid;
        }
        if let Some(jitter) = request.fsr_jitter {
            next.part_mut(&FSR_CONFIG).jitter = jitter;
        }
        if let Some(foveation) = request.foveation {
            next.part_mut(&FOVEATION_CONFIG).enabled = foveation;
        }
        next.part_mut(&VR_CONFIG).freeze_mode = FreezeMode::FullCamera;
        config.restore(&next);
    }
    if request.recapture_camera {
        pose_control::clear();
    }
    if request.install_draw_detours {
        single_pass::ensure_viewport_detours();
    }
    let reloaded = shader::built_with() != Some(ShaderBuild::current());
    if reloaded {
        shader::request_reload();
    }
    NAME_THREADS.store(true, Ordering::Relaxed);
    tracing::info!(
        label = request.label,
        mode = ?request.mode,
        reloaded,
        "benchmark: run started"
    );
    Ok(Run {
        request,
        phase: Phase::Settling,
        began: now,
        reloaded,
        settle_frames: 0,
        settled_after: Duration::ZERO,
        path_origin: None,
        frames: Vec::new(),
        slot_frames: Vec::new(),
    })
}

impl Run {
    /// Advance by the frame that just ended; `Some` once the run is over.
    fn advance(&mut self, now: Instant) -> Option<Result<RunResult, String>> {
        self.drive_camera(now);
        match &mut self.phase {
            Phase::Settling => {
                self.settle_frames += 1;
                if self.settled() {
                    self.settled_after = now - self.began;
                    self.path_origin = Some(now);
                    jc3vr_render::fsr::request_history_reset();
                    gpu_samples::arm(self.request.gpu);
                    gpu_passes::set_armed(self.request.gpu && self.request.gpu_passes);
                    self.phase = Phase::WarmingUp {
                        until: now + Duration::from_secs_f64(self.request.warmup_seconds),
                    };
                } else if now - self.began > SETTLE_TIMEOUT {
                    return Some(Err(format!(
                        "benchmark: the configuration did not apply within {} seconds ({})",
                        SETTLE_TIMEOUT.as_secs(),
                        self.settle_state()
                    )));
                }
                None
            }
            Phase::WarmingUp { until } => {
                if now < *until {
                    return None;
                }
                GPU_SAMPLES.lock().clear();
                GPU_RECORDING.store(self.request.gpu, Ordering::Relaxed);
                gpu_passes::set_recording(self.request.gpu && self.request.gpu_passes);
                detour_timing::set_armed(self.request.detour_timing);
                if self.request.timeline {
                    trace::start(MAX_TIMELINE_EVENTS);
                }
                let origin = Stamp::from_instant(now);
                let reading = read();
                self.phase = Phase::Recording(Box::new(Recording {
                    started: now,
                    origin,
                    clock_start: ClockPair::now(origin),
                    epoch_start: epoch_seconds(),
                    first: reading.clone(),
                    previous: reading,
                    previous_at: now,
                    dropped_before: GPU_DROPPED.load(Ordering::Relaxed),
                    sampler: self.request.sample_draw_task.then(Sampler::start),
                }));
                None
            }
            Phase::Recording(recording) => {
                let Recording {
                    started,
                    origin,
                    clock_start,
                    epoch_start,
                    first,
                    previous,
                    previous_at,
                    dropped_before,
                    sampler,
                } = recording.as_mut();
                let reading = read();
                let frame_ns = duration_ns(now - *previous_at);
                let (_, sim_ticks) = frame_timing::last_frame();
                if self.frames.len() < MAX_FRAMES {
                    let span = FrameSpan {
                        start_ns: Stamp::from_instant(*previous_at)
                            .as_nanos()
                            .saturating_sub(origin.as_nanos()),
                        frame_ns,
                        sim_ticks,
                    };
                    self.frames.push(frame_row(previous, &reading, span));
                    self.slot_frames.push(slot_row(previous, &reading));
                }
                *previous = reading;
                *previous_at = now;
                let elapsed = now - *started;
                if elapsed.as_secs_f64() < self.request.record_seconds {
                    return None;
                }
                GPU_RECORDING.store(false, Ordering::Relaxed);
                gpu_passes::set_recording(false);
                detour_timing::set_armed(false);
                let timeline = self.request.timeline.then(trace::stop);
                let clock_end = ClockPair::now(*origin);
                let samples = sampler.take().and_then(Sampler::finish);
                let slots = slot_totals(first, previous);
                let result = RunResult {
                    origin: *origin,
                    frames: std::mem::take(&mut self.frames),
                    slot_frames: std::mem::take(&mut self.slot_frames),
                    timeline,
                    gpu: std::mem::take(&mut *GPU_SAMPLES.lock()),
                    gpu_dropped: GPU_DROPPED.load(Ordering::Relaxed) - *dropped_before,
                    gpu_passes: gpu_passes::take(),
                    slots,
                    environment: Environment::current(),
                    timing: RunTiming {
                        settle_seconds: self.settled_after.as_secs_f64(),
                        settle_frames: self.settle_frames,
                        reloaded: self.reloaded,
                        record_seconds: elapsed.as_secs_f64(),
                        epoch_start: *epoch_start,
                        epoch_end: epoch_seconds(),
                        clock: [*clock_start, clock_end],
                    },
                    samples,
                };
                Some(Ok(result))
            }
        }
    }

    /// Whether the configuration has applied: the shaders re-created under it if the run asked for
    /// a reload, the single-pass state as asked, the render size taken, and the camera held.
    fn settled(&self) -> bool {
        let single_pass_on = self.request.mode == BenchmarkMode::SinglePass;
        let shaders = !self.reloaded || shader::built_with() == Some(ShaderBuild::current());
        let sps = single_pass::active() == single_pass_on
            && layout::double_wide_active() == single_pass_on;
        let resolution = jc3vr_view::vr::resolution_status();
        let sized = resolution.target.is_none() || resolution.engine == resolution.target;
        let held = pose_control::current_full_camera().is_some();
        self.settle_frames >= MIN_SETTLE_FRAMES && shaders && sps && sized && held
    }

    fn settle_state(&self) -> String {
        let resolution = jc3vr_view::vr::resolution_status();
        format!(
            "shaders current {}, single-pass active {}, double-wide {}, engine size {:?}, target \
             size {:?}, camera held {}",
            shader::built_with() == Some(ShaderBuild::current()),
            single_pass::active(),
            layout::double_wide_active(),
            resolution.engine,
            resolution.target,
            pose_control::current_full_camera().is_some(),
        )
    }

    /// Move the held camera along the run's path, from the pose captured when the hold engaged.
    fn drive_camera(&self, now: Instant) {
        if self.request.camera.is_still() {
            return;
        }
        let Some(base) = pose_control::base() else {
            return;
        };
        let t = self
            .path_origin
            .map_or(0.0, |origin| (now - origin).as_secs_f32());
        pose_control::set_current(camera_target(base, &self.request.camera, t));
    }
}

/// The pose the path puts the camera at `t` seconds after its origin: the base's yaw swung by a
/// sine of `yaw_deg` amplitude, and its position moved by a sine of `forward_m` amplitude along the
/// base's heading in the horizontal plane.
fn camera_target(base: PoseValues, path: &CameraPath, t: f32) -> PoseValues {
    let phase = (std::f32::consts::TAU * t / path.period_seconds).sin();
    let heading = OrientationOffset {
        yaw_deg: base.yaw_deg,
        pitch_deg: 0.0,
        roll_deg: 0.0,
    }
    .quaternion();
    let forward = TranslationOffset {
        right: 0.0,
        up: 0.0,
        forward: path.forward_m * phase,
    }
    .vector();
    PoseValues {
        position: base.position + heading * forward,
        yaw_deg: base.yaw_deg + path.yaw_deg * phase,
        ..base
    }
}

fn read() -> Reading {
    Reading {
        timing: frame_timing::cumulative(),
        engine: draw_count::engine_call_totals(),
        submissions: submission_total(),
        detours: detour_timing::totals(),
        pose_age: jc3vr_view::vr::pose_age_totals(),
    }
}

fn disarm() {
    gpu_samples::arm(false);
    GPU_RECORDING.store(false, Ordering::Relaxed);
    gpu_passes::set_armed(false);
    gpu_passes::set_recording(false);
    NAME_THREADS.store(false, Ordering::Relaxed);
    detour_timing::set_armed(false);
    drop(trace::stop());
}

/// Put back the configuration from before the first run, re-creating the shaders if it differs
/// in what they were built under, and release the held camera.
fn restore_config(state: &mut State) {
    let Some(saved) = state.saved.take() else {
        return;
    };
    saved.restore();
    pose_control::clear();
    if shader::built_with() != Some(ShaderBuild::current()) {
        shader::request_reload();
    }
}

fn duration_ns(d: Duration) -> u64 {
    u64::try_from(d.as_nanos()).unwrap_or(u64::MAX)
}

/// Name the calling thread, which Wine passes on to the host thread's name.
fn name_current_thread(name: &str) {
    // SAFETY: the pseudo-handle names the calling thread, and the string outlives the call.
    if let Err(error) = unsafe { SetThreadDescription(GetCurrentThread(), &HSTRING::from(name)) } {
        tracing::debug!("benchmark: could not name the thread {name}: {error}");
    }
}

#[cfg(test)]
mod tests {
    use glam::Vec3;

    use super::*;

    fn base() -> PoseValues {
        PoseValues {
            position: Vec3::new(10.0, 5.0, -3.0),
            yaw_deg: 90.0,
            pitch_deg: -5.0,
            roll_deg: 0.0,
        }
    }

    #[test]
    fn a_still_path_keeps_the_base() {
        let target = camera_target(base(), &CameraPath::STILL, 3.0);
        assert_eq!(target, base());
    }

    #[test]
    fn the_path_peaks_a_quarter_period_in() {
        let path = CameraPath {
            yaw_deg: 10.0,
            forward_m: 4.0,
            period_seconds: 8.0,
        };
        let target = camera_target(base(), &path, 2.0);
        assert!((target.yaw_deg - 100.0).abs() < 1e-4, "{}", target.yaw_deg);
        assert_eq!(target.pitch_deg, -5.0);
        // Forward at a yaw of 90 degrees about +Y is -X: the forward axis is -Z, turned by the yaw.
        let moved = target.position - base().position;
        assert!((moved.length() - 4.0).abs() < 1e-4, "{moved}");
        assert!(
            moved.y.abs() < 1e-5 && (moved.x + 4.0).abs() < 1e-4,
            "{moved}"
        );
        let back = camera_target(base(), &path, 6.0);
        assert!((back.yaw_deg - 80.0).abs() < 1e-4);
    }
}
