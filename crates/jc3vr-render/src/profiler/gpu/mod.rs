//! A synthetic GPU timeline lane in puffin, built from the engine's own D3D11 timestamp queries.
//!
//! The render seams (`PreDraw` / `DrawGBuffer` / `Draw` / `DrawPosteffects` / `PostDraw`) each
//! bracket their work with a pair of timestamp queries on the immediate context, and the whole
//! dispatch is wrapped in a disjoint query that yields the GPU tick frequency. Because the draw
//! thread runs the seams once per dispatch — twice per frame in multipass stereo — each dispatch
//! is tagged with its eye and reported as its own scope on the "GPU" lane.
//!
//! GPU results lag the CPU by a few frames, so queries are read back lazily: a dispatch's queries
//! are polled each frame and only consumed once the GPU has resolved them. Timestamps are mapped
//! into puffin's CPU nanosecond timeline via a CPU reference captured at the dispatch's start, so
//! the GPU lane sits just after the matching CPU work in the flame graph (GPU trailing CPU is the
//! true relationship).
//!
//! Because a dispatch's GPU work reports against the *current* puffin frame a few frames after its
//! CPU submission, each puffin frame's range stretches back over the reporting latency (~2-3
//! frames). The offline Chrome trace is unaffected (absolute time), but the live flame graph's
//! frame bars read wider than the true frame time; treat the GPU lane's *durations*, not the frame
//! bars, as the signal.
//!
//! Inside a dispatch, each render pass ([`pass_interval`], driven from the `RenderPass::DoDraw`
//! hook) gets its own timestamp pair nested in its seam. That subdivision is what makes the lane
//! readable as work rather than as a span: a seam's outer bracket covers the GPU's *whole*
//! execution window for that seam, idle included, so a starved dispatch and a shading-bound one
//! look identical at seam granularity. Summing the pass intervals instead gives a **busy** figure,
//! and the holes between them are reported as explicit **"GPU starved"** scopes.
//!
//! Both figures are bounds, not exact: starvation finer than one pass (the GPU draining between
//! individual draws because the draw thread cannot record them fast enough) is invisible to any
//! affordable timestamp granularity, and lands inside "busy". So **busy is an upper bound on real
//! GPU work and starved is a lower bound on real GPU idle**. The honest discriminator to read
//! alongside them is the per-dispatch CPU submit span (the wall time the draw thread spent
//! recording the dispatch, reported as `submit` in the lane's scope data and the periodic log):
//! a GPU span that tracks the submit span dispatch after dispatch is the submission-bound
//! signature, whereas a GPU span that outruns it is real shading cost.
//!
//! The lane also carries explicit **"GPU idle"** scopes: the measured gap between one dispatch's
//! last timestamp and the next one's first. The GPU executes dispatches serially, so these gaps
//! are true starvation bubbles (the GPU waiting while the CPU builds the next dispatch), and
//! their share of the frame is the direct measure of how much the serialized dispatch pipeline
//! costs. Comparing ticks across disjoint brackets is formally out of contract for D3D11, but
//! under DXVK timestamps are one monotonic Vulkan clock at a constant frequency, which the
//! frequency-match guard on the comparison also verifies; an implausible gap (negative, or over
//! [`queries::MAX_CREDIBLE_IDLE_NS`]) is discarded rather than reported.
//!
//! All query use is serialized under the [`STATE`] mutex, and begin/end/seam/read-back all run on
//! whichever thread executes `HandleDrawThreadTask` — a CPU-fragment worker normally, or the main
//! thread inline on single-core setups; the two roles never run concurrently. The raw handles are
//! wrapped in [`Send`] assertions on that basis.
//!
//! The layer is split by concern: [`queries`] owns the query pools and the dispatch read-back,
//! [`gaps`] subdivides a resolved dispatch into work and holes, [`lane`] reports the result to
//! puffin, and [`stats`] keeps the rolling summary. This module holds the entry points the hooks
//! call and the state they share.

mod gaps;
mod lane;
mod queries;
mod stats;

use std::{
    ffi::CStr,
    sync::{
        Once,
        atomic::{AtomicBool, Ordering},
    },
};

use jc3gi::graphics_engine::{
    graphics_engine::{GraphicsEngine, HContext_t, HTimeStampQuery_t},
    render_engine::GetRenderPassName_ADDRESS,
    render_pass::RenderPass,
};
use jc3vr_core::profiler::{EngineScope, named_scope_id};
use parking_lot::Mutex;
use puffin::ScopeId;

use crate::profiler::gpu::queries::{DispatchLane, GpuProfiler, IntervalLabel, SendPtr};
pub use crate::profiler::gpu::stats::summary;

/// The coarse render seams bracketed on the GPU timeline, in draw order.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum GpuSeam {
    PreDraw,
    GBuffer,
    Scene,
    PostEffects,
    PostDraw,
    /// The mod's FSR resolve, nested inside [`Self::PostEffects`].
    Fsr,
    /// The mod's own work after `PostDraw`: the HUD and overlays drawn into the eyes' images, the
    /// eye copies, and the direct swapchain blits.
    ModPostDraw,
    /// An extra view's walk and resolve, on the frames that draw one.
    ExtraView,
}

impl GpuSeam {
    /// Every seam, in the order of [`Self::index`].
    pub const ALL: [GpuSeam; 8] = [
        GpuSeam::PreDraw,
        GpuSeam::GBuffer,
        GpuSeam::Scene,
        GpuSeam::PostEffects,
        GpuSeam::PostDraw,
        GpuSeam::Fsr,
        GpuSeam::ModPostDraw,
        GpuSeam::ExtraView,
    ];

    fn name(self) -> &'static str {
        match self {
            GpuSeam::PreDraw => "PreDraw",
            GpuSeam::GBuffer => "DrawGBuffer",
            GpuSeam::Scene => "Draw (scene)",
            GpuSeam::PostEffects => "DrawPosteffects",
            GpuSeam::PostDraw => "PostDraw",
            GpuSeam::Fsr => "FSR",
            GpuSeam::ModPostDraw => "mod post-draw",
            GpuSeam::ExtraView => "extra view",
        }
    }

    /// The seam's position in [`Self::ALL`].
    pub const fn index(self) -> usize {
        match self {
            GpuSeam::PreDraw => 0,
            GpuSeam::GBuffer => 1,
            GpuSeam::Scene => 2,
            GpuSeam::PostEffects => 3,
            GpuSeam::PostDraw => 4,
            GpuSeam::Fsr => 5,
            GpuSeam::ModPostDraw => 6,
            GpuSeam::ExtraView => 7,
        }
    }
}

// The benchmark names the seams by position.
const _: () = assert!(GpuSeam::ALL.len() == crate::profiler::gpu_samples::GPU_SEAM_NAMES.len());

/// Whether the GPU layer should issue queries this frame: while puffin collects, or while a
/// recording run has armed it (`crate::profiler::gpu_samples`).
pub fn enabled() -> bool {
    puffin::are_scopes_on() || crate::profiler::gpu_samples::armed()
}

/// Opens a GPU dispatch on `ctx`, tagged with the current eye. Begins the disjoint query and
/// captures the CPU reference time. A no-op while disabled or before the graphics device exists.
/// Lazily acquires the device from the graphics engine on first use.
///
/// # Safety
/// `ctx` must be the live immediate-context handle for this dispatch.
pub(crate) unsafe fn begin_dispatch(ctx: *mut HContext_t) {
    if !enabled() {
        return;
    }
    // [`teardown`] runs from the cleanups, which fire while these hooks are still installed and the
    // game thread keeps ticking for a few more frames. Without this the next dispatch would rebuild
    // the state and allocate a fresh pool that nothing is left to destroy -- reintroducing, in that
    // window, the exact leak the teardown exists to close.
    if jc3vr_core::is_shutting_down() {
        return;
    }
    // SAFETY: reads the live graphics-engine singleton's device pointer on the draw thread.
    let device = unsafe {
        GraphicsEngine::get()
            .map(|ge| ge.m_Device)
            .filter(|d| !d.is_null())
    };
    let Some(device) = device else {
        return;
    };
    let lane = if jc3vr_view::stereo::draw_index() == 0 {
        DispatchLane::Eye0
    } else {
        DispatchLane::Eye1
    };

    // Outside `STATE`'s lock, so the cleanup registry's lock is never taken under it.
    ensure_cleanup_registered();
    let mut guard = STATE.lock();
    let state = guard.get_or_insert_with(GpuProfiler::new);
    if state.device.0.is_null() {
        state.device = SendPtr(device.cast());
    }
    // SAFETY: `ctx` is the live immediate-context handle for this dispatch, per this function's
    // contract.
    unsafe { state.begin_dispatch(ctx, lane) };
    HAS_WORK.store(true, Ordering::Relaxed);
}

/// Closes the current GPU dispatch on `ctx`: ends the disjoint query and queues the dispatch for
/// read-back. Also polls previously queued dispatches and reports any that the GPU has finished.
/// Runs even while collection is off so an in-flight dispatch or backlog is always drained; a
/// relaxed atomic keeps the fully idle case to a single load.
///
/// # Safety
/// `ctx` must be the same immediate-context handle passed to [`begin_dispatch`].
pub(crate) unsafe fn end_dispatch(ctx: *mut HContext_t) {
    if !HAS_WORK.load(Ordering::Relaxed) {
        return;
    }
    let mut guard = STATE.lock();
    let Some(state) = guard.as_mut() else {
        return;
    };
    // SAFETY: `ctx` is the handle the dispatch was opened with, per this function's contract.
    unsafe { state.end_dispatch(ctx) };
    if state.current.is_none() && state.pending.is_empty() {
        HAS_WORK.store(false, Ordering::Relaxed);
    }
}

/// Whether any dispatch is open or awaiting read-back; the [`end_dispatch`] fast path.
static HAS_WORK: AtomicBool = AtomicBool::new(false);

/// Whether the per-pass GPU subdivision is on. It is the only thing that separates GPU work from
/// GPU starvation inside a dispatch, so it defaults on; the toggle exists to A/B its own cost
/// (two timestamp queries per render pass per dispatch).
pub fn pass_timestamps_enabled() -> bool {
    PASS_TIMESTAMPS.load(Ordering::Relaxed)
}

pub fn set_pass_timestamps_enabled(enabled: bool) {
    PASS_TIMESTAMPS.store(enabled, Ordering::Relaxed);
}

static PASS_TIMESTAMPS: AtomicBool = AtomicBool::new(true);

/// Brackets a render seam with a GPU timestamp pair on `ctx`. The returned guard records the end
/// timestamp when dropped, so wrap the original seam call in its lifetime:
///
/// ```ignore
/// let _g = unsafe { gpu::seam(ctx, GpuSeam::GBuffer) };
/// original.call(this, ctx, a3, a4);
/// ```
///
/// Returns `None` while disabled, before the device is known, or outside a dispatch.
///
/// # Safety
/// `ctx` must be the live immediate-context handle for the enclosing dispatch.
pub unsafe fn seam(ctx: *mut HContext_t, seam: GpuSeam) -> Option<IntervalGuard> {
    if !enabled() {
        return None;
    }
    let mut guard = STATE.lock();
    let state = guard.as_mut()?;
    // SAFETY: `ctx` is the live handle of the enclosing dispatch, per this function's contract.
    let begin = unsafe { state.record_timestamp(ctx)? };
    Some(IntervalGuard {
        ctx: SendPtr(ctx),
        label: IntervalLabel::Seam(seam),
        begin: SendPtr(begin),
    })
}

/// Brackets a seam nested inside the enclosing dispatch's seams, such as the FSR resolve inside the
/// post effects, with a GPU timestamp pair on the dispatch's own context. Returns `None` while
/// disabled or outside a dispatch.
pub(crate) fn nested_seam(seam: GpuSeam) -> Option<IntervalGuard> {
    if !enabled() {
        return None;
    }
    let mut guard = STATE.lock();
    let state = guard.as_mut()?;
    let ctx = state.current.as_ref()?.ctx.0;
    // SAFETY: a dispatch is open, so the context it was opened with is still live (the dispatch
    // is closed on the same thread, inside the same `HandleDrawThreadTask`).
    let begin = unsafe { state.record_timestamp(ctx)? };
    Some(IntervalGuard {
        ctx: SendPtr(ctx),
        label: IntervalLabel::Seam(seam),
        begin: SendPtr(begin),
    })
}

/// Whether the per-pass and detail intervals should be recorded: while puffin collects, or while a
/// benchmark run asks for them (`jc3vr_view::gpu_passes`).
pub(crate) fn passes_wanted() -> bool {
    puffin::are_scopes_on() || jc3vr_view::gpu_passes::armed()
}

/// Brackets one render pass with a GPU timestamp pair, nested inside the seam that is drawing it.
/// `scope` names the pass on the lane (the caller already resolved it for the CPU scope), and
/// `name` is the engine's name for it.
///
/// Unlike [`seam`], this takes no context: it records on the immediate context the enclosing
/// dispatch was opened with, which is the same handle the seams run on. Returns `None` while
/// disabled, outside a dispatch, or once the dispatch's pass budget
/// ([`MAX_PASS_INTERVALS`]) is spent.
pub(crate) fn pass_interval(scope: ScopeId, name: &'static str) -> Option<IntervalGuard> {
    interval(IntervalLabel::Pass(scope, name))
}

/// Opens the CPU scope *and* the GPU timestamp interval for the render pass `pass` is drawing,
/// both named after it through the engine's own pass-name table. The pair is what makes a
/// dispatch's GPU span decomposable into work and starvation (see the module docs).
///
/// Returns `None` while neither scope collection nor a benchmark run wants the passes, or the name
/// is unavailable.
///
/// # Safety
/// `pass` must be null or a live [`RenderPass`] whose `m_Index` is its render-pass id.
pub unsafe fn pass_scope(pass: *mut RenderPass) -> Option<PassScope> {
    if !passes_wanted() || pass.is_null() {
        return None;
    }
    // Call the pass-name lookup through a raw `i32` signature rather than the generated
    // `RenderPassId` enum: `m_Index` can hold an unnamed id (a pass id outside the named range)
    // that is not a valid enum discriminant, and transmuting such a value into the enum would be
    // undefined behaviour. The engine's lookup returns `"NONE"` for those.
    // SAFETY: `pass` is live per this function's contract, and the lookup is the engine's pass-name
    // function, which takes an `i32` and returns a null pointer or a static string in the engine's
    // image, which outlives the payload.
    let name: &'static str = unsafe {
        let index = i32::from((*pass).m_Index);
        let lookup: unsafe extern "system" fn(i32) -> *const u8 =
            std::mem::transmute(GetRenderPassName_ADDRESS);
        let ptr = lookup(index);
        if ptr.is_null() {
            return None;
        }
        CStr::from_ptr(ptr.cast()).to_str().ok()?
    };
    let id = named_scope_id(name)?;
    Some(PassScope {
        gpu: pass_interval(id, name),
        cpu: EngineScope::begin(id, ""),
    })
}

/// A render pass's paired CPU scope and GPU interval. The GPU end timestamp is recorded first on
/// drop (field order), so it lands inside the CPU scope rather than straddling its close.
#[expect(
    dead_code,
    reason = "both fields are held only for the timestamps and stream records their drops write"
)]
pub struct PassScope {
    gpu: Option<IntervalGuard>,
    cpu: Option<EngineScope>,
}

/// Brackets a named stretch of GPU work that is not a render pass (one post effect, one of the
/// mod's own passes) with a timestamp pair on the enclosing dispatch's context. The lane shows it,
/// and a benchmark run that times passes totals it, but the work-and-holes subdivision does not
/// count it. Returns `None` while the pass intervals are not wanted, outside a dispatch, or once
/// the dispatch's budget is spent.
pub(crate) fn detail_interval(name: &'static str) -> Option<IntervalGuard> {
    if !passes_wanted() {
        return None;
    }
    let scope = named_scope_id(name)?;
    interval(IntervalLabel::Detail(scope, name))
}

/// Opens a pass or detail interval, sharing the dispatch's pass budget.
fn interval(label: IntervalLabel) -> Option<IntervalGuard> {
    if !enabled() || !pass_timestamps_enabled() {
        return None;
    }
    let mut guard = STATE.lock();
    let state = guard.as_mut()?;
    let ctx = state.current.as_ref()?.ctx.0;
    if state.current.as_ref()?.pass_intervals >= MAX_PASS_INTERVALS {
        return None;
    }
    // SAFETY: a dispatch is open, so the context it was opened with is still live (the dispatch
    // is closed on the same thread, inside the same `HandleDrawThreadTask`).
    let begin = unsafe { state.record_timestamp(ctx)? };
    if let Some(dispatch) = state.current.as_mut() {
        dispatch.pass_intervals += 1;
    }
    Some(IntervalGuard {
        ctx: SendPtr(ctx),
        label,
        begin: SendPtr(begin),
    })
}

/// Records the end timestamp of a seam or pass and files the interval into the current dispatch.
pub struct IntervalGuard {
    ctx: SendPtr<HContext_t>,
    label: IntervalLabel,
    begin: SendPtr<HTimeStampQuery_t>,
}

impl Drop for IntervalGuard {
    fn drop(&mut self) {
        let mut guard = STATE.lock();
        let Some(state) = guard.as_mut() else {
            return;
        };
        // SAFETY: `ctx` is the dispatch's live context; `begin` was allocated by this state.
        let Some(end) = (unsafe { state.record_timestamp(self.ctx.0) }) else {
            state.recycle_timestamp(self.begin.0);
            return;
        };
        state.push_interval(self.label, self.begin.0, end);
    }
}

/// Destroys every query the profiler owns — the pools, anything pending read-back, and the
/// in-flight dispatch, if any — through the device the pools were allocated from, and drops the
/// state. A subsequent [`begin_dispatch`] finds `STATE` empty and builds a fresh `GpuProfiler`,
/// so the profiler works normally across an eject/reinject cycle rather than reusing handles that
/// died with the device.
///
/// Registered with [`jc3vr_core::lifecycle::on_cleanup`] by [`ensure_cleanup_registered`] when the first
/// dispatch would build the state, so there is a cleanup exactly when there can be queries to
/// destroy.
pub fn teardown() {
    let mut guard = STATE.lock();
    let Some(state) = guard.take() else {
        return;
    };
    state.destroy();
    HAS_WORK.store(false, Ordering::Relaxed);
}

static STATE: Mutex<Option<GpuProfiler>> = Mutex::new(None);

/// Registers [`teardown`] with the shutdown cleanups once. The layer has no install step of its
/// own, so its first dispatch registers it; the `Once` keeps the later dispatches to an atomic load.
fn ensure_cleanup_registered() {
    static REGISTER: Once = Once::new();
    REGISTER.call_once(|| {
        jc3vr_core::lifecycle::on_cleanup(|_renderer| teardown());
    });
}

/// The per-dispatch cap on pass intervals, bounding the timestamp-query pool (each interval is two
/// queries, and up to [`queries::MAX_PENDING`] dispatches are in flight). Comfortably above the
/// ~100 render passes a dispatch draws; a dispatch that somehow exceeds it loses its tail passes'
/// subdivision, never its seams'.
const MAX_PASS_INTERVALS: u32 = 256;
