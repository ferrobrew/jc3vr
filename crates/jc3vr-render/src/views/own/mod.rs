//! The models an extra view shows, found with its own camera.
//!
//! The eyes' draw lists hold what the eyes can see, at the level of detail that suits them, so a view
//! drawn from them shows nothing the eyes do not and draws a good deal it has no use for. Here a view
//! gets lists of its own:
//!
//! 1. [`build`] runs on the game thread when the engine ends its own draw-list build. It culls the
//!    engine's two worlds of models with the view's camera ([`cull`]), chooses each model's level of
//!    detail for the view ([`detail`]), and collects the entries in a [`ModelSet`] ([`set`]).
//! 2. [`latch`] runs as the frame is dispatched, when the engine records which constant buffer each of
//!    its entries is drawn from, and records it for the view's.
//! 3. The walk opens the set on the draw thread ([`open`]) and draws its entries in place of the eyes'
//!    ([`crate::views::lists`]).
//!
//! The workers that build the eyes' lists note the models they add meanwhile ([`note_seen`]), so that the
//! walk can tell what else those lists hold.
//!
//! Each view of a frame has a set, and there are two frames of them, since the game thread builds one's
//! while the draw thread may still draw the last one's.
//!
//! Only models are found this way. The terrain, the vegetation, the lights, the roads, the water, and
//! the particles a view draws come from the frame's one pick of the world ([`crate::views::shared`]).

use std::{
    sync::atomic::{AtomicU32, AtomicU64, AtomicUsize, Ordering},
    time::{Duration, Instant},
};

use jc3gi::{
    camera::camera_manager::CameraManager,
    graphics_engine::{
        device::GetMasterContext,
        graphics_engine::GraphicsEngine,
        model_instance::{ModelInstanceManager, get_global_lod_factor, get_static_bfbc},
        render_block::RBIInfo,
        render_engine::RenderEngine,
    },
};
use jc3vr_view::views::ViewRequest;
use parking_lot::{Mutex, MutexGuard};

pub(crate) use crate::views::own::set::{ModelSet, is_batch, takes_models};
use crate::{
    tuning::RENDER,
    views::{
        MAX_DRAWN,
        frame::Lens,
        own::{
            cull::{Found, Job, Tests},
            seen::Seen,
            set::OwnPass,
        },
    },
};

mod cull;
mod detail;
mod seen;
mod set;

/// A view's lists, built for one frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Built {
    /// Which of the sets holds them, and the build that filled it.
    set: usize,
    id: u64,
    pub(crate) models: u32,
    pub(crate) blocks: u32,
    pub(crate) dropped: u32,
    pub(crate) cpu: Duration,
}

/// Take the sets of the frame being prepared, one for each view it draws, and note from here on the models
/// the eyes' lists are given. Game thread, before the engine's render update.
pub(super) fn begin() -> [usize; MAX_DRAWN] {
    let turn = NEXT_TURN.fetch_xor(1, Ordering::Relaxed);
    SEEN[turn].clear();
    NOTING.store(turn, Ordering::Release);
    std::array::from_fn(|place| turn * MAX_DRAWN + place)
}

/// Note that the eyes' lists were given the model drawn with `info`. Any thread, while the engine builds
/// them; costs one load while no view wants to know.
#[inline]
pub(crate) fn note_seen(info: *const RBIInfo) {
    if let Some(seen) = SEEN.get(NOTING.load(Ordering::Acquire)) {
        seen.insert(info as usize);
    }
}

/// Stop noting the models of the eyes' lists.
pub(super) fn end() {
    NOTING.store(NOWHERE, Ordering::Release);
}

/// Find the models `request` shows for the set `index`, or `None` when the engine is not ready for it.
///
/// # Safety
///
/// Game thread, during the engine's render update, once the frame's own model culls are done and before
/// the frame is dispatched.
pub(super) unsafe fn build(index: usize, request: &ViewRequest) -> Option<Built> {
    let started = Instant::now();
    // SAFETY: the singletons are live during a render update, and the active camera is the frame's.
    let (engine, renderer, manager, eyes) = unsafe {
        (
            GraphicsEngine::get()?,
            RenderEngine::get()?,
            ModelInstanceManager::get()?,
            CameraManager::get()?.m_ActiveCamera.as_ref()?,
        )
    };
    let tuning = &RENDER.get().views;
    let lens = Lens::new(request, request.size, [eyes.m_Near, eyes.m_Far])
        .widened(tuning.own_margin_deg.to_radians());
    // SAFETY: the engine is up.
    let (camera, tests) = unsafe {
        let camera = lens.engine_camera(eyes, request.size);
        let tests = Tests::new(&camera, manager.m_minScreenspacePercentage * 0.01);
        (camera, tests)
    };

    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    let mut held = SETS[index].lock();
    let set = held.get_or_insert_with(ModelSet::new);
    let found = Found::default();
    // SAFETY: per this function's contract; the device's master context is the game thread's here, as it
    // is for the engine's own build.
    unsafe {
        set.begin(id, renderer, manager);
        let device = engine.m_Device;
        let master = GetMasterContext(device.cast(), std::ptr::null_mut());
        let global = *get_global_lod_factor();
        // The dynamic models' factor never falls below one, as in the engine's own callbacks.
        for (dynamic, world, eyes_factor) in [
            (false, *get_static_bfbc(), eyes.m_FOVFactor),
            (true, manager.m_BFBC, eyes.m_FOVFactor.max(1.0)),
        ] {
            let mut context = set.context(dynamic);
            context.m_Camera = &raw const camera;
            Job {
                context,
                z_pass: set.stand_in(OwnPass::Z),
                dynamic,
                eye: request.pose.position,
                lod_factor: global * eyes_factor * request.zoom.max(1.0),
                tests: &tests,
                device,
                master,
                found: &found,
            }
            .run(world);
        }
    }
    let seen = &SEEN[index / MAX_DRAWN];
    set.finish(seen.complete().then_some(seen));
    Some(Built {
        set: index,
        id,
        models: found.models.into_inner(),
        blocks: found.blocks.into_inner(),
        dropped: found.dropped.into_inner(),
        cpu: started.elapsed(),
    })
}

/// Record the constant buffer each of `built`'s models is drawn from: the last one written, as the
/// engine records for the entries of its own passes. A model the eyes do not see is in none of those.
///
/// # Safety
///
/// Game thread, in the engine's own step for it, once the last frame's draw task is done.
pub(crate) unsafe fn latch(built: Built) {
    let Some(set) = open(built) else {
        return;
    };
    let Some(set) = set.as_ref() else {
        return;
    };
    for &info in set.infos() {
        // SAFETY: the infos are of models alive for the frame, and no draw reads them now. The updates
        // word is only changed atomically.
        unsafe {
            let info = info as *mut RBIInfo;
            let updates = AtomicU32::from_ptr(&raw mut (*info).m_ConstantBufferUpdates)
                .load(Ordering::Acquire);
            let buffers = (*info).m_NumConstantBuffers;
            (*info).m_ConstantBufferDrawIndex = draw_index(updates, buffers);
        }
    }
}

/// The lists of `built`, or `None` when a later build took their place.
pub(crate) fn open(built: Built) -> Option<MutexGuard<'static, Option<ModelSet>>> {
    let set = SETS[built.set].lock();
    set.as_ref()
        .is_some_and(|set| set.id == built.id)
        .then_some(set)
}

/// Free every set, for eject.
pub(super) fn release() {
    for set in &SETS {
        *set.lock() = None;
    }
}

/// The buffer of a ring of `buffers` written last, going by the updates word.
fn draw_index(updates: u32, buffers: u8) -> u8 {
    let count = u32::from(buffers);
    if count == 0 {
        return 0;
    }
    let next = (updates >> RBIInfo::UPDATE_COUNT_SHIFT) % count;
    ((next + count - 1) % count) as u8
}

static SETS: [Mutex<Option<ModelSet>>; 2 * MAX_DRAWN] = [const { Mutex::new(None) }; 2 * MAX_DRAWN];
/// What the eyes' lists were given on each of the two frames.
static SEEN: [Seen; 2] = [const { Seen::new() }; 2];
/// Which of them the workers add to, or [`NOWHERE`].
static NOTING: AtomicUsize = AtomicUsize::new(NOWHERE);
const NOWHERE: usize = usize::MAX;
/// Which of the two frames of sets the next one takes.
static NEXT_TURN: AtomicUsize = AtomicUsize::new(0);
static NEXT_ID: AtomicU64 = AtomicU64::new(1);

#[cfg(test)]
mod tests {
    use super::*;

    /// The ring starts at its first buffer, so after `n` writes the last one is the `n - 1`th.
    #[test]
    fn a_draw_reads_the_buffer_written_last() {
        for writes in 1..10_u32 {
            let updates = writes << RBIInfo::UPDATE_COUNT_SHIFT;
            assert_eq!(u32::from(draw_index(updates, 3)), (writes - 1) % 3);
            assert_eq!(
                draw_index(updates | RBIInfo::CONSTANTS_DIRTY, 3),
                draw_index(updates, 3)
            );
        }
        assert_eq!(draw_index(0, 0), 0);
    }
}
