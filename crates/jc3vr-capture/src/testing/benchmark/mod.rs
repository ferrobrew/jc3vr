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

mod request;
mod sample;
pub(crate) mod sampler;

use std::{
    cell::Cell,
    collections::HashMap,
    path::Path,
    sync::atomic::{AtomicBool, AtomicU64, Ordering},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use anyhow::Context as _;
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
    hooks::{
        draw_count,
        graphics_engine::{post::post_effects::vr_forces_blurs_off, shader},
    },
    probes::{Arming, arm, submission_total},
    profiler::{
        gpu_samples,
        gpu_samples::{GPU_SEAM_NAMES, GpuDispatchSample},
    },
    stereo::{single_pass, single_pass::detour_timing, switches::ShaderBuild},
};
use jc3vr_view::{
    fsr::{AntiAliasing, FSR_CONFIG, FsrConfig},
    gpu_passes::{self, GpuPassLabel, GpuPassTotal},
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
use serde::Serialize;
use windows::{
    Win32::System::Threading::{GetCurrentThread, SetThreadDescription},
    core::HSTRING,
};

pub use crate::testing::benchmark::request::{BenchmarkError, BenchmarkRequest, BenchmarkTable};
use crate::testing::{
    benchmark::{
        request::{BenchmarkMode, CameraPath},
        sample::{COLUMN_COUNT, COLUMNS, FrameSpan, Reading, frame_row, slot_row},
        sampler::{DrawTaskSamples, Sampler},
    },
    visual::{OrientationOffset, TranslationOffset, overrides::SinglePassOverrides},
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

#[derive(Serialize)]
struct SlotTotal {
    name: &'static str,
    kind: &'static str,
    self_us: u64,
    calls: u64,
}

fn slot_totals(first: &Reading, last: &Reading) -> Vec<SlotTotal> {
    Slot::ALL
        .iter()
        .map(|&slot| SlotTotal {
            name: slot.name(),
            kind: slot.kind().name(),
            self_us: last.timing.slot_since(&first.timing, slot) / 1000,
            calls: last.timing.calls_since(&first.timing, slot),
        })
        .collect()
}

/// The state a run measured under, read when it finished.
#[derive(Serialize)]
struct Environment {
    build: &'static str,
    profiler_feature: bool,
    single_pass_active: bool,
    double_wide_active: bool,
    com_detours_installed: bool,
    blurs_forced_off: bool,
    engine_size: Option<(u32, u32)>,
    target_size: Option<(u32, u32)>,
    resolution_scale: f32,
    native_resolution: bool,
    fsr_enabled: bool,
    /// The anti-aliasing resolve in use (`fsr.antialiasing`).
    antialiasing: AntiAliasing,
    fsr_hybrid_velocity: bool,
    fsr_jitter: bool,
    foveation_enabled: bool,
    overlap_render_update: bool,
    /// The cores `vr.large_cache_cores` narrowed the process to, if it did.
    large_cache_mask: Option<u64>,
    clock_pair_ns: f64,
}

impl Environment {
    fn current() -> Self {
        let resolution = jc3vr_view::vr::resolution_status();
        let (resolution_scale, native_resolution, overlap) = VR_CONFIG.query(|vr| {
            (
                vr.resolution_scale,
                vr.native_resolution,
                vr.overlap_render_update,
            )
        });
        let fsr = *FSR_CONFIG.lock();
        let foveation = FOVEATION_CONFIG.lock().enabled;
        Self {
            build: if cfg!(debug_assertions) {
                "debug"
            } else {
                "release"
            },
            profiler_feature: cfg!(feature = "profiler"),
            single_pass_active: single_pass::active(),
            double_wide_active: layout::double_wide_active(),
            com_detours_installed: single_pass::com_detours_installed(),
            blurs_forced_off: vr_forces_blurs_off(),
            engine_size: resolution.engine,
            target_size: resolution.target,
            resolution_scale,
            native_resolution,
            fsr_enabled: fsr.antialiasing == AntiAliasing::Fsr,
            antialiasing: fsr.antialiasing,
            fsr_hybrid_velocity: fsr.hybrid_velocity,
            fsr_jitter: fsr.jitter,
            foveation_enabled: foveation,
            overlap_render_update: overlap,
            large_cache_mask: jc3vr_core::cpu_placement::applied_mask().map(|mask| mask as u64),
            clock_pair_ns: detour_timing::clock_pair_ns(10_000),
        }
    }
}

#[derive(Serialize)]
struct RunTiming {
    settle_seconds: f64,
    settle_frames: u32,
    reloaded: bool,
    record_seconds: f64,
    /// The recording's start and end as seconds since the Unix epoch, for matching samples taken
    /// outside the process.
    epoch_start: f64,
    epoch_end: f64,
    /// The wall clock the run's times are on against the Unix epoch's, read together at the
    /// recording's start and end, for placing the run against samples taken outside the process.
    clock: [ClockPair; 2],
}

/// One reading of the wall clock ([`Stamp`]) and the system clock, taken back to back.
#[derive(Clone, Copy, Serialize)]
struct ClockPair {
    /// Nanoseconds after the recording's origin.
    after_origin_ns: i64,
    /// Seconds since the Unix epoch.
    epoch: f64,
}

impl ClockPair {
    fn now(origin: Stamp) -> Self {
        let stamp = Stamp::now();
        Self {
            after_origin_ns: after(origin, stamp),
            epoch: epoch_seconds(),
        }
    }
}

#[derive(Serialize)]
struct RequestEcho<'a> {
    mode: BenchmarkMode,
    warmup_seconds: f64,
    record_seconds: f64,
    resolution_scale: Option<f32>,
    gpu: bool,
    gpu_passes: bool,
    detour_timing: bool,
    sample_draw_task: bool,
    timeline: bool,
    install_draw_detours: bool,
    switches: &'a SinglePassOverrides,
    overlap_render_update: Option<bool>,
    fsr: Option<bool>,
    taa: Option<bool>,
    antialiasing: Option<bool>,
    fsr_hybrid_velocity: Option<bool>,
    fsr_jitter: Option<bool>,
    foveation: Option<bool>,
    large_cache_cores: Option<bool>,
    camera: CameraPath,
}

impl<'a> From<&'a BenchmarkRequest> for RequestEcho<'a> {
    fn from(request: &'a BenchmarkRequest) -> Self {
        Self {
            mode: request.mode,
            warmup_seconds: request.warmup_seconds,
            record_seconds: request.record_seconds,
            resolution_scale: request.resolution_scale,
            gpu: request.gpu,
            gpu_passes: request.gpu_passes,
            detour_timing: request.detour_timing,
            sample_draw_task: request.sample_draw_task,
            timeline: request.timeline,
            install_draw_detours: request.install_draw_detours,
            switches: &request.switches,
            overlap_render_update: request.overlap_render_update,
            fsr: request.fsr,
            taa: request.taa,
            antialiasing: request.antialiasing,
            fsr_hybrid_velocity: request.fsr_hybrid_velocity,
            fsr_jitter: request.fsr_jitter,
            foveation: request.foveation,
            large_cache_cores: request.large_cache_cores,
            camera: request.camera,
        }
    }
}

#[derive(Serialize)]
struct GpuRecords<'a> {
    seams: [&'static str; GPU_SEAM_NAMES.len()],
    columns: Vec<String>,
    /// One row per dispatch, in microseconds; -1 for a value that was not measured. The CPU times
    /// are after the recording's origin and the GPU times after the first dispatch's GPU begin, on
    /// the GPU's own clock.
    dispatches: Vec<Vec<i64>>,
    dropped: u64,
    /// Each dispatch's GPU time per pass, detail, and hole, when the run timed them: the labels,
    /// and one row per dispatch in [`Self::dispatches`]'s order, in microseconds, -1 for a label
    /// the dispatch did not draw.
    #[serde(skip_serializing_if = "Option::is_none")]
    pass_frames: Option<PassFrames>,
    /// Each render pass's and detail's GPU time over the recording, when the run timed them.
    #[serde(skip_serializing_if = "Option::is_none")]
    passes: Option<&'a [GpuPassTotal]>,
}

#[derive(Serialize)]
struct BenchmarkAck<'a> {
    id: &'a str,
    state: &'static str,
    error: Option<String>,
    label: &'a str,
    request: RequestEcho<'a>,
    #[serde(skip_serializing_if = "Option::is_none")]
    environment: Option<&'a Environment>,
    #[serde(skip_serializing_if = "Option::is_none")]
    timing: Option<&'a RunTiming>,
    columns: &'static [&'static str],
    frames: Vec<&'a [u64]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    frame_slots: Option<FrameSlots>,
    #[serde(skip_serializing_if = "Option::is_none")]
    gpu: Option<GpuRecords<'a>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    timeline: Option<Timeline>,
    slots: &'a [SlotTotal],
    #[serde(skip_serializing_if = "Option::is_none")]
    draw_task_samples: Option<&'a DrawTaskSamples>,
}

#[derive(Serialize)]
struct PassFrames {
    /// Each label as `[kind, name]`, `kind` being `render_pass`, `detail`, or `gap`.
    labels: Vec<[&'static str; 2]>,
    rows: Vec<Vec<i64>>,
}

#[derive(Serialize)]
struct FrameSlots {
    /// The slots any frame of the run spent time in.
    columns: Vec<&'static str>,
    /// One row per frame in the frame table's order, each slot's self time in microseconds.
    rows: Vec<Vec<u64>>,
}

#[derive(Serialize)]
struct Timeline {
    /// The slot names the events index, in `Slot::ALL`'s order.
    slots: Vec<&'static str>,
    /// The threads the events index, as `[Windows thread ID, class]`: one entry per thread and
    /// class it closed scopes under.
    threads: Vec<(u32, &'static str)>,
    /// One row per closed scope or interval: `[slot, thread, start_us, length_us]`, the start
    /// after the recording's origin, the length with the scopes nested in it.
    events: Vec<[i64; 4]>,
    dropped: u64,
}

fn us(ns: i64) -> i64 {
    (ns + 500).div_euclid(1000)
}

/// Nanoseconds from `origin` to `stamp`, negative when `stamp` is earlier.
fn after(origin: Stamp, stamp: Stamp) -> i64 {
    let ns = |stamp: Stamp| i64::try_from(stamp.as_nanos()).unwrap_or(i64::MAX);
    ns(stamp).saturating_sub(ns(origin))
}

fn gpu_records<'a>(
    samples: &[GpuDispatchSample],
    origin: Stamp,
    dropped: u64,
    passes: Option<&'a [GpuPassTotal]>,
) -> GpuRecords<'a> {
    let mut columns: Vec<String> = ["lane", "span_us", "idle_before_us", "submit_us"]
        .iter()
        .map(|c| (*c).to_owned())
        .collect();
    columns.extend(GPU_SEAM_NAMES.iter().map(|seam| format!("{seam}_us")));
    columns.extend(
        ["cpu_begin_us", "cpu_end_us", "gpu_begin_us", "gpu_end_us"]
            .iter()
            .map(|c| (*c).to_owned()),
    );
    let gpu_origin = samples.first().map_or(0, |sample| sample.gpu_begin_ns);
    let dispatches = samples
        .iter()
        .map(|sample| {
            let mut row = vec![
                i64::from(sample.lane),
                us(sample.span_ns),
                sample.idle_before_ns.map_or(-1, us),
                us(sample.submit_ns),
            ];
            row.extend(sample.seams_ns.iter().map(|ns| ns.map_or(-1, us)));
            row.extend([
                us(after(origin, sample.cpu_begin)),
                us(after(origin, sample.cpu_end)),
                us(sample.gpu_begin_ns - gpu_origin),
                us(sample.gpu_end_ns - gpu_origin),
            ]);
            row
        })
        .collect();
    GpuRecords {
        seams: GPU_SEAM_NAMES,
        columns,
        dispatches,
        dropped,
        pass_frames: passes.map(|_| pass_frames(samples)),
        passes,
    }
}

/// The per-dispatch pass table: a column per label any dispatch timed, in the order first seen.
fn pass_frames(samples: &[GpuDispatchSample]) -> PassFrames {
    let mut labels: Vec<GpuPassLabel> = Vec::new();
    let mut index: HashMap<GpuPassLabel, usize> = HashMap::new();
    for (label, _) in samples.iter().flat_map(|sample| &sample.passes) {
        index.entry(*label).or_insert_with(|| {
            labels.push(*label);
            labels.len() - 1
        });
    }
    let rows = samples
        .iter()
        .map(|sample| {
            let mut row = vec![-1; labels.len()];
            for (label, ns) in &sample.passes {
                let cell = &mut row[index[label]];
                // A label drawn twice in one dispatch sums.
                *cell = (*cell).max(0) + ns;
            }
            row.iter()
                .map(|&ns| if ns < 0 { -1 } else { us(ns) })
                .collect()
        })
        .collect();
    PassFrames {
        labels: labels.iter().map(|label| label.wire()).collect(),
        rows,
    }
}

/// The per-frame slot table, keeping the slots any frame spent time in.
fn frame_slots(rows: &[[u64; Slot::COUNT]]) -> FrameSlots {
    let used: Vec<usize> = (0..Slot::COUNT)
        .filter(|&slot| rows.iter().any(|row| row[slot] != 0))
        .collect();
    FrameSlots {
        columns: used.iter().map(|&slot| Slot::ALL[slot].name()).collect(),
        rows: rows
            .iter()
            .map(|row| used.iter().map(|&slot| row[slot]).collect())
            .collect(),
    }
}

fn timeline(trace: &Trace, origin: Stamp) -> Timeline {
    let mut threads: Vec<(u32, &'static str)> = Vec::new();
    let mut index: HashMap<(u32, usize), usize> = HashMap::new();
    let events = trace
        .events
        .iter()
        .map(|event| {
            let key = (event.thread_id, event.class.index());
            let thread = *index.entry(key).or_insert_with(|| {
                threads.push((event.thread_id, event.class.name()));
                threads.len() - 1
            });
            [
                event.slot.index() as i64,
                thread as i64,
                us(after(origin, event.start)),
                us(i64::try_from(event.elapsed_ns).unwrap_or(i64::MAX)),
            ]
        })
        .collect();
    Timeline {
        slots: Slot::ALL.iter().map(|slot| slot.name()).collect(),
        threads,
        events,
        dropped: trace.dropped,
    }
}

fn publish(request: &BenchmarkRequest, result: &RunResult) {
    let ack = BenchmarkAck {
        id: request.id.as_str(),
        state: "completed",
        error: None,
        label: &request.label,
        request: request.into(),
        environment: Some(&result.environment),
        timing: Some(&result.timing),
        columns: &COLUMNS,
        frames: result.frames.iter().map(|row| row.as_slice()).collect(),
        frame_slots: Some(frame_slots(&result.slot_frames)),
        gpu: request.gpu.then(|| {
            gpu_records(
                &result.gpu,
                result.origin,
                result.gpu_dropped,
                request.gpu_passes.then_some(result.gpu_passes.as_slice()),
            )
        }),
        timeline: result
            .timeline
            .as_ref()
            .map(|trace| timeline(trace, result.origin)),
        slots: &result.slots,
        draw_task_samples: result.samples.as_ref(),
    };
    tracing::info!(
        label = request.label,
        frames = result.frames.len(),
        gpu_dispatches = result.gpu.len(),
        "benchmark: run completed"
    );
    write_ack(request, &ack);
}

fn publish_failure(request: &BenchmarkRequest, error: String) {
    tracing::warn!(label = request.label, "{error}");
    let ack = BenchmarkAck {
        id: request.id.as_str(),
        state: "failed",
        error: Some(error),
        label: &request.label,
        request: request.into(),
        environment: None,
        timing: None,
        columns: &COLUMNS,
        frames: Vec::new(),
        frame_slots: None,
        gpu: None,
        timeline: None,
        slots: &[],
        draw_task_samples: None,
    };
    write_ack(request, &ack);
}

fn write_ack(request: &BenchmarkRequest, ack: &BenchmarkAck<'_>) {
    let Some(folder) = jc3vr_core::config::paths::dir().map(|dir| dir.join("captures")) else {
        tracing::error!("benchmark: no configuration directory for the acknowledgement");
        return;
    };
    let path = folder.join(format!("{}.json", request.id.as_str()));
    if let Err(error) = write_json(&path, ack) {
        tracing::error!("benchmark: {error:#}");
    }
}

fn write_json(path: &Path, value: &impl Serialize) -> anyhow::Result<()> {
    let parent = path.parent().map(Path::to_path_buf).unwrap_or_default();
    std::fs::create_dir_all(&parent)
        .with_context(|| format!("could not create {}", parent.display()))?;
    let temporary = path.with_extension("json.tmp");
    let bytes = serde_json::to_vec(value).context("could not encode the acknowledgement")?;
    std::fs::write(&temporary, bytes)
        .with_context(|| format!("could not write {}", temporary.display()))?;
    std::fs::rename(&temporary, path)
        .with_context(|| format!("could not publish {}", path.display()))
}

fn epoch_seconds() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0.0, |d| d.as_secs_f64())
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

    fn dispatch(passes: Vec<(GpuPassLabel, i64)>) -> GpuDispatchSample {
        GpuDispatchSample {
            lane: 0,
            span_ns: 8_000_000,
            idle_before_ns: None,
            submit_ns: 0,
            seams_ns: [None; GPU_SEAM_NAMES.len()],
            cpu_begin: Stamp::ZERO,
            cpu_end: Stamp::ZERO,
            gpu_begin_ns: 0,
            gpu_end_ns: 0,
            passes,
        }
    }

    #[test]
    fn the_pass_table_has_a_column_per_label_and_sums_repeats() {
        let fog = GpuPassLabel::Detail("fog");
        let blur = GpuPassLabel::Detail("blur");
        let table = pass_frames(&[
            dispatch(vec![(fog, 1_000_000), (fog, 499_600)]),
            dispatch(vec![(blur, 20_000)]),
        ]);
        assert_eq!(table.labels, vec![["detail", "fog"], ["detail", "blur"]]);
        assert_eq!(table.rows, vec![vec![1_500, -1], vec![-1, 20]]);
    }

    #[test]
    fn the_slot_table_keeps_the_slots_a_frame_used() {
        let mut first = [0; Slot::COUNT];
        first[Slot::DrawTask.index()] = 6_000;
        let mut second = [0; Slot::COUNT];
        second[Slot::SimPhysics.index()] = 900;
        let table = frame_slots(&[first, second]);
        assert_eq!(table.columns, vec!["sim_physics", "draw_task"]);
        assert_eq!(table.rows, vec![vec![0, 6_000], vec![900, 0]]);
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
