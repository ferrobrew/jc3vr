//! Extra views of the world, drawn after the frame's eyes for the clients of
//! [`jc3vr_view::views`].
//!
//! On the frame's last dispatch, once the eyes' images are final and out of the shared targets
//! ([`draw_due`]):
//!
//! 1. [`schedule`] picks the one view the frame draws.
//! 2. [`frame`] builds its camera, and [`walk`] sets the engine up to draw into a corner of the eyes'
//!    targets and runs the engine's G-buffer and scene ranges again. [`passes`] leaves out the
//!    passes a view does not draw, and [`lists`] the models it does not show, by the field in
//!    [`cone`].
//! 3. [`resolve`] tone maps the corner into the view's own texture, which the registry publishes.
//!
//! The hooks that act for an eye stand aside for the walk or answer with its camera; they find it
//! through [`jc3vr_view::stereo::extra_view`]. The walk adds nothing to the frame the eyes keep:
//! what it changes and the next frame reads is put back ([`walk::Walk`], [`light_grid`]).
//!
//! A frame without a request costs one load here.

mod cone;
pub mod config;
mod frame;
mod light_grid;
mod lists;
mod passes;
mod resolve;
mod schedule;
mod skin;
mod test_client;
mod walk;

use std::{
    cell::Cell,
    fmt::Write as _,
    ops::Range,
    sync::atomic::{AtomicBool, AtomicU32, Ordering},
    time::{Duration, Instant},
};

use jc3gi::graphics_engine::{
    graphics_engine::{GraphicsEngine, HContext_t, RenderContext, get_render_frame_counters},
    render_engine::{RenderEngine, RenderPassId},
    render_pass::RenderPass,
};
use jc3vr_view::{
    stereo::last_dispatch,
    views::{
        MAX_CLIENTS, Requests, ViewClient, ViewQuality, ViewRequest, clients, release_images,
        requests,
    },
};
use parking_lot::Mutex;

pub(crate) use crate::views::resolve::capture_composite;
use crate::{
    tuning::RENDER,
    views::{
        cone::ViewCone,
        config::VIEWS_CONFIG,
        frame::{Lens, corner},
        lists::{Filter, PassCount},
        schedule::Candidate,
        walk::Walk,
    },
};

/// Register the crate's own client. At startup, before the hooks install.
pub(crate) fn register_clients() {
    test_client::install();
}

/// Release the views' GPU resources and images, for eject.
pub fn release_on_eject() {
    release_images();
    resolve::release();
    light_grid::release();
}

/// Draw the view this frame owes, if any: called at the end of every dispatch, after the eyes'
/// images are final.
///
/// # Safety
///
/// `context` is the live context of the dispatch that has just finished its `PostDraw`, on the draw
/// thread and outside the engine's context lock.
pub(crate) unsafe fn draw_due(context: *mut HContext_t) {
    let Some(requests) = requests() else {
        return;
    };
    if !last_dispatch()
        || jc3vr_core::is_shutting_down()
        || !jc3vr_core::hooks::in_gameplay()
        || !resolve::ready()
    {
        return;
    }
    // SAFETY: the engine singletons are live on the draw thread.
    let (Some(engine), Some(renderer)) = (unsafe { (GraphicsEngine::get(), RenderEngine::get()) })
    else {
        return;
    };
    if context.is_null() || !engine.m_DrawScene {
        return;
    }
    // SAFETY: the counters live for the process, and stand still while a dispatch draws.
    let frame = unsafe { get_render_frame_counters() }.m_FrameIndex;
    if !VIEWS_CONFIG.query(|config| config.enabled) {
        return;
    }
    let Some((index, client, request)) = due(&requests, frame) else {
        return;
    };
    let Some(request) = client.refined(request) else {
        return;
    };
    let first = LAST_DRAWN[index].swap(frame, Ordering::Relaxed) == NEVER_DRAWN;
    // SAFETY: per this function's contract.
    match unsafe { draw(engine, renderer, context, client, &request, frame) } {
        Ok(size) if first => tracing::info!(
            target: "views",
            client = client.name,
            width = size[0],
            height = size[1],
            "views: drawing a client's view for the first time"
        ),
        Ok(_) => {}
        Err(error) if !WARNED.swap(true, Ordering::Relaxed) => {
            tracing::warn!(target: "views", client = client.name, "views: not drawn: {error:#}");
        }
        Err(_) => {}
    }
}

/// Run the passes of `range` the view this thread draws includes, through `draw`. The pass range
/// detour's half of the walk.
pub(crate) fn draw_passes(range: Range<i32>, draw: impl FnMut(i32, i32)) {
    passes::runs(range, QUALITY.get(), draw);
}

/// Run `walk`, the engine's walk of a pass's draw list, over what the view this thread draws keeps of
/// it. The pass walk detour's half of the walk.
///
/// # Safety
///
/// `pass` and `rc` are the live pass and render context `walk` draws, on the draw thread.
pub(crate) unsafe fn walk_list<R>(
    pass: *mut RenderPass,
    rc: *const RenderContext,
    walk: impl FnOnce() -> R,
) -> R {
    // SAFETY: per this function's contract; `draw` waits for the sort task before the walk.
    unsafe { lists::walk_filtered(pass, rc, walk) }
}

/// Run `draw`, the skin block's draw, for the view this thread draws. The skin block detour's half of
/// the walk.
///
/// # Safety
///
/// `draw` must be the block's draw for the live engine's skin pass, on the draw thread inside a walk.
pub(crate) unsafe fn draw_skin(size: [u32; 2], draw: impl FnOnce()) {
    // SAFETY: per this function's contract; the walk holds the pass's targets.
    unsafe { skin::draw(size, draw) };
}

/// The view to draw on `frame`, with its client and its place among them.
fn due(requests: &Requests, frame: u32) -> Option<(usize, &'static ViewClient, ViewRequest)> {
    let candidates = std::array::from_fn::<_, MAX_CLIENTS, _>(|index| {
        requests[index].map(|request| {
            let last = LAST_DRAWN[index].load(Ordering::Relaxed);
            Candidate {
                priority: request.priority,
                rate: request.rate,
                age: (last != NEVER_DRAWN).then(|| frame.wrapping_sub(last)),
            }
        })
    });
    let index = schedule::next(&candidates, RENDER.get().views.max_age_frames)?;
    let (_, client) = clients().find(|&(place, _)| place == index)?;
    Some((index, client, requests[index]?))
}

/// Draw `client`'s `request`, publish the image, and return its size.
///
/// # Safety
///
/// As for [`draw_due`], with `engine` and `renderer` the live singletons.
unsafe fn draw(
    engine: *mut GraphicsEngine,
    renderer: *mut RenderEngine,
    context: *mut HContext_t,
    client: &ViewClient,
    request: &ViewRequest,
    frame: u32,
) -> anyhow::Result<[u32; 2]> {
    // SAFETY: per this function's contract.
    let (eyes, target) = unsafe {
        wait_for_sort(engine);
        let target = (*engine)
            .m_MainColorBuffer
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("views: the scene has no colour target"))?;
        (
            &(*engine).m_RenderCamera,
            [u32::from(target.m_Width), u32::from(target.m_Height)],
        )
    };
    let started = Instant::now();
    #[cfg(feature = "profiler")]
    puffin::profile_scope!("Extra view", client.name);
    #[cfg(feature = "profiler")]
    // SAFETY: per this function's contract.
    let _gpu =
        unsafe { crate::profiler::gpu::seam(context, crate::profiler::gpu::GpuSeam::ExtraView) };
    let size = corner(request.size, target);
    let pose = request.pose;
    let lens = Lens::new(request, size, [eyes.m_Near, eyes.m_Far]);
    // SAFETY: the engine is up, on the draw thread.
    let camera = unsafe { lens.engine_camera(eyes, size) };
    let filter = VIEWS_CONFIG.query(|config| config.filter).then(|| Filter {
        cone: ViewCone::new(pose.position, pose.orientation, lens.tan),
        exclude: request.exclude,
        bounds_margin_m: RENDER.get().views.bounds_margin_m,
    });

    QUALITY.set(request.quality);
    let filtering = lists::begin(filter);
    // SAFETY: per this function's contract; `camera` outlives the walk, which drops first.
    let mut walk = unsafe { Walk::begin(engine, renderer, context, &camera, size, target)? };
    walk.draw();
    // Inside the walk: a viewport bind is not split between the eyes there, and the engine's own
    // targets are bound again when the walk ends.
    // SAFETY: the live engine.
    resolve::resolve(
        unsafe { &*engine },
        client.id,
        size,
        lens.view_camera(),
        frame,
    );
    drop(walk);

    log_walk(client, size, started.elapsed(), &filtering);
    Ok(size)
}

/// Wait for the task that sorts the passes' draw lists, which runs beside the dispatch and may still
/// be sorting passes the dispatch did not draw. The engine waits for it the same way, later in the
/// task.
///
/// # Safety
///
/// `engine` is the live engine, on the draw thread inside a dispatch.
unsafe fn wait_for_sort(engine: *mut GraphicsEngine) {
    // SAFETY: per this function's contract; the signal is written by the task and read whole.
    unsafe {
        let signal = (*engine).m_DrawFragmentSignal;
        while !signal.is_null() && signal.read_volatile() == 0 {
            std::hint::spin_loop();
        }
    }
}

/// Log what the last walk cost and kept, once per `diagnostics.views_interval_s` while the test view is
/// on.
fn log_walk(client: &ViewClient, size: [u32; 2], cpu: Duration, filtering: &lists::Filtering) {
    if !VIEWS_CONFIG.query(|config| config.test.enabled) {
        return;
    }
    let interval = Duration::from_secs_f32(RENDER.get().diagnostics.views_interval_s);
    {
        let mut last = LAST_LOG.lock();
        if last.is_some_and(|last| last.elapsed() < interval) {
            return;
        }
        *last = Some(Instant::now());
    }
    let counts = filtering.counts();
    let sum = |field: fn(&PassCount) -> u32| counts.iter().map(field).sum::<u32>();
    let mut passes = String::new();
    for count in &counts {
        // The line is built in memory, which does not fail.
        let _ = write!(
            passes,
            " {}:{}/{}/{}/{}/{}",
            pass_name(count.pass),
            count.entries,
            count.inside,
            count.unbounded,
            count.excluded,
            count.drawn,
        );
    }
    tracing::info!(
        target: "views",
        client = client.name,
        width = size[0],
        height = size[1],
        cpu_ms = cpu.as_secs_f64() * 1000.0,
        entries = sum(|count| count.entries),
        inside = sum(|count| count.inside),
        unbounded = sum(|count| count.unbounded),
        excluded = sum(|count| count.excluded),
        drawn = sum(|count| count.drawn),
        "views: walk, each pass as entries/inside/unbounded/excluded/drawn:{passes}"
    );
}

/// A pass's name, short of the prefix every one shares.
fn pass_name(pass: i16) -> String {
    let id = i32::from(pass);
    if (0..RenderPassId::RP_RENDERPASS_COUNT as i32).contains(&id) {
        // SAFETY: the ids are contiguous from zero up to their count, which `id` lies below.
        let id = unsafe { std::mem::transmute::<i32, RenderPassId>(id) };
        format!("{id:?}").trim_start_matches("RP_").to_owned()
    } else {
        format!("pass {id}")
    }
}

/// The frame each client's view was last drawn on, by its place.
static LAST_DRAWN: [AtomicU32; MAX_CLIENTS] = [const { AtomicU32::new(NEVER_DRAWN) }; MAX_CLIENTS];
const NEVER_DRAWN: u32 = u32::MAX;

static LAST_LOG: Mutex<Option<Instant>> = Mutex::new(None);
static WARNED: AtomicBool = AtomicBool::new(false);

thread_local! {
    /// The parts of the scene the view this thread is drawing includes.
    static QUALITY: Cell<ViewQuality> = const { Cell::new(ViewQuality::FULL) };
}
