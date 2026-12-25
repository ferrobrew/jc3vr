//! The two questions the engine asks of a camera when it picks a frame's world, answered for every camera the
//! world is picked for ([`crate::views::shared`]).
//!
//! `Camera::IsBoxVisible` tests one box, and `BFBCProcess` the boxes of a cull world, a batch at a time in
//! `BFBCProcessFrustumCull`. The parameters of the second carry the other cameras with them:
//! `GetBFBCFrustumParamsForCameraAndTime` marks the ones it hands out
//! ([`crate::hooks::graphics_engine::scene::culling`]), and the culls of the models take the mark off again.
//!
//! The last two detours are for what the GPU picks: they give the passes that a view runs again
//! ([`crate::views`]) the view's camera in place of the frame's.

use std::{
    ffi::c_void,
    mem::MaybeUninit,
    sync::atomic::{AtomicBool, Ordering},
};

use detours_macro::detour;
use glam::Vec3;
use jc3gi::{
    camera::{camera::Camera, camera_manager::CameraManager},
    graphics_engine::{
        bfbc::{
            BFBCAABB, BFBCCalculateCameraFrustum, BFBCCallback, BFBCContext,
            BFBCFrustumCullParameters, BFBCProcess, BFBCProcessFunction, BFBCProcessParameter,
            BFBCProcessState, BFBCStat,
        },
        graphics_engine::{HContext_t, RenderContext},
        model_instance::{ModelInstanceManager, get_static_bfbc},
        render_block::RenderBlockTypeVegUpdate,
        shadow_manager::CullGeometry,
    },
    types::math::Vector3,
    water_patch_manager::{BFBCCallbackWaterBox_ADDRESS, get_water_box_bfbc},
};
use jc3vr_view::{stereo::extra_view, world_view::cull_projection};
use re_utilities::hook_library::HookLibrary;

use crate::views::{self, shared};

pub(super) fn hook_library() -> HookLibrary {
    HookLibrary::new()
        .with_static_binder(&IS_BOX_VISIBLE_BINDER)
        .with_static_binder(&BFBC_PROCESS_BINDER)
        .with_static_binder(&BFBC_PROCESS_FRUSTUM_CULL_BINDER)
        .with_static_binder(&WATER_BOX_ADD_TO_RENDER_BINDER)
        .with_static_binder(&GENERATE_PLANES_BINDER)
        .with_static_binder(&SET_RENDER_CONTEXT_FRUSTUM_BINDER)
        .with_static_binder(&VEG_UPDATE_SETUP_PER_FRAME_DATA_BINDER)
}

// Camera::IsBoxVisible -- the test of one box, which gates the road meshes, the far lights, the wires, and more
// against the active camera. A box that camera does not see passes if another the world is picked for does.
#[detour(address = jc3gi::camera::camera::Camera::IsBoxVisible_ADDRESS)]
fn is_box_visible(this: *const Camera, aabb: *const [Vector3; 2]) -> bool {
    if IS_BOX_VISIBLE.get().unwrap().call(this, aabb) {
        return true;
    }
    // SAFETY: the engine tests a live box, and the camera manager lives for the process.
    unsafe {
        shared::any()
            && CameraManager::get()
                .is_some_and(|cameras| std::ptr::eq(cameras.m_ActiveCamera, this))
            && {
                let [min, max] = (*aabb).map(Vec3::from);
                shared::sees(min, max)
            }
    }
}

// BFBCProcess -- the cull of a whole world of boxes. The models' two worlds are culled with the same marked
// parameters as the rest, on the stack of the task that culls them, but each view finds its own models. The
// static one hands the parameters on to the cull of each collection in it.
#[detour(address = jc3gi::graphics_engine::bfbc::BFBCProcess_ADDRESS)]
#[allow(clippy::too_many_arguments)]
fn bfbc_process(
    bfbc: *mut BFBCContext,
    count: u32,
    process_functions: *const BFBCProcessFunction,
    parameters: *const BFBCProcessParameter,
    states: *mut *mut BFBCProcessState,
    occluder_mask: u16,
    user: *mut c_void,
    callback: BFBCCallback,
    stats: *mut BFBCStat,
) {
    // SAFETY: the singletons are live while the engine culls, and the caller's arrays hold `count` entries.
    // The tasks that cull the models' worlds copy the cached parameters before they pass them on.
    unsafe {
        let models = std::ptr::eq(bfbc, *get_static_bfbc())
            || ModelInstanceManager::get()
                .is_some_and(|manager| std::ptr::eq(bfbc, manager.m_BFBC));
        if models {
            for test in 0..count as usize {
                if *process_functions.add(test)
                    == BFBCProcessFunction::E_BFBC_PROCESSFUNCTION_FRUSTUM_CULL
                {
                    shared::unmark(parameters.add(test).cast_mut().cast());
                }
            }
        }
    }
    BFBC_PROCESS.get().unwrap().call(
        bfbc,
        count,
        process_functions,
        parameters,
        states,
        occluder_mask,
        user,
        callback,
        stats,
    );
}

// BFBCProcessFrustumCull -- the frustum test of one batch of a cull's boxes, on whichever thread runs it.
#[detour(address = jc3gi::graphics_engine::bfbc::BFBCProcessFrustumCull_ADDRESS)]
fn bfbc_process_frustum_cull(
    parameters: *const BFBCFrustumCullParameters,
    boxes: *const BFBCAABB,
    count: i32,
    state: *mut BFBCProcessState,
    flags: *mut u32,
) {
    let original = BFBC_PROCESS_FRUSTUM_CULL.get().unwrap();
    let own = parameters;
    // SAFETY: the engine's own arguments, and the test is the engine's of the same boxes.
    unsafe {
        shared::cull(parameters, count, flags, |parameters, flags| {
            // The state is of the engine's own camera.
            let state = if std::ptr::eq(parameters, own) {
                state
            } else {
                std::ptr::null_mut()
            };
            original.call(parameters, boxes, count, state, flags);
        });
    }
}

// NWater::WaterBoxAddToRenderBFBC -- the cull of the water boxes, which builds its own frustum from the active
// camera's projection. That is narrower than the eyes' fields together, and knows of no other camera, so this
// runs the same cull in its place, with the field the rest of the world is picked with.
#[detour(address = jc3gi::water_patch_manager::WaterBoxAddToRenderBFBC_ADDRESS)]
fn water_box_add_to_render(camera: *const Camera) {
    // SAFETY: the engine passes its live active camera, on the game thread.
    let Some(camera) = (unsafe { camera.as_ref() }) else {
        return;
    };
    let projection = cull_projection(&camera.m_View).unwrap_or(camera.m_ProjectionF);
    // SAFETY: the world is the engine's own or null, and the callback is the engine's. The parameters are a live
    // local that zeroes are a value of, and the engine reads no more of them than is written here.
    unsafe {
        let world = *get_water_box_bfbc();
        if world.is_null() {
            return;
        }
        let mut parameters: BFBCProcessParameter = MaybeUninit::zeroed().assume_init();
        let frustum: *mut BFBCFrustumCullParameters = (&raw mut parameters).cast();
        (*frustum).m_FrustumConditions[0] = BFBCFrustumCullParameters::CONDITION_OUTSIDE;
        (*frustum).m_FrustumCount = 1;
        BFBCCalculateCameraFrustum(
            camera.m_View.data.as_ptr(),
            projection.data.as_ptr(),
            &raw mut (*frustum).m_OccluderFrustums[0],
        );
        shared::mark(frustum);
        BFBCProcess(
            world,
            1,
            &BFBCProcessFunction::E_BFBC_PROCESSFUNCTION_FRUSTUM_CULL,
            &raw const parameters,
            std::ptr::null_mut(),
            0,
            std::ptr::null_mut(),
            std::mem::transmute::<usize, BFBCCallback>(BFBCCallbackWaterBox_ADDRESS),
            std::ptr::null_mut(),
        );
    }
}

// CCullGeometry::GeneratePlanes -- the planes a shadow pass's casters are culled with. A sun cascade's include ones
// that drop the casters whose shadows the active camera cannot see. Another camera may see those shadows, so while
// there is one, a cascade keeps the sides of its own box alone.
#[detour(address = jc3gi::graphics_engine::shadow_manager::CullGeometry::GeneratePlanes_ADDRESS)]
#[allow(clippy::too_many_arguments)]
fn generate_planes(
    this: *mut CullGeometry,
    pass: u32,
    spot: bool,
    light: *const Vector3,
    camera: *const Camera,
    shadow_camera: *const Camera,
    corners: *const c_void,
    cascade: *mut i32,
) {
    GENERATE_PLANES.get().unwrap().call(
        this,
        pass,
        spot,
        light,
        camera,
        shadow_camera,
        corners,
        cascade,
    );
    if spot || !shared::any() {
        return;
    }
    // SAFETY: the shadow manager's own planes, which it has just had written on this thread.
    if let Some(count) = unsafe { this.as_mut() }
        .and_then(|planes| planes.m_NumberOfCullPlanes.get_mut(pass as usize))
    {
        *count = (*count).min(CullGeometry::CASCADE_SIDES);
    }
}

// RenderPass::SetRenderContextFrustum -- the frustum planes in a pass's global constants. The terrain's passes
// take them from the terrain system's camera, whichever camera draws, and a view's walk has its own.
#[detour(address = jc3gi::graphics_engine::render_pass::RenderPass::SetRenderContextFrustum_ADDRESS)]
fn set_render_context_frustum(ctx: *mut RenderContext, camera: *const Camera) {
    let camera = extra_view::current().map_or(camera, |view| view.camera());
    SET_RENDER_CONTEXT_FRUSTUM.get().unwrap().call(ctx, camera);
}

// The plants' update -- its upload of the frame's constants, with the active camera's frustum. Run for a view, it
// is the view's camera that the plants are to be picked for.
#[detour(
    address = jc3gi::graphics_engine::render_block::RenderBlockTypeVegUpdate::SetupPerFrameData_ADDRESS
)]
fn veg_update_setup_per_frame_data(
    this: *const RenderBlockTypeVegUpdate,
    ctx: *mut HContext_t,
    instances: u32,
    frame: u32,
) {
    VEG_UPDATE_SETUP_PER_FRAME_DATA
        .get()
        .unwrap()
        .call(this, ctx, instances, frame);
    let Some(view) = extra_view::current() else {
        return;
    };
    // SAFETY: the engine's own update, whose dispatch follows this call on the draw thread, and the camera of
    // the walk this is part of.
    if let Err(error) = unsafe { views::aim_plants(this, view.camera()) }
        && !PLANTS_FAILED.swap(true, Ordering::Relaxed)
    {
        tracing::warn!(target: "views", "views: a view's plants are the frame's: {error:#}");
    }
}

/// Set once the plants' constants could not be written for a view and that has been logged.
static PLANTS_FAILED: AtomicBool = AtomicBool::new(false);
