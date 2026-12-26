#![cfg_attr(any(), rustfmt::skip)]
#[repr(C, align(8))]
/// The water patch manager (`CWaterPatchManager`, a `Base::CSingle` singleton): owns the water
/// reflection pipeline (the distant backdrop, atmosphere, cloud, mesh, and distant-light
/// reflection passes, their dedicated reflection camera, and the distant/full reflection
/// textures), the top-down foam and wake textures, and the CPU-side wave table, and drives the
/// per-frame WaveWorks simulation step via `DoWaveWorksSimulation` from the game update.
pub struct WaterPatchManager {
    _field_0: [u8; 264],
    /// The camera the water reflection passes render from. `UpdateThread` rebuilds its transform
    /// each frame by mirroring the active camera across the water plane, and
    /// [`UpdateReflectionCamera`](crate::water_patch_manager::WaterPatchManager::UpdateReflectionCamera) supplies its projection parameters. The
    /// reflection pre-passes (`PRE_RP_REFLECTION_PRE` through `PRE_RP_REFLECTION_POST`) then draw
    /// the mirrored backdrop, atmosphere, clouds, meshes, and distant lights from it into the
    /// distant/full reflection textures.
    pub m_ReflectionCamera: *mut crate::camera::camera::Camera,
    _field_110: [u8; 274],
    /// Whether the water uses the screen-space water reflection path. When set,
    /// `CNvWaterHighEndRenderBlock::Draw` re-binds the water's fragment reflection slot to the
    /// distant (backdrop) reflection texture in place of the full reflection texture, and
    /// `CNvWaterHighEndRenderBlock::Setup` bakes the flag into the fragment constants for the
    /// shader's reflection-path select.
    pub m_EnableScreenSpaceWaterReflection: bool,
    _field_223: [u8; 5],
}
fn _WaterPatchManager_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0x228], WaterPatchManager>([0u8; 0x228]);
    }
    unreachable!()
}
impl WaterPatchManager {
    pub unsafe fn get() -> Option<&'static mut Self> {
        unsafe {
            let ptr: *mut Self = *(5418079800usize as *mut *mut Self);
            ptr.as_mut()
        }
    }
}
impl WaterPatchManager {
    pub const UpdateReflectionCamera_ADDRESS: usize = 0x14033CD00;
    /// Copies the active camera's dimensions, field of view, and clip distances to the reflection
    /// camera and sets its aspect ratio from the camera manager.
    pub unsafe fn UpdateReflectionCamera(&mut self) {
        unsafe {
            let f: unsafe extern "system" fn(this: *mut Self) = ::std::mem::transmute(
                Self::UpdateReflectionCamera_ADDRESS,
            );
            f(self as *mut Self as _)
        }
    }
    pub const IsCameraBelowWaterLevel_ADDRESS: usize = 0x14033CDD0;
    /// Whether the camera is below the surface of the water: the WaveWorks ocean's
    /// [`m_UnderWater`](crate::graphics_engine::render_block::NvWaterHighEndRenderBlock::m_UnderWater) while it is in use,
    /// and whether the active camera is below the open sea otherwise. `CFogManager::Update` picks the colours of the
    /// fog by it, `CSkyGradient::UpdateRender` draws the underwater gradient, and the ground haze and the characters'
    /// final pose read it too.
    pub unsafe fn IsCameraBelowWaterLevel(&self) -> bool {
        unsafe {
            let f: unsafe extern "system" fn(this: *const Self) -> bool = ::std::mem::transmute(
                Self::IsCameraBelowWaterLevel_ADDRESS,
            );
            f(self as *const Self as _)
        }
    }
}
impl std::convert::AsRef<WaterPatchManager> for WaterPatchManager {
    fn as_ref(&self) -> &WaterPatchManager {
        self
    }
}
impl std::convert::AsMut<WaterPatchManager> for WaterPatchManager {
    fn as_mut(&mut self) -> &mut WaterPatchManager {
        self
    }
}
/// [`water_level_at_camera`](get_water_level_at_camera) without the waves (`NWater::s_CachedAverageWaterLevelAtCamera`), written with it.
pub unsafe fn get_average_water_level_at_camera() -> &'static mut f32 {
    unsafe { &mut *(0x142D4C0E0 as *mut f32) }
}
/// The cull world of the water boxes, the still water that is not the sea: one box for each, whose user data is the
/// water box. Null until the first is made.
pub unsafe fn get_water_box_bfbc() -> &'static mut *mut crate::graphics_engine::bfbc::BFBCContext {
    unsafe { &mut *(0x142EF52B8 as *mut *mut crate::graphics_engine::bfbc::BFBCContext) }
}
/// The height of the water's surface at the active camera, with its waves
/// (`NWater::s_WaterLevelCachedAtCamera`): the level of the sea, or of the water box the camera is over, plus the
/// height of the wave there. `CGameCameraManager::UpdateRender` writes it once a frame, after the camera's.
pub unsafe fn get_water_level_at_camera() -> &'static mut f32 {
    unsafe { &mut *(0x142D4C0E4 as *mut f32) }
}
pub const WaterBoxAddToRenderBFBC_ADDRESS: usize = 0x140368B80;
/// Culls the water boxes with `camera` (`NWater::WaterBoxAddToRenderBFBC`): builds a frustum from its view and
/// projection, runs [`BFBCProcess`](crate::graphics_engine::bfbc::BFBCProcess) over [`water_box_bfbc`](get_water_box_bfbc) with the frustum
/// test alone, and has [`BFBCCallbackWaterBox`](crate::water_patch_manager::BFBCCallbackWaterBox) add the ones that pass. The landscape manager calls it once a
/// frame with the camera manager's active camera.
pub unsafe fn WaterBoxAddToRenderBFBC(camera: *const crate::camera::camera::Camera) {
    unsafe {
        let f: unsafe extern "system" fn(camera: *const crate::camera::camera::Camera) = ::std::mem::transmute(
            WaterBoxAddToRenderBFBC_ADDRESS,
        );
        f(camera)
    }
}
pub const BFBCCallbackWaterBox_ADDRESS: usize = 0x140354E40;
/// Adds the water boxes in `results` to the water's render passes (`NWater::BFBCCallbackWaterBox`). A
/// [`BFBCCallback`](crate::graphics_engine::bfbc::BFBCCallback) that ignores `user`.
pub unsafe fn BFBCCallbackWaterBox(
    bfbc: *mut crate::graphics_engine::bfbc::BFBCContext,
    count: i32,
    user: *mut ::std::ffi::c_void,
    results: *const crate::graphics_engine::bfbc::BFBCResult,
) {
    unsafe {
        let f: unsafe extern "system" fn(
            bfbc: *mut crate::graphics_engine::bfbc::BFBCContext,
            count: i32,
            user: *mut ::std::ffi::c_void,
            results: *const crate::graphics_engine::bfbc::BFBCResult,
        ) = ::std::mem::transmute(BFBCCallbackWaterBox_ADDRESS);
        f(bfbc, count, user, results)
    }
}
