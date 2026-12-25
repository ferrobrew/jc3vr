//! The benchmark's acknowledgement: the state a run measured under, its frames, GPU dispatches,
//! slots, and timeline as tables, and the JSON file the harness reads.

use std::{
    collections::HashMap,
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

use anyhow::Context as _;
use jc3vr_core::{
    frame_timing::{Slot, trace::Trace},
    published::Stamp,
};
use jc3vr_render::{
    hooks::graphics_engine::post::post_effects::vr_forces_blurs_off,
    profiler::gpu_samples::{GPU_SEAM_NAMES, GpuDispatchSample},
    stereo::{single_pass, single_pass::detour_timing},
};
use jc3vr_view::{
    fsr::{AntiAliasing, FSR_CONFIG},
    gpu_passes::{GpuPassLabel, GpuPassTotal},
    hooks::camera::config::CAMERA_CONFIG,
    stereo::layout,
    vr::{FOVEATION_CONFIG, VR_CONFIG},
};
use serde::Serialize;

use crate::testing::{
    benchmark::{
        BenchmarkRequest, RunResult,
        request::{BenchmarkMode, CameraPath},
        sample::{COLUMNS, Reading},
        sampler::DrawTaskSamples,
    },
    visual::overrides::SinglePassOverrides,
};

#[derive(Serialize)]
pub(super) struct SlotTotal {
    name: &'static str,
    kind: &'static str,
    self_us: u64,
    calls: u64,
}

pub(super) fn slot_totals(first: &Reading, last: &Reading) -> Vec<SlotTotal> {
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
pub(super) struct Environment {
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
    /// Whether models' level of detail is chosen for a flat screen's field of view.
    detail_distance: bool,
    /// The cores `vr.large_cache_cores` narrowed the process to, if it did.
    large_cache_mask: Option<u64>,
    clock_pair_ns: f64,
}

impl Environment {
    pub(super) fn current() -> Self {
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
            detail_distance: CAMERA_CONFIG.query(|camera| camera.full_detail_distance),
            large_cache_mask: jc3vr_core::cpu_placement::applied_mask().map(|mask| mask as u64),
            clock_pair_ns: detour_timing::clock_pair_ns(10_000),
        }
    }
}

#[derive(Serialize)]
pub(super) struct RunTiming {
    pub(super) settle_seconds: f64,
    pub(super) settle_frames: u32,
    pub(super) reloaded: bool,
    pub(super) record_seconds: f64,
    /// The recording's start and end as seconds since the Unix epoch, for matching samples taken
    /// outside the process.
    pub(super) epoch_start: f64,
    pub(super) epoch_end: f64,
    /// The wall clock the run's times are on against the Unix epoch's, read together at the
    /// recording's start and end, for placing the run against samples taken outside the process.
    pub(super) clock: [ClockPair; 2],
}

/// One reading of the wall clock ([`Stamp`]) and the system clock, taken back to back.
#[derive(Clone, Copy, Serialize)]
pub(super) struct ClockPair {
    /// Nanoseconds after the recording's origin.
    after_origin_ns: i64,
    /// Seconds since the Unix epoch.
    epoch: f64,
}

impl ClockPair {
    pub(super) fn now(origin: Stamp) -> Self {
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
    detail_distance: Option<bool>,
    extra_view: Option<bool>,
    view_own_models: Option<bool>,
    view_shared_world: Option<bool>,
    view_effects: Option<bool>,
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
            detail_distance: request.detail_distance,
            extra_view: request.extra_view,
            view_own_models: request.view_own_models,
            view_shared_world: request.view_shared_world,
            view_effects: request.view_effects,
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

pub(super) fn publish(request: &BenchmarkRequest, result: &RunResult) {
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

pub(super) fn publish_failure(request: &BenchmarkRequest, error: String) {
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

pub(super) fn epoch_seconds() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0.0, |d| d.as_secs_f64())
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
