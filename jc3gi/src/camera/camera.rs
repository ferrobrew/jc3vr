#![cfg_attr(any(), rustfmt::skip)]
#[repr(C, align(8))]
pub struct Camera {
    pub m_OrthoValues: crate::types::math::Vector2,
    pub m_OffCenterTiles: i32,
    pub m_OffCenterTileX: i32,
    pub m_OffCenterTileY: i32,
    pub m_PreviousTransformF: crate::types::math::Matrix4,
    pub m_TransformF: crate::types::math::Matrix4,
    pub m_TransformT0: crate::types::math::Matrix4,
    pub m_TransformT1: crate::types::math::Matrix4,
    pub m_ShakeTransform: crate::types::math::Matrix4,
    pub m_ProjectionF: crate::types::math::Matrix4,
    pub m_ViewProjectionF: crate::types::math::Matrix4,
    pub m_PreviousProjF: crate::types::math::Matrix4,
    pub m_PreviousViewF: crate::types::math::Matrix4,
    pub m_PreviousViewProjectionF: crate::types::math::Matrix4,
    pub m_Projection: crate::types::math::Matrix4,
    pub m_View: crate::types::math::Matrix4,
    pub m_ViewProjection: crate::types::math::Matrix4,
    pub m_PreviousProj: crate::types::math::Matrix4,
    pub m_PreviousView: crate::types::math::Matrix4,
    pub m_PreviousViewProjection: crate::types::math::Matrix4,
    pub m_FrustumPlane: [crate::types::math::Plane; 6],
    pub m_AABNormal: [crate::types::math::Vector4; 12],
    pub m_Distance: [f32; 6],
    pub m_ClosestCorner: [crate::camera::camera::Corner; 6],
    pub m_StateBitfield: crate::camera::camera::CameraState,
    _field_55f: [u8; 1],
    pub m_ConePos: crate::types::math::Vector3,
    pub m_ConeAxis: crate::types::math::Vector3,
    pub m_ConeAngleOuterTan: f32,
    pub m_ConeAngleOuterCosReci: f32,
    pub m_FOVT0: f32,
    pub m_FOVT1: f32,
    /// The vertical field of view in radians, interpolated between `m_FOVT0` and `m_FOVT1` by
    /// [`UpdateRender`](crate::camera::camera::Camera::UpdateRender).
    pub m_FOV: f32,
    pub m_FOVProjFactor: f32,
    /// How much larger this field of view shows things than the engine's reference one does: the
    /// ratio of the half-angle tangents, so it is one at the reference and rises as the view narrows
    /// ([`CalculateFovFactor`](crate::camera::camera::Camera::CalculateFovFactor)). [`UpdateRender`](crate::camera::camera::Camera::UpdateRender)
    /// writes it last.
    ///
    /// The active camera's value scales the distances at which detail is chosen, with
    /// [`global_lod_factor`](crate::graphics_engine::model_instance::get_global_lod_factor): static models
    /// take it as it is, models in the dynamic context take it raised to at least one, and characters
    /// take it as it is ([`Character::CalculateModelLod`](crate::character::character::Character::CalculateModelLod)).
    /// `CLandscapeManager::SetupUpdateCtx` also copies it into the vegetation's update context.
    pub m_FOVFactor: f32,
    pub m_Near: f32,
    pub m_Far: f32,
    pub m_FactorR: f32,
    pub m_FactorU: f32,
    pub m_AspectRatio: f32,
    pub m_Width: i32,
    pub m_Height: i32,
}
fn _Camera_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0x5B0], Camera>([0u8; 0x5B0]);
    }
    unreachable!()
}
impl Camera {
    pub const SetWidthHeight_ADDRESS: usize = 0x14009BDF0;
    /// Stores the dimensions and marks the projection dirty.
    pub unsafe fn SetWidthHeight(&mut self, width: i32, height: i32) {
        unsafe {
            let f: unsafe extern "system" fn(this: *mut Self, width: i32, height: i32) = ::std::mem::transmute(
                Self::SetWidthHeight_ADDRESS,
            );
            f(self as *mut Self as _, width, height)
        }
    }
    pub const SetAspectRatio_ADDRESS: usize = 0x14009BD80;
    /// Stores the aspect ratio and marks the projection dirty.
    pub unsafe fn SetAspectRatio(&mut self, aspect: f32) {
        unsafe {
            let f: unsafe extern "system" fn(this: *mut Self, aspect: f32) = ::std::mem::transmute(
                Self::SetAspectRatio_ADDRESS,
            );
            f(self as *mut Self as _, aspect)
        }
    }
    pub const UpdateRender_ADDRESS: usize = 0x1400C3020;
    /// The per-frame camera update: snapshots the previous view-projection, lerps the transform from
    /// `m_TransformT0` to `m_TransformT1` by `dtf`, and recalculates the projection and frustum.
    pub unsafe fn UpdateRender(&mut self, dt: f32, dtf: f32) {
        unsafe {
            let f: unsafe extern "system" fn(this: *mut Self, dt: f32, dtf: f32) = ::std::mem::transmute(
                Self::UpdateRender_ADDRESS,
            );
            f(self as *mut Self as _, dt, dtf)
        }
    }
    pub const SetupRenderCamera_ADDRESS: usize = 0x1400B3B80;
    /// Builds the render-camera matrices once per draw: applies reverse-Z to the projection and the
    /// previous projection, and, when `jitter` is set, the TAA jitter
    /// ([`RenderEngine::ApplyJitterTransform`](crate::graphics_engine::render_engine::RenderEngine::ApplyJitterTransform))
    /// to both, with the same offset (this frame's phase), so a motion vector taken between the two
    /// view-projections carries no jitter. It then rebuilds `m_ViewProjection`,
    /// `m_PreviousViewProjection`, and their `F` copies. Runs at most once per camera, guarded by the
    /// `m_IsRenderCamera` flag. Returns the last matrix-copy destination.
    ///
    /// Only the scene render camera is set up with `jitter` set, once per
    /// [`GraphicsEngine::Draw`](crate::graphics_engine::graphics_engine::GraphicsEngine::Draw); a render
    /// pass's own external camera (reflections, shadows) is set up without it by
    /// [`RenderPass::GetSortCamera`](crate::graphics_engine::render_pass::RenderPass::GetSortCamera) and
    /// [`RenderPass::Draw`](crate::graphics_engine::render_pass::RenderPass::Draw), and
    /// the visibility cull and the shadow fit read the active camera, which is never jittered.
    pub unsafe fn SetupRenderCamera(&mut self, jitter: bool) -> *mut ::std::ffi::c_void {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *mut Self,
                jitter: bool,
            ) -> *mut ::std::ffi::c_void = ::std::mem::transmute(
                Self::SetupRenderCamera_ADDRESS,
            );
            f(self as *mut Self as _, jitter)
        }
    }
    pub const SetComputeView_ADDRESS: usize = 0x14009BDB0;
    /// Sets or clears the `m_ComputeView` flag. When set, [`UpdateRender`](crate::camera::camera::Camera::UpdateRender)
    /// re-derives `m_View` as the inverse of `m_TransformF` each frame instead of reading a supplied
    /// view matrix.
    pub unsafe fn SetComputeView(&mut self, enable: bool) {
        unsafe {
            let f: unsafe extern "system" fn(this: *mut Self, enable: bool) = ::std::mem::transmute(
                Self::SetComputeView_ADDRESS,
            );
            f(self as *mut Self as _, enable)
        }
    }
    pub const CalculateFovFactor_ADDRESS: usize = 0x1400B2310;
    /// Computes [`m_FOVFactor`](crate::camera::camera::Camera::m_FOVFactor) from `m_FOVProjFactor`: the reference field of
    /// view's half-angle tangent over this one's.
    pub unsafe fn CalculateFovFactor(&self) -> f32 {
        unsafe {
            let f: unsafe extern "system" fn(this: *const Self) -> f32 = ::std::mem::transmute(
                Self::CalculateFovFactor_ADDRESS,
            );
            f(self as *const Self as _)
        }
    }
    pub const RecalcProjection_ADDRESS: usize = 0x1400B24F0;
    /// Rebuilds `m_Projection` from the FOV, near, far, and aspect parameters (perspective,
    /// off-center, or orthographic per the `m_UseOffCenter` and `m_Ortho` flags), clears
    /// `m_DirtyProjection`, and applies the reverse-Z remap only when `m_IsRenderCamera` is set.
    pub unsafe fn RecalcProjection(&mut self) {
        unsafe {
            let f: unsafe extern "system" fn(this: *mut Self) = ::std::mem::transmute(
                Self::RecalcProjection_ADDRESS,
            );
            f(self as *mut Self as _)
        }
    }
    pub const UpdateFrustum_ADDRESS: usize = 0x1400B2FC0;
    /// Rebuilds the 6 world-space frustum planes (`m_FrustumPlane`) and the AABB-test acceleration
    /// data from `m_ViewProjection`: it inverts the view-projection, transforms the NDC cube corners to
    /// world space (using `transform`'s translation for the apex), and derives the planes. Reads the
    /// standard-depth `m_ViewProjection` (not the reverse-Z `m_ViewProjectionF`) and asserts
    /// `!m_IsRenderCamera`. Called from [`UpdateRender`](crate::camera::camera::Camera::UpdateRender) when the view is dirty;
    /// the frustum-cull consumers (terrain patches, occlusion) read these planes, not `m_ProjectionF`.
    pub unsafe fn UpdateFrustum(
        &mut self,
        transform: *const crate::types::math::Matrix4,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *mut Self,
                transform: *const crate::types::math::Matrix4,
            ) = ::std::mem::transmute(Self::UpdateFrustum_ADDRESS);
            f(self as *mut Self as _, transform)
        }
    }
    pub const IsBoxVisible_ADDRESS: usize = 0x14009C210;
    /// Tests a world-space axis-aligned box (`CAABox`: min then max corner) against the camera's
    /// frustum planes and AABB-test acceleration data, as rebuilt by
    /// [`UpdateFrustum`](crate::camera::camera::Camera::UpdateFrustum). Returns whether any part of the box is inside.
    pub unsafe fn IsBoxVisible(
        &self,
        aabb: *const [crate::types::math::Vector3; 2],
    ) -> bool {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *const Self,
                aabb: *const [crate::types::math::Vector3; 2],
            ) -> bool = ::std::mem::transmute(Self::IsBoxVisible_ADDRESS);
            f(self as *const Self as _, aabb)
        }
    }
}
impl Camera {
    /// The far-plane default the engine's `Camera` constructor applies; the engine
    /// reads the live value from `m_Far`.
    pub const DEFAULT_FAR_PLANE: f32 = 38400.0;
    /// The near-plane default the engine's `Camera` constructor applies; the engine reads the
    /// live value from `m_Near`.
    pub const DEFAULT_NEAR_PLANE: f32 = 0.1;
}
impl std::convert::AsRef<Camera> for Camera {
    fn as_ref(&self) -> &Camera {
        self
    }
}
impl std::convert::AsMut<Camera> for Camera {
    fn as_mut(&mut self) -> &mut Camera {
        self
    }
}
crate::__bitflags! {
    pub struct CameraState : u8 { const m_UseOffCenter = 1usize as _; const
    m_ScreenshotSeriesRunning = 2usize as _; const m_Ortho = 4usize as _; const
    m_ComputeView = 8usize as _; const m_DirtyProjection = 16usize as _; const
    m_IsRenderCamera = 32usize as _; }
}
fn _CameraState_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0x1], CameraState>([0u8; 0x1]);
    }
    unreachable!()
}
#[derive(Copy, Clone, Default)]
#[repr(C, align(1))]
pub struct Corner {
    pub x: u8,
    pub y: u8,
    pub z: u8,
}
fn _Corner_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0x3], Corner>([0u8; 0x3]);
    }
    unreachable!()
}
impl Corner {}
impl std::convert::AsRef<Corner> for Corner {
    fn as_ref(&self) -> &Corner {
        self
    }
}
impl std::convert::AsMut<Corner> for Corner {
    fn as_mut(&mut self) -> &mut Corner {
        self
    }
}
