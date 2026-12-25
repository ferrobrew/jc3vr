//! Extra views of the world, drawn after the frame's eyes for the clients of
//! [`jc3vr_view::views`].
//!
//! While the frame is prepared, on the game thread, [`schedule`] picks the views the frame draws
//! ([`prepare`]), and [`own`] finds the models each shows ([`build_models`]). On the frame's last dispatch,
//! once the eyes' images are final and out of the shared targets ([`draw_due`]), for each in turn:
//!
//! 1. [`frame`] builds the view's camera, and [`walk`] sets the engine up to draw into a corner of the
//!    eyes' targets and runs the engine's G-buffer and scene ranges again. [`passes`] leaves out the
//!    passes a view does not draw, and [`lists`] gives each pass the view's models, less those out of the
//!    field in [`cone`].
//! 2. [`resolve`] tone maps the corner into the view's own texture, which the registry publishes.
//!
//! The hooks that act for an eye stand aside for the walk or answer with its camera; they find it
//! through [`jc3vr_view::stereo::extra_view`]. The walk adds nothing to the frame the eyes keep:
//! what it changes and the next frame reads is put back ([`walk::Walk`], [`light_grid`]).
//!
//! The engine picks the world that is not models once a frame, and [`shared`] has it picked for the views'
//! cameras too. While the eyes are inside something closed, a view of the outside takes the world from them,
//! and [`enclosed`] leaves the eyes, and a view from in there, what is in there with them.
//!
//! A frame without a request costs one load here.

mod bloom;
mod cone;
pub mod config;
mod corner;
mod depth;
mod enclosed;
mod exposure;
mod fog;
mod frame;
mod gpu;
mod gpu_picks;
mod history;
mod light_grid;
mod lists;
mod occlusion;
pub(crate) mod own;
mod passes;
mod reflections;
mod resolve;
mod schedule;
pub(crate) mod shared;
mod skin;
mod steady;
mod test_client;
mod walk;

use std::{
    cell::Cell,
    cmp::Reverse,
    fmt::Write as _,
    ops::Range,
    sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering},
    time::{Duration, Instant},
};

use jc3gi::{
    camera::camera_manager::CameraManager,
    graphics_engine::{
        graphics_engine::{GraphicsEngine, HContext_t, RenderContext, get_render_frame_counters},
        render_engine::{RenderEngine, RenderPassId},
        render_pass::RenderPass,
    },
};
use jc3vr_core::render_frame::RenderFrameSlot;
use jc3vr_view::{
    stereo::last_dispatch,
    views::{
        MAX_CLIENTS, Requests, ViewClient, ViewId, ViewQuality, ViewRequest, WorldPick, clients,
        release_images, requests,
    },
    world_view::{self, WorldView},
};
use parking_lot::Mutex;

pub(crate) use crate::views::{
    bloom::{capture_glare, skip_glare},
    enclosed::{draw_eye_passes, walk_eye_list},
    gpu_picks::aim_plants,
    resolve::capture_composite,
};
use crate::{
    tuning::RENDER,
    views::{
        cone::ViewCone,
        config::VIEWS_CONFIG,
        frame::{Lens, corner, shift},
        lists::{Filter, PassCount},
        own::Built,
        passes::Step,
        reflections::EyeViews,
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
    world_view::set(None);
    enclosed::set(None);
    shared::set([None; MAX_DRAWN], None, None);
    release_images();
    resolve::release();
    light_grid::release();
    own::release();
    occlusion::release();
    bloom::release();
    reflections::release();
    fog::release();
    depth::release();
    history::release();
    steady::release();
    exposure::release();
}

/// Choose the views the frame being prepared draws, if any are due: called once a frame on the game
/// thread, after the clients were asked and before the engine's render update.
pub fn prepare() {
    let (enabled, own_models, shared_world) = VIEWS_CONFIG.query(|config| {
        (
            config.enabled,
            config.filter && config.own_models,
            config.shared_world,
        )
    });
    OWN_MODELS.store(enabled && own_models, Ordering::Relaxed);
    let wanted = requests().filter(|_| {
        enabled
            && !resolve::broken()
            && !jc3vr_core::is_shutting_down()
            && jc3vr_core::hooks::in_gameplay()
    });
    // Every frame, whichever view it draws: the engine has one world, which must not change hands between
    // the frames of a view that is drawn seldom.
    let world = wanted.as_ref().and_then(world_of);
    world_view::set(world.map(|taken| taken.view));
    enclosed::set(world.and_then(|taken| taken.pick.enclosure));
    let mut chosen = wanted.as_ref().map_or(NONE_CHOSEN, |requests| {
        due(requests, FRAME.fetch_add(1, Ordering::Relaxed))
    });
    if let Some(requests) = &wanted {
        share_world(&mut chosen, requests, world.as_ref(), shared_world);
    } else {
        shared::set([None; MAX_DRAWN], None, None);
    }
    if chosen.iter().any(Option::is_some) {
        if finds_own_models() {
            for (view, set) in chosen.iter_mut().zip(own::begin()) {
                if let Some(view) = view {
                    view.set = Some(set);
                }
            }
        }
        CHOSEN.set(chosen);
        ANY_CHOSEN.store(true, Ordering::Release);
    } else if ANY_CHOSEN.swap(false, Ordering::AcqRel) {
        // The last frame may have ended without its build, as while the game is paused.
        own::end();
        CHOSEN.set(NONE_CHOSEN);
    }
}

/// Whether the views find their own models rather than draw the eyes'.
pub(crate) fn finds_own_models() -> bool {
    OWN_MODELS.load(Ordering::Relaxed)
}

/// Find the models each chosen view shows. The draw-list build detour's half of the views.
///
/// # Safety
///
/// Game thread, once the engine has ended the frame's draw-list build and before it is dispatched.
pub(crate) unsafe fn build_models() {
    let mut chosen = chosen();
    if chosen.iter().flatten().all(|view| view.set.is_none()) {
        return;
    }
    own::end();
    for view in chosen.iter_mut().flatten() {
        let Some(set) = view.set else {
            continue;
        };
        // SAFETY: per this function's contract.
        view.models = unsafe { own::build(set, &view.request) };
        if let Some(built) = view.models.filter(|built| built.dropped > 0)
            && !OVERFLOWED.swap(true, Ordering::Relaxed)
        {
            tracing::warn!(
                target: "views",
                blocks = built.blocks,
                dropped = built.dropped,
                "views: a view sees more models than its lists hold"
            );
        }
    }
    CHOSEN.set(chosen);
}

/// Record the constant buffers the chosen views' models are drawn from. The dispatch detour's half of the
/// views.
///
/// # Safety
///
/// Game thread, in the engine's own step for it, once the last frame's draw task is done.
pub(crate) unsafe fn latch_models() {
    for built in chosen()
        .into_iter()
        .flatten()
        .filter_map(|view| view.models)
    {
        // SAFETY: per this function's contract.
        unsafe { own::latch(built) };
    }
}

/// Draw the views this frame owes, if any: called at the end of every dispatch, after the eyes'
/// images are final.
///
/// # Safety
///
/// `context` is the live context of the dispatch that has just finished its `PostDraw`, on the draw
/// thread and outside the engine's context lock.
pub(crate) unsafe fn draw_due(context: *mut HContext_t) {
    let chosen = chosen();
    if chosen.iter().all(Option::is_none)
        || !last_dispatch()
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
    let mut drawn = 0;
    // Once the GPU has picked for one view, what it picked for the frame's camera is gone.
    let mut repicked = false;
    for view in chosen.into_iter().flatten() {
        let Some((_, client)) = clients().find(|&(place, _)| place == view.index) else {
            continue;
        };
        let Some(request) = client.refined(view.request) else {
            continue;
        };
        repicked |= view.looks_elsewhere;
        let view = Chosen {
            request,
            looks_elsewhere: repicked,
            ..view
        };
        let first = !ANNOUNCED[view.index].swap(true, Ordering::Relaxed);
        // SAFETY: per this function's contract.
        let result = unsafe { draw(engine, renderer, context, client, &view, frame) };
        drawn += u32::from(result.is_ok());
        match result {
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
    if drawn > MOST_DRAWN.fetch_max(drawn, Ordering::Relaxed) {
        tracing::info!(target: "views", drawn, "views: the most drawn in one frame so far");
    }
}

/// Run the passes of `range` the view this thread draws includes: the engine's through `draw`, and the
/// view's own. The pass range detour's half of the walk.
///
/// # Safety
///
/// Draw thread, inside a walk, with `draw` the engine's own draw of the passes between two.
pub(crate) unsafe fn draw_passes(range: Range<i32>, mut draw: impl FnMut(i32, i32)) {
    let Some(drawing) = DRAWING.get() else {
        return;
    };
    passes::steps(range, drawing.quality, |step| match step {
        Step::Engine(first, last) if drawing.inside => {
            enclosed::draw_view_passes(first..last, &mut draw);
        }
        Step::Engine(first, last) => draw(first, last),
        Step::Own(pass) => {
            // SAFETY: per this function's contract; the engine is live on the draw thread.
            unsafe {
                let (Some(engine), Some(renderer)) = (GraphicsEngine::get(), RenderEngine::get())
                else {
                    return;
                };
                match pass {
                    RenderPassId::RP_SSAO => occlusion::draw(engine),
                    RenderPassId::RP_SCREEN_SPACE_REFLECTIONS => {
                        reflections::draw(
                            engine,
                            renderer,
                            drawing.id,
                            drawing.frame,
                            &drawing.eyes,
                        );
                    }
                    RenderPassId::RP_FOG_VOLUME_UPSAMPLE => fog::draw(engine),
                    _ => {}
                }
            }
        }
    });
}

/// Run `draw`, the engine's draw of a pass, with the models of the view this thread draws. The pass draw
/// detour's half of the walk.
///
/// # Safety
///
/// `pass` is the live pass `draw` draws, on the draw thread.
pub(crate) unsafe fn draw_pass<R>(pass: *mut RenderPass, draw: impl FnOnce() -> R) -> R {
    // SAFETY: per this function's contract; `draw` waits for the sort task before the walk.
    unsafe { lists::draw_pass(pass, draw) }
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

/// A view a frame draws.
#[derive(Clone, Copy)]
struct Chosen {
    /// Its client's place among them.
    index: usize,
    request: ViewRequest,
    /// The set taken for the models it finds, or `None` when it draws the eyes'.
    set: Option<usize>,
    /// The models it found, once the engine has ended the frame's draw-list build. A frame that ends
    /// without one, as while the game is paused, has none.
    models: Option<Built>,
    /// Whether it looks where the camera the world is picked with does not.
    looks_elsewhere: bool,
}

/// The views a frame draws, the most important first.
type Drawn = [Option<Chosen>; MAX_DRAWN];

const NONE_CHOSEN: Drawn = [None; MAX_DRAWN];

/// How many views a frame has room for: `views.per_frame` says how many of them it draws.
pub(crate) const MAX_DRAWN: usize = 3;

/// The views chosen for the frame this thread prepares or draws. Costs one load while there are none.
fn chosen() -> Drawn {
    ANY_CHOSEN
        .load(Ordering::Acquire)
        .then(|| CHOSEN.get())
        .flatten()
        .unwrap_or(NONE_CHOSEN)
}

/// The view that takes the world.
#[derive(Clone, Copy)]
struct Taken {
    /// Its client's place among them.
    index: usize,
    /// The camera the world is picked with.
    view: WorldView,
    pick: WorldPick,
}

/// The most important view that takes the world, its camera as far back as the view asks.
fn world_of(requests: &Requests) -> Option<Taken> {
    let (index, request, pick) = requests
        .iter()
        .enumerate()
        .filter_map(|(index, request)| {
            let request = request.as_ref()?;
            Some((index, request, request.world?))
        })
        .max_by_key(|(_, request, _)| request.priority)?;
    let view = picking_lens(request)?
        .moved_back(pick.behind_m)
        .world_view();
    Some(Taken { index, view, pick })
}

/// Have the engine pick the frame's world for the cameras of the views in `chosen` too, beside the one that has
/// `taken` it or the eyes'. The ones of `requests` that wait for their turn come after, as far as there is room,
/// so that the world does not change with every frame a view skips.
fn share_world(chosen: &mut Drawn, requests: &Requests, taken: Option<&Taken>, shared_world: bool) {
    let mut waiting: Vec<usize> = (0..MAX_CLIENTS)
        .filter(|&index| requests[index].is_some())
        .filter(|&index| chosen.iter().flatten().all(|view| view.index != index))
        .collect();
    waiting.sort_by_key(|&index| Reverse(requests[index].map(|request| request.priority)));
    let mut sharing = chosen
        .iter()
        .flatten()
        .map(|view| view.index)
        .chain(waiting)
        .filter(|&index| shared_world && taken.is_none_or(|taken| taken.index != index));
    let sharing: [Option<usize>; MAX_DRAWN] = std::array::from_fn(|_| sharing.next());
    let picked = shared::set(
        sharing.map(|index| picking_lens(&requests[index?]?)),
        taken.map(|taken| &taken.view),
        taken.and_then(|taken| taken.pick.enclosure.as_ref()),
    );
    for view in chosen.iter_mut().flatten() {
        view.looks_elsewhere = sharing
            .iter()
            .zip(picked)
            .any(|(&index, picked)| picked && index == Some(view.index));
    }
}

/// The lens the world is picked with for `request`, its field wider by the margin its models are looked for
/// with, since the view follows what it is on until it is drawn.
fn picking_lens(request: &ViewRequest) -> Option<Lens> {
    // SAFETY: the camera is live on the game thread between two updates.
    let eyes = unsafe { CameraManager::get()?.m_ActiveCamera.as_ref()? };
    let margin = RENDER.get().views.own_margin_deg.to_radians();
    Some(Lens::new(request, request.size, [eyes.m_Near, eyes.m_Far]).widened(margin))
}

/// The views to draw on `frame`, which count as drawn from here on.
fn due(requests: &Requests, frame: u64) -> Drawn {
    let candidates = std::array::from_fn::<_, MAX_CLIENTS, _>(|index| {
        requests[index].map(|request| {
            let last = LAST_DRAWN[index].load(Ordering::Relaxed);
            Candidate {
                priority: request.priority,
                rate: request.rate,
                age: (last != NEVER_DRAWN)
                    .then(|| u32::try_from(frame.saturating_sub(last)).unwrap_or(u32::MAX)),
            }
        })
    });
    let tuning = &RENDER.get().views;
    let mut drawn = NONE_CHOSEN;
    let places = schedule::choose(candidates, tuning.max_age_frames, tuning.per_frame);
    for (view, index) in drawn.iter_mut().zip(places) {
        LAST_DRAWN[index].store(frame, Ordering::Relaxed);
        *view = requests[index].map(|request| Chosen {
            index,
            request,
            set: None,
            models: None,
            looks_elsewhere: false,
        });
    }
    drawn
}

/// Draw `client`'s view, publish the image, and return its size.
///
/// # Safety
///
/// As for [`draw_due`], with `engine` and `renderer` the live singletons.
unsafe fn draw(
    engine: *mut GraphicsEngine,
    renderer: *mut RenderEngine,
    context: *mut HContext_t,
    client: &ViewClient,
    chosen: &Chosen,
    frame: u32,
) -> anyhow::Result<[u32; 2]> {
    let request = &chosen.request;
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
    let mut camera = unsafe { lens.engine_camera(eyes, size) };
    if request.quality.effects {
        shift(&mut camera, steady::offset(chosen.index, size));
    }
    let space = enclosed::around(pose.position);
    let filter = VIEWS_CONFIG.query(|config| config.filter).then(|| Filter {
        space,
        cone: ViewCone::new(pose.position, pose.orientation, lens.tan),
        exclude: request.exclude,
        bounds_margin_m: RENDER.get().views.bounds_margin_m,
    });

    DRAWING.set(Some(Drawing {
        id: client.id,
        quality: request.quality,
        frame,
        eyes: EyeViews::of_dispatch(eyes),
        inside: space.is_some(),
    }));
    depth::begin();
    let own = filter.and(chosen.models).and_then(own::open);
    let filtering = lists::begin(filter, own);
    // SAFETY: per this function's contract; `camera` outlives the walk, which drops first.
    let mut walk = unsafe { Walk::begin(engine, renderer, context, &camera, size, target)? };
    // A view from inside the closed space draws nothing of what these pick.
    if chosen.looks_elsewhere && space.is_none() {
        // SAFETY: per this function's contract, inside the walk.
        unsafe { gpu_picks::repick(renderer, context) };
    }
    walk.draw();
    // Inside the walk: a viewport bind is not split between the eyes there, and the engine's own
    // targets are bound again when the walk ends.
    // SAFETY: the live engine.
    resolve::resolve(
        unsafe { &*engine },
        client.id,
        size,
        request,
        lens.view_camera(),
        frame,
    );
    drop(walk);

    log_walk(client, size, started.elapsed(), chosen.models, &filtering);
    Ok(size)
}

/// Wait for the task that sorts the passes' draw lists, which the dispatch starts before its first pass and
/// which runs beside it. The task finds each list through its pass, so a pass must not be pointed at
/// another list until it is done. The engine waits for it the same way, at the end of the draw task. Costs
/// one read once the sort is done.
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
fn log_walk(
    client: &ViewClient,
    size: [u32; 2],
    cpu: Duration,
    built: Option<Built>,
    filtering: &lists::Filtering,
) {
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
        lists_ms = filtering.elapsed().as_secs_f64() * 1000.0,
        build_ms = built.map(|built| built.cpu.as_secs_f64() * 1000.0),
        own_models = built.map(|built| built.models),
        own_blocks = built.map(|built| built.blocks),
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

/// The views of each of the frames being prepared and drawn, and whether the latest prepared has any.
static CHOSEN: RenderFrameSlot<Drawn> = RenderFrameSlot::new();
static ANY_CHOSEN: AtomicBool = AtomicBool::new(false);
/// Whether the views find their own models on the frame being prepared.
static OWN_MODELS: AtomicBool = AtomicBool::new(false);

/// The frames prepared while a view was asked for, which the views' rates count in.
static FRAME: AtomicU64 = AtomicU64::new(0);
/// The frame each client's view was last chosen on, by its place.
static LAST_DRAWN: [AtomicU64; MAX_CLIENTS] = [const { AtomicU64::new(NEVER_DRAWN) }; MAX_CLIENTS];
const NEVER_DRAWN: u64 = u64::MAX;
/// Whether each client's first view has been logged.
static ANNOUNCED: [AtomicBool; MAX_CLIENTS] = [const { AtomicBool::new(false) }; MAX_CLIENTS];
static OVERFLOWED: AtomicBool = AtomicBool::new(false);
static MOST_DRAWN: AtomicU32 = AtomicU32::new(0);

static LAST_LOG: Mutex<Option<Instant>> = Mutex::new(None);
static WARNED: AtomicBool = AtomicBool::new(false);

/// What the passes of a walk go by.
#[derive(Clone, Copy)]
struct Drawing {
    id: ViewId,
    /// The parts of the scene the view includes.
    quality: ViewQuality,
    frame: u32,
    eyes: EyeViews,
    /// Whether the view is from inside the closed space the eyes are in, and sees none of the world.
    inside: bool,
}

thread_local! {
    /// The view this thread last began to draw.
    static DRAWING: Cell<Option<Drawing>> = const { Cell::new(None) };
}
