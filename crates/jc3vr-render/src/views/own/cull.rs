//! The engine's model cull run once more for a view's camera, and the build of the view's draw lists
//! from what it finds.
//!
//! The eyes' cull hands each model it finds to [`ModelInstanceManager::ShowUpdate`], which must run only
//! once a frame: it stores the level of detail and the fade it chose for the eyes. [`Job::add`] does the
//! same for a view and stores neither ([`detail`]).
//!
//! [`BFBCProcess`] can call back from several threads at once, so a [`Job`] is only read while it runs,
//! but for its counters.

use std::{
    ffi::c_void,
    mem::MaybeUninit,
    slice,
    sync::atomic::{AtomicU32, Ordering},
};

use glam::Vec3;
use jc3gi::{
    camera::camera::Camera,
    graphics_engine::{
        bfbc::{
            BFBCCalculateCameraFrustum, BFBCContext, BFBCFrustumCullParameters, BFBCProcess,
            BFBCProcessFunction, BFBCProcessParameter, BFBCResult,
            BFBCScreenspaceSizeCullParameters,
        },
        device::{Context, Device},
        model_instance::{
            AddToRenderContext, ModelInstance, ModelInstanceFlags, get_lod_distances_sq,
        },
        render_block::RBIInfo,
        render_pass::RenderPass,
    },
    types::math::Vector3,
};

use crate::views::own::{
    detail::{Shown, level, raised_alpha},
    set::ModelSet,
};

/// What a cull tests every model against.
pub(super) struct Tests([BFBCProcessParameter; 2]);

/// The tests in the engine's own order.
const TESTS: [BFBCProcessFunction; 2] = [
    BFBCProcessFunction::E_BFBC_PROCESSFUNCTION_SCREENSPACE_SIZE_CULL,
    BFBCProcessFunction::E_BFBC_PROCESSFUNCTION_FRUSTUM_CULL,
];

impl Tests {
    /// The tests of `camera`'s field, and of at least `min_share` of its picture's height. A view has no
    /// occluders: the engine's are cast from the eyes.
    ///
    /// # Safety
    ///
    /// The engine is up.
    pub(super) unsafe fn new(camera: &Camera, min_share: f32) -> Self {
        let position = Vec3::from_slice(&camera.m_TransformF.data[12..15]);
        // SAFETY: the parameters are plain data that zeroes are a value of. Each is written through the
        // reading its test takes, and the frustum by the engine from two live matrices.
        unsafe {
            let mut tests: [BFBCProcessParameter; 2] = MaybeUninit::zeroed().assume_init();
            let size: *mut BFBCScreenspaceSizeCullParameters = (&raw mut tests[0]).cast();
            size.write(BFBCScreenspaceSizeCullParameters {
                m_EyePosition: Vector3::from(position),
                m_MinScreenspacePercentage: min_share,
                m_FovFactor: (camera.m_FOVT1 * 0.5).tan(),
            });
            let frustum: *mut BFBCFrustumCullParameters = (&raw mut tests[1]).cast();
            (*frustum).m_FrustumConditions[0] = BFBCFrustumCullParameters::CONDITION_OUTSIDE;
            (*frustum).m_FrustumCount = 1;
            BFBCCalculateCameraFrustum(
                camera.m_View.data.as_ptr(),
                camera.m_ProjectionF.data.as_ptr(),
                &raw mut (*frustum).m_OccluderFrustums[0],
            );
            Self(tests)
        }
    }
}

/// What the culls of one view found.
#[derive(Default)]
pub(super) struct Found {
    pub(super) models: AtomicU32,
    pub(super) blocks: AtomicU32,
    /// The blocks left out because the lists were full.
    pub(super) dropped: AtomicU32,
}

/// One world's models being added to a view's lists.
pub(super) struct Job<'a> {
    /// The passes to add to and the camera to test each block against, without a depth pre-pass.
    pub(super) context: AddToRenderContext,
    /// The depth pre-pass, for the models that take one.
    pub(super) z_pass: *mut RenderPass,
    /// Whether the world is the dynamic one, whose hidden models stay in it.
    pub(super) dynamic: bool,
    pub(super) eye: Vec3,
    /// The multiplier on the distances at which every model changes its level of detail.
    pub(super) lod_factor: f32,
    pub(super) tests: &'a Tests,
    pub(super) device: *mut Device,
    pub(super) master: *mut Context,
    pub(super) found: &'a Found,
}

impl Job<'_> {
    /// Add what the view sees of `world` to its lists: a world of models, or for the static one a world
    /// of those.
    ///
    /// # Safety
    ///
    /// `world` is the live world the job is for, no model is added to or removed from it meanwhile, the
    /// eyes' own culls of the frame are done, and the job's pointers are live.
    pub(super) unsafe fn run(&self, world: *mut BFBCContext) {
        let callback = if self.dynamic {
            found_models
        } else {
            found_collections
        };
        // SAFETY: per this function's contract; the call returns once every callback has.
        unsafe { self.cull(world, callback) };
    }

    /// # Safety
    ///
    /// As for [`run`](Self::run), with `callback` the one for the boxes of `world`.
    unsafe fn cull(&self, world: *mut BFBCContext, callback: Callback) {
        if world.is_null() {
            return;
        }
        // The masks the engine culls the two worlds with.
        let occluder_mask = u16::from(self.dynamic);
        // SAFETY: per this function's contract.
        unsafe {
            BFBCProcess(
                world,
                TESTS.len() as u32,
                TESTS.as_ptr(),
                self.tests.0.as_ptr(),
                std::ptr::null_mut(),
                occluder_mask,
                std::ptr::from_ref(self).cast_mut().cast(),
                callback,
                std::ptr::null_mut(),
            );
        }
    }

    /// Add one model to the lists.
    ///
    /// # Safety
    ///
    /// `instance` is a live model of the job's world, which nothing else changes meanwhile.
    unsafe fn add(&self, instance: *mut ModelInstance) {
        // SAFETY: per this function's contract.
        let Some(instance) = (unsafe { instance.as_mut() }) else {
            return;
        };
        let flags = instance.m_Flags;
        if self.dynamic && !flags.contains(ModelInstanceFlags::VISIBLE) {
            return;
        }
        // What the engine draws elsewhere than in the ordinary passes is left to the eyes' lists.
        let alpha = instance.m_RBIInfo.m_aColor[0][3];
        let elsewhere = flags.contains(ModelInstanceFlags::GHOST_EFFECT)
            || (flags.contains(ModelInstanceFlags::FINAL_TRANSPARENT) && alpha < u8::MAX);
        if elsewhere {
            return;
        }
        let shown = Shown {
            flags,
            lod_state: instance.m_LodState,
            alpha,
        };
        let centre =
            (Vec3::from(instance.m_BoundingBox.min) + Vec3::from(instance.m_BoundingBox.max)) * 0.5;
        let sq_distance = centre.distance_squared(self.eye);
        let reach = self.lod_factor * instance.m_LodFactor;
        // SAFETY: a constant table of the engine's.
        let distances = unsafe { get_lod_distances_sq() };
        let Some(level) = level(shown, sq_distance / (reach * reach), distances) else {
            return;
        };
        // SAFETY: a live instance keeps its model, whose blocks and levels are fixed while it is loaded.
        let (blocks, count, ends) = unsafe {
            let Some(model) = instance.m_spModel.as_ref() else {
                return;
            };
            if !model.GetShowLod(level.index) {
                return;
            }
            let mut blocks = std::ptr::null_mut();
            let count = model.GetRenderBlocks(i32::from(level.index), &raw mut blocks) as u32;
            let ends = level.last || !model.GetShowLod(level.index + 1);
            (blocks, count, ends)
        };
        if count == 0 || blocks.is_null() {
            return;
        }
        if self.found.blocks.fetch_add(count, Ordering::Relaxed) + count > ModelSet::CAPACITY {
            self.found.dropped.fetch_add(count, Ordering::Relaxed);
            return;
        }
        self.found.models.fetch_add(1, Ordering::Relaxed);

        let info = &mut instance.m_RBIInfo;
        let mut flags = flags;
        if let Some(alpha) = raised_alpha(shown, level, ends) {
            info.m_aColor[0][3] = alpha;
            // SAFETY: a live, aligned word that is only ever changed atomically.
            unsafe { AtomicU32::from_ptr(&raw mut info.m_ConstantBufferUpdates) }
                .fetch_or(RBIInfo::CONSTANTS_DIRTY, Ordering::AcqRel);
            if alpha == u8::MAX {
                flags.remove(ModelInstanceFlags::CURRENTLY_LODFADING);
            }
        }
        let mut context = self.context;
        if level.index == 0 && flags.contains(ModelInstanceFlags::PREZ_HIGHLOD) {
            context.m_ZPass = self.z_pass;
        }
        // SAFETY: per this function's contract. A model the eyes do not see has had no constants written
        // for the frame, and one they do has none left to write.
        unsafe {
            info.UpdateConstantBuffer(self.device, self.master);
            ModelInstance::ForEachRb_1_1(
                &raw mut context,
                info,
                blocks,
                count,
                flags.bits(),
                sq_distance,
            );
        }
    }
}

type Callback = unsafe extern "system" fn(*mut BFBCContext, i32, *mut c_void, *const BFBCResult);

/// The callback of a world of models.
unsafe extern "system" fn found_models(
    _world: *mut BFBCContext,
    count: i32,
    job: *mut c_void,
    results: *const BFBCResult,
) {
    // SAFETY: `Job::cull` passes the job, which outlives the cull, and the engine as many results as it
    // says, each of which is a model's in a world of models.
    unsafe {
        let job = &*job.cast::<Job>().cast_const();
        for result in slice::from_raw_parts(results, count.max(0) as usize) {
            job.add(result.m_ObjectUserData.cast());
        }
    }
}

/// The callback of the static world, whose boxes are each a collection's own world of models.
unsafe extern "system" fn found_collections(
    _world: *mut BFBCContext,
    count: i32,
    job: *mut c_void,
    results: *const BFBCResult,
) {
    // SAFETY: as in `found_models`, each result here being a collection's world.
    unsafe {
        let job = &*job.cast::<Job>().cast_const();
        for result in slice::from_raw_parts(results, count.max(0) as usize) {
            job.cull(result.m_ObjectUserData.cast(), found_models);
        }
    }
}
