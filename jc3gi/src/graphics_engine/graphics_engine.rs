#![cfg_attr(any(), rustfmt::skip)]
#[repr(i32)]
#[derive(PartialEq, Eq, PartialOrd, Ord, Debug, Copy, Clone)]
pub enum ActiveCursor {
    None = -1isize as _,
    Arrow = 0isize as _,
    Cross = 1isize as _,
    Slider = 2isize as _,
    Zoom = 3isize as _,
}
fn _ActiveCursor_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0x4], ActiveCursor>([0u8; 0x4]);
    }
    unreachable!()
}
#[repr(C, align(4))]
/// A D3D11 rasterizer viewport (`D3D11_VIEWPORT`): the screen-space output rectangle the rasterizer
/// maps NDC into and clips to, plus its depth range.
pub struct D3D11Viewport {
    pub TopLeftX: f32,
    pub TopLeftY: f32,
    pub Width: f32,
    pub Height: f32,
    pub MinDepth: f32,
    pub MaxDepth: f32,
}
fn _D3D11Viewport_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0x18], D3D11Viewport>([0u8; 0x18]);
    }
    unreachable!()
}
impl D3D11Viewport {}
impl std::convert::AsRef<D3D11Viewport> for D3D11Viewport {
    fn as_ref(&self) -> &D3D11Viewport {
        self
    }
}
impl std::convert::AsMut<D3D11Viewport> for D3D11Viewport {
    fn as_mut(&mut self) -> &mut D3D11Viewport {
        self
    }
}
#[repr(C, align(8))]
/// The opaque parameter block passed to
/// [`HandleDrawThreadTask`](crate::graphics_engine::graphics_engine::GraphicsEngine::HandleDrawThreadTask).
pub struct DrawThreadTaskParam {}
impl DrawThreadTaskParam {}
impl std::convert::AsRef<DrawThreadTaskParam> for DrawThreadTaskParam {
    fn as_ref(&self) -> &DrawThreadTaskParam {
        self
    }
}
impl std::convert::AsMut<DrawThreadTaskParam> for DrawThreadTaskParam {
    fn as_mut(&mut self) -> &mut DrawThreadTaskParam {
        self
    }
}
#[repr(C, align(8))]
/// One reflection-proxy depth-history slot in the planar / water reflection state machine
/// (`CGraphicsEngine::SEffectInfo`). The graphics engine holds an array of these in
/// [`GraphicsEngine::m_EffectInfo`](crate::graphics_engine::graphics_engine::GraphicsEngine::m_EffectInfo), and the lifecycle byte advances once per scene dispatch.
pub struct EffectInfo {
    /// The reflection-proxy depth texture: the destination of the `CopyEffectTextures` stage's
    /// [`CopySurfaceToTexture`](crate::graphics_engine::draw::CopySurfaceToTexture) of the
    /// reflection-proxy depth surface, a whole-surface copy at the render size.
    ///
    /// Nothing reads it. Its two accessors, `GetEffectDepthTexture` and `GetEffectTransformRef`, have
    /// no callers and no references in the image, and the passes that use the reflection-proxy depth
    /// sample the live surface rather than a history slot. Skipping the copy leaves the rendered frame
    /// unchanged.
    pub m_DepthTexture: *mut crate::graphics_engine::graphics_engine::HTexture_t,
    pub m_Transform: crate::types::math::Matrix4,
    /// The lifecycle counter, one of the `FRAME_INDEX_*` constants on this type. Any other non-free
    /// value increments once per dispatch.
    pub m_FrameIndex: u8,
    _field_49: [u8; 7],
}
fn _EffectInfo_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0x50], EffectInfo>([0u8; 0x50]);
    }
    unreachable!()
}
impl EffectInfo {}
impl EffectInfo {
    /// The lifecycle value of a slot whose depth was copied this dispatch. The next dispatch
    /// increments it to [`FRAME_INDEX_READY`](crate::graphics_engine::graphics_engine::EffectInfo::FRAME_INDEX_READY).
    pub const FRAME_INDEX_COPIED: u8 = 1;
    /// The lifecycle value of a free slot. The `CopyEffectTextures` stage of
    /// [`GraphicsEngine::HandleDrawThreadTask`](crate::graphics_engine::graphics_engine::GraphicsEngine::HandleDrawThreadTask) copies the reflection-proxy depth into the last free
    /// slot it finds and marks that slot [`FRAME_INDEX_COPIED`](crate::graphics_engine::graphics_engine::EffectInfo::FRAME_INDEX_COPIED).
    pub const FRAME_INDEX_FREE: u8 = 0;
    /// The lifecycle value of the picked slot. The scan stores its index in
    /// [`GraphicsEngine::m_EffectInfoIndex`](crate::graphics_engine::graphics_engine::GraphicsEngine::m_EffectInfoIndex); the stage then writes the render camera's
    /// view-projection into its [`m_Transform`](crate::graphics_engine::graphics_engine::EffectInfo::m_Transform) and resets it to
    /// [`FRAME_INDEX_FREE`](crate::graphics_engine::graphics_engine::EffectInfo::FRAME_INDEX_FREE).
    pub const FRAME_INDEX_PICKED: u8 = 3;
    /// The lifecycle value of a slot whose copy is one dispatch old. The scan promotes it to
    /// [`FRAME_INDEX_PICKED`](crate::graphics_engine::graphics_engine::EffectInfo::FRAME_INDEX_PICKED).
    pub const FRAME_INDEX_READY: u8 = 2;
}
impl std::convert::AsRef<EffectInfo> for EffectInfo {
    fn as_ref(&self) -> &EffectInfo {
        self
    }
}
impl std::convert::AsMut<EffectInfo> for EffectInfo {
    fn as_mut(&mut self) -> &mut EffectInfo {
        self
    }
}
#[repr(i32)]
#[derive(PartialEq, Eq, PartialOrd, Ord, Debug, Copy, Clone)]
/// The result status of [`QueryTimeStampFrequency`](crate::graphics_engine::graphics_engine::QueryTimeStampFrequency).
pub enum FrequencyStatus {
    Ok = 0isize as _,
    Disjoint = 1isize as _,
    Pending = 2isize as _,
}
fn _FrequencyStatus_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0x4], FrequencyStatus>([0u8; 0x4]);
    }
    unreachable!()
}
#[repr(C, align(8))]
pub struct GraphicsEngine {
    _field_0: [u8; 8],
    /// Whether the engine has finished its system initialisation. [`ResizeBuffers`](crate::graphics_engine::graphics_engine::GraphicsEngine::ResizeBuffers)
    /// only applies a resize inline once this is set.
    pub m_HasBeenInitialized: bool,
    _field_9: [u8; 11],
    /// Set by the tail of [`HandleDrawThreadTask`](crate::graphics_engine::graphics_engine::GraphicsEngine::HandleDrawThreadTask) once the
    /// frame's CPU draw has completed (just before
    /// [`m_CPUFinishedDrawingEvent`](crate::graphics_engine::graphics_engine::GraphicsEngine::m_CPUFinishedDrawingEvent) is signalled).
    /// [`WaitForCPUDrawToFinish`](crate::graphics_engine::graphics_engine::GraphicsEngine::WaitForCPUDrawToFinish) returns immediately when
    /// set and otherwise waits on the event.
    pub m_CPUDrawFinished: bool,
    _field_15: [u8; 3],
    /// The Win32 event `HandleDrawThreadTask` signals at its tail;
    /// [`WaitForCPUDrawToFinish`](crate::graphics_engine::graphics_engine::GraphicsEngine::WaitForCPUDrawToFinish) waits on it (infinite)
    /// while [`m_CPUDrawFinished`](crate::graphics_engine::graphics_engine::GraphicsEngine::m_CPUDrawFinished) is clear.
    pub m_CPUFinishedDrawingEvent: *mut ::std::ffi::c_void,
    /// The completion signal (a `u32` that the fragment sets non-zero) of the last fragment that
    /// sorted the passes' draw lists
    /// ([`SortRenderPasses`](crate::graphics_engine::render_engine::RenderEngine::SortRenderPasses)), or null
    /// before the first. [`HandleDrawThreadTask`](crate::graphics_engine::graphics_engine::GraphicsEngine::HandleDrawThreadTask) starts it beside its
    /// own drawing, and spins on the signal at its end without stealing work.
    /// [`WaitForCPUDrawToFinish`](crate::graphics_engine::graphics_engine::GraphicsEngine::WaitForCPUDrawToFinish) drains it first, via the
    /// work-stealing `cpu_fragment::CpuFragmentWaitUntilSignalIsNonZero`.
    pub m_DrawFragmentSignal: *mut u32,
    _field_28: [u8; 8],
    /// Completion signal for the async draw-dispatch CPU fragment that
    /// [`DispatchDraw`](crate::graphics_engine::graphics_engine::GraphicsEngine::DispatchDraw) kicks to run the render passes. The fragment sets
    /// it non-zero on completion; the engine waits on it (via
    /// `cpu_fragment::CpuFragmentWaitUntilSignalIsNonZero`, gated by `CpuPrimaryCount() > 1`) only at the
    /// *next* [`Draw`](crate::graphics_engine::graphics_engine::GraphicsEngine::Draw)'s entry.
    /// [`WaitForCPUDrawToFinish`](crate::graphics_engine::graphics_engine::GraphicsEngine::WaitForCPUDrawToFinish) does *not* wait on it.
    pub m_DrawThreadWorkSignal: u32,
    _field_34: [u8; 84],
    /// The frames remaining before the pending screenshot is written (`SScreenShotData::m_FramesUntilScreenshot`),
    /// negative when none is pending. [`HandleDrawThreadTask`](crate::graphics_engine::graphics_engine::GraphicsEngine::HandleDrawThreadTask) counts it
    /// down once per dispatch, at the point matching [`m_ScreenshotMode`](crate::graphics_engine::graphics_engine::GraphicsEngine::m_ScreenshotMode), and
    /// calls [`SaveScreen`](crate::graphics_engine::graphics_engine::GraphicsEngine::SaveScreen) when it goes negative.
    pub m_FramesUntilScreenshot: i32,
    /// Whether the pending screenshot is taken before or after the UI is drawn
    /// (`SScreenShotData::m_Mode`).
    pub m_ScreenshotMode: crate::graphics_engine::graphics_engine::ScreenshotMode,
    _field_90: [u8; 2],
    /// Whether the pending screenshot also saves the depth buffer (`SScreenShotData::m_SaveDepth`).
    pub m_ScreenshotSaveDepth: bool,
    _field_93: [u8; 117],
    /// The display-mode state machine serviced once per frame by
    /// [`HandleModeChange`](crate::graphics_engine::graphics_engine::GraphicsEngine::HandleModeChange): while idle it applies a deferred
    /// window resize, and while a mode change is pending it applies the fullscreen/adapter change.
    pub m_DisplayModeChangeState: u32,
    _field_10c: [u8; 12],
    /// Set at the tail of [`ApplyResize`](crate::graphics_engine::graphics_engine::GraphicsEngine::ApplyResize) once a resize has been applied
    /// and a valid display mode is in effect.
    pub m_HasNewValidDisplayMode: bool,
    _field_119: [u8; 3],
    /// The pending deferred-resize width, stashed by [`ResizeBuffers`](crate::graphics_engine::graphics_engine::GraphicsEngine::ResizeBuffers)
    /// and consumed by [`HandleModeChange`](crate::graphics_engine::graphics_engine::GraphicsEngine::HandleModeChange).
    pub m_WindowWidth: u32,
    /// The pending deferred-resize height.
    pub m_WindowHeight: u32,
    /// When set, [`ResizeBuffers`](crate::graphics_engine::graphics_engine::GraphicsEngine::ResizeBuffers) applies a resize inline rather than
    /// deferring it; the fullscreen/adapter path sets it around its device reset.
    pub m_SynchronousResize: bool,
    /// Set when a deferred resize is pending in [`m_WindowWidth`](crate::graphics_engine::graphics_engine::GraphicsEngine::m_WindowWidth)/
    /// [`m_WindowHeight`](crate::graphics_engine::graphics_engine::GraphicsEngine::m_WindowHeight), consumed by
    /// [`HandleModeChange`](crate::graphics_engine::graphics_engine::GraphicsEngine::HandleModeChange).
    pub m_HasNewWindowSettings: bool,
    _field_126: [u8; 2],
    pub m_ActiveCursor: crate::graphics_engine::graphics_engine::ActiveCursor,
    _field_12c: [u8; 44],
    /// The cascaded sun-shadow system.
    pub m_ShadowManager: *mut crate::graphics_engine::shadow_manager::ShadowManager,
    _field_160: [u8; 16],
    /// The engine-owned scene render camera: a by-value copy rebuilt each
    /// [`Draw`](crate::graphics_engine::graphics_engine::GraphicsEngine::Draw) by `Camera::SetupRenderCamera` (reverse-Z + jitter, then the
    /// view-projection products from `m_View`). This is the camera the render passes consume;
    /// distinct from the [`CameraManager`](crate::camera::camera_manager::CameraManager)'s camera objects, which are pointers to the gameplay
    /// cameras.
    pub m_RenderCamera: crate::camera::camera::Camera,
    /// The engine-owned render context handed to the render passes: the per-view camera matrices,
    /// the graphics context, and the currently-installed render setup.
    pub m_RenderContext: crate::graphics_engine::graphics_engine::RenderContext,
    pub m_Device: *mut crate::graphics_engine::device::Device,
    _field_eb8: [u8; 16],
    /// Deferred-shading render targets ("GBuffer0".."GBuffer3").
    pub m_GBufferTexture: [*mut crate::graphics_engine::texture::Texture; 4],
    _field_ee8: [u8; 184],
    /// Motion-blur velocity buffer.
    pub m_VelocityBufferTexture: *mut crate::graphics_engine::texture::Texture,
    _field_fa8: [u8; 24],
    /// The occlusion of the volumes placed under and around models, drawn by
    /// [`RP_AO_VOLUMES`](crate::graphics_engine::render_engine::RenderPassId::RP_AO_VOLUMES). The ambient occlusion's
    /// composite multiplies it in.
    pub m_AOVolumeTexture: *mut crate::graphics_engine::texture::Texture,
    _field_fc8: [u8; 136],
    /// The final composite render setup: colour → [`m_BackBufferLinear`](crate::graphics_engine::graphics_engine::GraphicsEngine::m_BackBufferLinear),
    /// depth → the main depth surface. Built by
    /// [`CreateRenderSetups`](crate::graphics_engine::graphics_engine::GraphicsEngine::CreateRenderSetups) against the live swapchain back
    /// buffer and stored as the render context's setup; the HUD and the scene resolve target it.
    pub m_BackBufferRenderSetup: *mut crate::graphics_engine::graphics_engine::HRenderSetup_t,
    /// Main scene depth ("MainDepthBuffer").
    pub m_MainDepthTexture: *mut crate::graphics_engine::texture::Texture,
    /// The render-target surface over [`m_MainDepthTexture`](crate::graphics_engine::graphics_engine::GraphicsEngine::m_MainDepthTexture), built by
    /// [`CreateRenderSetups`](crate::graphics_engine::graphics_engine::GraphicsEngine::CreateRenderSetups) with
    /// [`GetRenderTarget`](crate::graphics_engine::surface::GetRenderTarget). It is the depth target of
    /// the scene and back-buffer render setups, and the depth-stencil view the UI binds alongside
    /// [`m_BackBufferLinear`](crate::graphics_engine::graphics_engine::GraphicsEngine::m_BackBufferLinear).
    pub m_MainDepthSurface: *mut crate::graphics_engine::texture::Texture,
    /// Main scene HDR color ("MainColorBuffer").
    pub m_MainColorBuffer: *mut crate::graphics_engine::texture::Texture,
    _field_1070: [u8; 8],
    /// Hi-Z / downsampled depth ("DownsampledDepth").
    pub m_DownSampledDepthTexture: *mut crate::graphics_engine::texture::Texture,
    _field_1080: [u8; 32],
    /// Reflection-proxy depth-history (planar / water reflection state machine).
    pub m_EffectInfo: [crate::graphics_engine::graphics_engine::EffectInfo; 5],
    /// Final linear back buffer ("BackBufferLinear").
    pub m_BackBufferLinear: *mut crate::graphics_engine::texture::Texture,
    /// The post-effect render setup: colour[0] is the raw device back-buffer surface, with no
    /// depth. Built by [`CreateRenderSetups`](crate::graphics_engine::graphics_engine::GraphicsEngine::CreateRenderSetups) alongside
    /// [`m_BackBufferRenderSetup`](crate::graphics_engine::graphics_engine::GraphicsEngine::m_BackBufferRenderSetup) and bound by
    /// [`HandleDrawThreadTask`](crate::graphics_engine::graphics_engine::GraphicsEngine::HandleDrawThreadTask) for the world filters and the
    /// post-effect stack.
    pub m_PostEffectRenderSetup: *mut crate::graphics_engine::graphics_engine::HRenderSetup_t,
    _field_1240: [u8; 4],
    /// The device's display width, copied from `Graphics::GetDeviceInfo` by
    /// [`ApplyResize`](crate::graphics_engine::graphics_engine::GraphicsEngine::ApplyResize) and [`ApplyMode`](crate::graphics_engine::graphics_engine::GraphicsEngine::ApplyMode).
    pub m_DeviceDisplayWidth: u32,
    /// The device's display height, copied alongside
    /// [`m_DeviceDisplayWidth`](crate::graphics_engine::graphics_engine::GraphicsEngine::m_DeviceDisplayWidth).
    pub m_DeviceDisplayHeight: u32,
    _field_124c: [u8; 12],
    /// The smallest width [`UpdateDynamicResolution`](crate::graphics_engine::graphics_engine::GraphicsEngine::UpdateDynamicResolution) renders at,
    /// `max(32, 4 * width / 5)`, recomputed by [`ApplyResize`](crate::graphics_engine::graphics_engine::GraphicsEngine::ApplyResize) and
    /// [`ApplyMode`](crate::graphics_engine::graphics_engine::GraphicsEngine::ApplyMode).
    pub m_MinRenderWidth: u32,
    /// The smallest height [`UpdateDynamicResolution`](crate::graphics_engine::graphics_engine::GraphicsEngine::UpdateDynamicResolution) renders at,
    /// `max(32, 4 * height / 5)`.
    pub m_MinRenderHeight: u32,
    _field_1260: [u8; 8],
    /// The render setups [`UpdateDynamicResolution`](crate::graphics_engine::graphics_engine::GraphicsEngine::UpdateDynamicResolution) gives a viewport
    /// of the current render size.
    pub m_DynamicResolutionSetups: crate::types::std_vector::Vector<
        *mut crate::graphics_engine::graphics_engine::HRenderSetup_t,
    >,
    /// The applied window width, written by [`ApplyResize`](crate::graphics_engine::graphics_engine::GraphicsEngine::ApplyResize) (the clamped resize
    /// width) and [`ApplyMode`](crate::graphics_engine::graphics_engine::GraphicsEngine::ApplyMode) (the new mode's width).
    /// [`UpdateDynamicResolution`](crate::graphics_engine::graphics_engine::GraphicsEngine::UpdateDynamicResolution) then keeps the current render
    /// width here, between [`m_MinRenderWidth`](crate::graphics_engine::graphics_engine::GraphicsEngine::m_MinRenderWidth) and
    /// [`m_DeviceDisplayWidth`](crate::graphics_engine::graphics_engine::GraphicsEngine::m_DeviceDisplayWidth).
    pub m_AppliedWidth: u32,
    /// The applied window height, written alongside [`m_AppliedWidth`](crate::graphics_engine::graphics_engine::GraphicsEngine::m_AppliedWidth).
    pub m_AppliedHeight: u32,
    /// The G-buffer UV scale the fullscreen reconstruction vertex shaders apply (`UVScale`, their
    /// vertex `cb1[5].xy`). `CRenderPass::SetupRenderContext` copies it into
    /// [`RenderContext::m_UVScale`](crate::graphics_engine::graphics_engine::RenderContext::m_UVScale) each pass, and the clustered lighting
    /// resolve uploads it from there. [`UpdateDynamicResolution`](crate::graphics_engine::graphics_engine::GraphicsEngine::UpdateDynamicResolution)
    /// writes it as the current render size over the display size.
    pub m_UVScale: [f32; 2],
    _field_1298: [u8; 4],
    /// Set to request an output-gamma change; [`Draw`](crate::graphics_engine::graphics_engine::GraphicsEngine::Draw) applies it through
    /// `Graphics::SetOutputGamma` under the context lock and clears it.
    pub m_OutputGammaChanged: bool,
    _field_129d: [u8; 11],
    /// A QPC timestamp from which [`HandleDrawThreadTask`](crate::graphics_engine::graphics_engine::GraphicsEngine::HandleDrawThreadTask) measures
    /// [`m_CPUDrawStallDuration`](crate::graphics_engine::graphics_engine::GraphicsEngine::m_CPUDrawStallDuration). Its writer has not been
    /// traced.
    pub m_CPUDrawStallTime: u64,
    /// Seconds from [`m_CPUDrawStallTime`](crate::graphics_engine::graphics_engine::GraphicsEngine::m_CPUDrawStallTime) to the end of
    /// [`HandleDrawThreadTask`](crate::graphics_engine::graphics_engine::GraphicsEngine::HandleDrawThreadTask), written at its tail.
    pub m_CPUDrawStallDuration: f32,
    /// The dispatch's CPU draw time in seconds, from [`draw_start_time`](get_draw_start_time) to the end of
    /// [`HandleDrawThreadTask`](crate::graphics_engine::graphics_engine::GraphicsEngine::HandleDrawThreadTask), written at its tail
    /// (`m_DrawTime`).
    pub m_DrawTime: f32,
    /// The anisotropy level the render-block types were last created with. [`Draw`](crate::graphics_engine::graphics_engine::GraphicsEngine::Draw)
    /// recreates every render-block type when it differs from [`m_Aniso`](crate::graphics_engine::graphics_engine::GraphicsEngine::m_Aniso), then copies
    /// it over.
    pub m_OldAniso: u8,
    /// The requested anisotropy level, copied per pass into the render context.
    pub m_Aniso: u8,
    _field_12ba: [u8; 2],
    /// Whether soft particles are enabled
    /// ([`RenderContextFlags::m_UseSoftParticles`](crate::graphics_engine::graphics_engine::RenderContextFlags::m_UseSoftParticles)).
    pub m_SoftParticlesEnabled: bool,
    /// Whether point-light specular is enabled
    /// ([`RenderContextFlags::m_UsePointLightSpecular`](crate::graphics_engine::graphics_engine::RenderContextFlags::m_UsePointLightSpecular)).
    pub m_PointLightSpecularEnabled: bool,
    /// Whether [`HandleDrawThreadTask`](crate::graphics_engine::graphics_engine::GraphicsEngine::HandleDrawThreadTask) renders the 3D scene
    /// this frame (GBuffer, world, post-effects) rather than only the UI. [`Draw`](crate::graphics_engine::graphics_engine::GraphicsEngine::Draw)
    /// sets it from the game state and the UI's static-background grab: it is cleared while a
    /// full-screen UI with a static background is shown (pause / map / menus), in which case the draw
    /// thread clears the target to transparent instead of rendering the scene.
    pub m_DrawScene: bool,
    /// Set on the first frame (by `CGraphicsEngine::InitializeSystem`) so the [`Draw`](crate::graphics_engine::graphics_engine::GraphicsEngine::Draw)
    /// prologue skips its [`Flip`](crate::graphics_engine::graphics_engine::GraphicsEngine::Flip) once; the prologue clears it after the check
    /// (`m_FirstFrame`).
    pub m_FirstFrame: bool,
    _field_12c0: [u8; 8],
    /// Index of the reflection-proxy slot picked this frame.
    pub m_EffectInfoIndex: u32,
    _field_12cc: [u8; 52],
    /// The currently-loaded shader bundle name, compared by
    /// [`LoadShaderBundle`](crate::graphics_engine::graphics_engine::GraphicsEngine::LoadShaderBundle) to skip a same-name reload. The
    /// bundle names are `"Shaders"` / `"ShadersLowShadows"` (and the Intel `"ShadersConstMath*"`
    /// variants).
    pub m_CurrentBundleName: crate::types::std_string::String,
    _field_1320: [u8; 3056],
}
fn _GraphicsEngine_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0x1F10], GraphicsEngine>([0u8; 0x1F10]);
    }
    unreachable!()
}
impl GraphicsEngine {
    pub unsafe fn get() -> Option<&'static mut Self> {
        unsafe {
            let ptr: *mut Self = *(5417121520usize as *mut *mut Self);
            ptr.as_mut()
        }
    }
}
impl GraphicsEngine {
    pub const WaitForCPUDrawToFinish_ADDRESS: usize = 0x1400C4690;
    /// Blocks until the frame's CPU draw has completed: first drains an outstanding sort
    /// fragment via [`m_DrawFragmentSignal`](crate::graphics_engine::graphics_engine::GraphicsEngine::m_DrawFragmentSignal) (a
    /// work-stealing wait -- see
    /// `cpu_fragment::CpuFragmentWaitUntilSignalIsNonZero`),
    /// then waits on [`m_CPUFinishedDrawingEvent`](crate::graphics_engine::graphics_engine::GraphicsEngine::m_CPUFinishedDrawingEvent)
    /// unless [`m_CPUDrawFinished`](crate::graphics_engine::graphics_engine::GraphicsEngine::m_CPUDrawFinished) is already set. Because of
    /// the work-stealing drain, only threads the fragment system knows may call it.
    pub unsafe fn WaitForCPUDrawToFinish(&mut self) {
        unsafe {
            let f: unsafe extern "system" fn(this: *mut Self) = ::std::mem::transmute(
                Self::WaitForCPUDrawToFinish_ADDRESS,
            );
            f(self as *mut Self as _)
        }
    }
    pub const UpdateDynamicResolution_ADDRESS: usize = 0x1400B8C60;
    /// The dynamic resolution's per-frame step, called from the [`Draw`](crate::graphics_engine::graphics_engine::GraphicsEngine::Draw) prologue with
    /// the engine's copy of the previous frame's camera and the active camera. When its two enable
    /// flags are set, it lowers the render size ([`m_AppliedWidth`](crate::graphics_engine::graphics_engine::GraphicsEngine::m_AppliedWidth) and
    /// [`m_AppliedHeight`](crate::graphics_engine::graphics_engine::GraphicsEngine::m_AppliedHeight)) by a step while the device's reported frame time
    /// is over a target and the camera is moving, and raises it again under the target; it only ever
    /// lowers it on an Intel adapter. Otherwise it holds the display size.
    ///
    /// Either way it clamps the size, writes [`m_UVScale`](crate::graphics_engine::graphics_engine::GraphicsEngine::m_UVScale), and hands it to
    /// [`ScaleRenderSetups`](crate::graphics_engine::graphics_engine::ScaleRenderSetups) for [`m_DynamicResolutionSetups`](crate::graphics_engine::graphics_engine::GraphicsEngine::m_DynamicResolutionSetups).
    /// IDA labels this address `CGameStateRun::UpdatePostEffectEdit`.
    pub unsafe fn UpdateDynamicResolution(
        &mut self,
        previous_camera: *const crate::camera::camera::Camera,
        camera: *const crate::camera::camera::Camera,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *mut Self,
                previous_camera: *const crate::camera::camera::Camera,
                camera: *const crate::camera::camera::Camera,
            ) = ::std::mem::transmute(Self::UpdateDynamicResolution_ADDRESS);
            f(self as *mut Self as _, previous_camera, camera)
        }
    }
    pub const Draw_ADDRESS: usize = 0x1400F4170;
    /// The graphics entry point: runs the per-frame prologue (presents the previous frame, advances
    /// the clock and constant-buffer pools), then dispatches this frame's draw.
    pub unsafe fn Draw(&mut self, dt: f32) {
        unsafe {
            let f: unsafe extern "system" fn(this: *mut Self, dt: f32) = ::std::mem::transmute(
                Self::Draw_ADDRESS,
            );
            f(self as *mut Self as _, dt)
        }
    }
    pub const Flip_ADDRESS: usize = 0x1400B89D0;
    /// Presents the previous frame's back buffer.
    pub unsafe fn Flip(&mut self) {
        unsafe {
            let f: unsafe extern "system" fn(this: *mut Self) = ::std::mem::transmute(
                Self::Flip_ADDRESS,
            );
            f(self as *mut Self as _)
        }
    }
    pub const DispatchDraw_ADDRESS: usize = 0x1400F3A30;
    /// Queues this frame's render work on the render thread.
    pub unsafe fn DispatchDraw(&mut self) {
        unsafe {
            let f: unsafe extern "system" fn(this: *mut Self) = ::std::mem::transmute(
                Self::DispatchDraw_ADDRESS,
            );
            f(self as *mut Self as _)
        }
    }
    pub const HandleDrawThreadTask_ADDRESS: usize = 0x1400F1D10;
    /// The render-thread body: GBuffer, lighting, post-effects, and UI.
    pub unsafe fn HandleDrawThreadTask(
        &mut self,
        param: *mut crate::graphics_engine::graphics_engine::DrawThreadTaskParam,
    ) -> u32 {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *mut Self,
                param: *mut crate::graphics_engine::graphics_engine::DrawThreadTaskParam,
            ) -> u32 = ::std::mem::transmute(Self::HandleDrawThreadTask_ADDRESS);
            f(self as *mut Self as _, param)
        }
    }
    pub const TextureCachePlatformUpdate_ADDRESS: usize = 0x1400C46D0;
    /// A draw-prologue step. Copies the active camera into the engine-owned render-camera slot, runs
    /// [`Camera::SetupRenderCamera`](crate::camera::camera::Camera::SetupRenderCamera) on it, publishes it as the camera manager's render camera, then
    /// runs the per-frame texture-cache update under the context lock.
    pub unsafe fn TextureCachePlatformUpdate(
        &mut self,
        ctx: *mut crate::graphics_engine::graphics_engine::HContext_t,
        dt: f32,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *mut Self,
                ctx: *mut crate::graphics_engine::graphics_engine::HContext_t,
                dt: f32,
            ) = ::std::mem::transmute(Self::TextureCachePlatformUpdate_ADDRESS);
            f(self as *mut Self as _, ctx, dt)
        }
    }
    pub const CreateRenderSetups_ADDRESS: usize = 0x1400CE930;
    /// Creates every scene render target and render setup. Each scene target
    /// (main depth/colour, the four GBuffers, velocity, downsampled depth, the reflection-proxy
    /// targets, the AO volume, and the `VfxDepthCopy_%d` slots) is sized from
    /// `device_info`'s [`m_DisplayWidth`](crate::graphics_engine::device::DeviceInfo::m_DisplayWidth)/
    /// [`m_DisplayHeight`](crate::graphics_engine::device::DeviceInfo::m_DisplayHeight) (some at half
    /// resolution), so it can be re-run at any size by passing a modified copy. The final
    /// `BackBufferLinear` alias plus [`m_BackBufferRenderSetup`](crate::graphics_engine::graphics_engine::GraphicsEngine::m_BackBufferRenderSetup)
    /// and the post-effect setup are instead built against the live swapchain surface via
    /// `GetDeviceSurface(BackBuffer)`, independent of
    /// `device_info`. Per-pass viewports follow the bound target's size. Assumes the previously
    /// created setups have been torn down
    /// ([`DestroyRenderSetups`](crate::graphics_engine::graphics_engine::GraphicsEngine::DestroyRenderSetups)) and that no draw is in flight.
    ///
    /// The return value is undefined. The declared C++ return type is `bool`, but the compiled
    /// code has no final `return 1`: the last instruction before the
    /// epilogue is the trailing [`CreateRenderSetup`](crate::graphics_engine::surface::CreateRenderSetup) call, so `al` carries the low byte of the
    /// pointer it returned. The result therefore carries no success information.
    pub unsafe fn CreateRenderSetups(
        &mut self,
        device_info: *const crate::graphics_engine::device::DeviceInfo,
    ) -> bool {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *mut Self,
                device_info: *const crate::graphics_engine::device::DeviceInfo,
            ) -> bool = ::std::mem::transmute(Self::CreateRenderSetups_ADDRESS);
            f(self as *mut Self as _, device_info)
        }
    }
    pub const DestroyRenderSetups_ADDRESS: usize = 0x1400C4090;
    /// Destroys every scene render target, surface, and render setup created by
    /// [`CreateRenderSetups`](crate::graphics_engine::graphics_engine::GraphicsEngine::CreateRenderSetups), including the `BackBufferLinear`
    /// alias, after first unbinding the active setup. The swapchain back buffer itself is not touched.
    /// Pass-owned render targets (post-effect, SSAO, SSR, anti-aliasing pools) are not freed here — the
    /// registered resize callbacks re-allocate those.
    pub unsafe fn DestroyRenderSetups(&mut self) {
        unsafe {
            let f: unsafe extern "system" fn(this: *mut Self) = ::std::mem::transmute(
                Self::DestroyRenderSetups_ADDRESS,
            );
            f(self as *mut Self as _)
        }
    }
    pub const ApplyResize_ADDRESS: usize = 0x1400CFA90;
    /// Applies a resize: tears down the render setups, has the UI drop its references, resizes the
    /// swapchain (the device-level [`ResizeBuffers`](crate::graphics_engine::device::ResizeBuffers)), re-creates the render
    /// setups at the new size ([`CreateRenderSetups`](crate::graphics_engine::graphics_engine::GraphicsEngine::CreateRenderSetups)), runs every
    /// registered resize callback (which re-sizes the pass-owned pools), restores the UI, and updates
    /// the camera aspect and window params. Called from
    /// [`HandleModeChange`](crate::graphics_engine::graphics_engine::GraphicsEngine::HandleModeChange) in the [`Draw`](crate::graphics_engine::graphics_engine::GraphicsEngine::Draw)
    /// prologue, so it runs on the main thread with no draw in flight.
    pub unsafe fn ApplyResize(&mut self, width: u32, height: u32) {
        unsafe {
            let f: unsafe extern "system" fn(this: *mut Self, width: u32, height: u32) = ::std::mem::transmute(
                Self::ApplyResize_ADDRESS,
            );
            f(self as *mut Self as _, width, height)
        }
    }
    pub const ResizeBuffers_ADDRESS: usize = 0x1400D43C0;
    /// The resize request entry. Applies the resize inline via
    /// [`ApplyResize`](crate::graphics_engine::graphics_engine::GraphicsEngine::ApplyResize) when
    /// [`m_SynchronousResize`](crate::graphics_engine::graphics_engine::GraphicsEngine::m_SynchronousResize) and
    /// [`m_HasBeenInitialized`](crate::graphics_engine::graphics_engine::GraphicsEngine::m_HasBeenInitialized) are set; otherwise it stashes the
    /// dimensions in [`m_WindowWidth`](crate::graphics_engine::graphics_engine::GraphicsEngine::m_WindowWidth)/
    /// [`m_WindowHeight`](crate::graphics_engine::graphics_engine::GraphicsEngine::m_WindowHeight) and defers to the next
    /// [`HandleModeChange`](crate::graphics_engine::graphics_engine::GraphicsEngine::HandleModeChange).
    pub unsafe fn ResizeBuffers(&mut self, width: u32, height: u32) {
        unsafe {
            let f: unsafe extern "system" fn(this: *mut Self, width: u32, height: u32) = ::std::mem::transmute(
                Self::ResizeBuffers_ADDRESS,
            );
            f(self as *mut Self as _, width, height)
        }
    }
    pub const ApplyMode_ADDRESS: usize = 0x1400F3AF0;
    /// Applies a pending display-mode change (fullscreen, resolution, or adapter): has the UI drop its
    /// device references, rebuilds the device through `Graphics::ResetDevice` with the new
    /// parameters, updates the graphics params, the cursor,
    /// [`m_DeviceDisplayWidth`](crate::graphics_engine::graphics_engine::GraphicsEngine::m_DeviceDisplayWidth)/[`m_DeviceDisplayHeight`](crate::graphics_engine::graphics_engine::GraphicsEngine::m_DeviceDisplayHeight),
    /// [`m_AppliedWidth`](crate::graphics_engine::graphics_engine::GraphicsEngine::m_AppliedWidth)/[`m_AppliedHeight`](crate::graphics_engine::graphics_engine::GraphicsEngine::m_AppliedHeight), and the
    /// smallest render size, re-binds [`m_BackBufferRenderSetup`](crate::graphics_engine::graphics_engine::GraphicsEngine::m_BackBufferRenderSetup), and
    /// restores the UI. Returns whether the device reset succeeded.
    pub unsafe fn ApplyMode(&mut self) -> bool {
        unsafe {
            let f: unsafe extern "system" fn(this: *mut Self) -> bool = ::std::mem::transmute(
                Self::ApplyMode_ADDRESS,
            );
            f(self as *mut Self as _)
        }
    }
    pub const InitializeSystem_ADDRESS: usize = 0x1400F4560;
    /// The one-time startup bring-up of the graphics engine (`CGraphicsEngine::InitializeSystem`,
    /// virtual): creates the device (with a hardcoded `ABGR32` front-buffer format), selects the shader
    /// bundle (the `"ShadersConstMath"` variants on Intel adapters), creates the render setups, the
    /// shadow and reflective-shadow managers, and the GPU profiler, and sets
    /// [`m_FirstFrame`](crate::graphics_engine::graphics_engine::GraphicsEngine::m_FirstFrame).
    pub unsafe fn InitializeSystem(&mut self, ctx: *const ::std::ffi::c_void) -> bool {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *mut Self,
                ctx: *const ::std::ffi::c_void,
            ) -> bool = ::std::mem::transmute(Self::InitializeSystem_ADDRESS);
            f(self as *mut Self as _, ctx)
        }
    }
    pub const HandleModeChange_ADDRESS: usize = 0x1400F40C0;
    /// Services the display-mode state machine once per frame from the [`Draw`](crate::graphics_engine::graphics_engine::GraphicsEngine::Draw)
    /// prologue: applies a deferred resize ([`ApplyResize`](crate::graphics_engine::graphics_engine::GraphicsEngine::ApplyResize)) when one is
    /// pending, or the fullscreen/adapter change when a mode change is pending, then reconciles the
    /// flip interval. It runs after the previous frame's draw dispatch has drained and before the
    /// current frame is dispatched.
    pub unsafe fn HandleModeChange(&mut self) {
        unsafe {
            let f: unsafe extern "system" fn(this: *mut Self) = ::std::mem::transmute(
                Self::HandleModeChange_ADDRESS,
            );
            f(self as *mut Self as _)
        }
    }
    pub const SaveScreen_ADDRESS: usize = 0x1400DEC90;
    /// Writes the pending screenshot to disk: saves `surface` to the requested colour filename
    /// (and, when the request asked for depth, `depth_texture` to the depth filename) through the
    /// device's texture-to-file writer, marks the screenshot request done, and clears a filename
    /// whose write failed. Called from the draw thread once the frame the request was made on has
    /// finished compositing, with the engine's
    /// [`m_BackBufferLinear`](crate::graphics_engine::graphics_engine::GraphicsEngine::m_BackBufferLinear) as the surface. IDA labels this
    /// address `NGraphicsEngine::CGPUProfiler::EndFrame`.
    pub unsafe fn SaveScreen(
        &mut self,
        surface: *mut crate::graphics_engine::texture::Texture,
        depth_texture: *mut crate::graphics_engine::texture::Texture,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *mut Self,
                surface: *mut crate::graphics_engine::texture::Texture,
                depth_texture: *mut crate::graphics_engine::texture::Texture,
            ) = ::std::mem::transmute(Self::SaveScreen_ADDRESS);
            f(self as *mut Self as _, surface, depth_texture)
        }
    }
    pub const LoadShaderBundle_ADDRESS: usize = 0x1400DE9A0;
    /// Loads (or reloads) the named shader bundle and re-creates every shader holder from it, but only
    /// if `name` differs from [`m_CurrentBundleName`](crate::graphics_engine::graphics_engine::GraphicsEngine::m_CurrentBundleName).
    /// Re-creating the holders routes every shader through
    /// `Graphics::CreateFragmentProgram`. The bundle names are `"Shaders"` / `"ShadersLowShadows"`
    /// (and the Intel `"ShadersConstMath*"` variants), selected by shadow quality in
    /// `CSettingsManager::UpdateSettings`. `name` is a NUL-terminated C string.
    pub unsafe fn LoadShaderBundle(&mut self, name: *const u8) -> bool {
        unsafe {
            let f: unsafe extern "system" fn(this: *mut Self, name: *const u8) -> bool = ::std::mem::transmute(
                Self::LoadShaderBundle_ADDRESS,
            );
            f(self as *mut Self as _, name)
        }
    }
    pub const SetCursor_ADDRESS: usize = 0x1400A1AB0;
    /// Sets [`m_ActiveCursor`](crate::graphics_engine::graphics_engine::GraphicsEngine::m_ActiveCursor) and, when it changed, posts
    /// `WM_SETCURSOR` to the game window so [`WndProc`](crate::window::WndProc) runs
    /// [`UpdateCursor`](crate::graphics_engine::graphics_engine::GraphicsEngine::UpdateCursor). `COverlayUI` drives it: `Arrow` when the
    /// overlay cursor becomes visible, `None` when it hides.
    pub unsafe fn SetCursor(
        &mut self,
        cursor: crate::graphics_engine::graphics_engine::ActiveCursor,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *mut Self,
                cursor: crate::graphics_engine::graphics_engine::ActiveCursor,
            ) = ::std::mem::transmute(Self::SetCursor_ADDRESS);
            f(self as *mut Self as _, cursor)
        }
    }
    pub const UpdateCursor_ADDRESS: usize = 0x1400A1AF0;
    /// Applies [`m_ActiveCursor`](crate::graphics_engine::graphics_engine::GraphicsEngine::m_ActiveCursor) to the OS: for `None` it sets a
    /// null `HCURSOR` and clips the cursor to the client rect (when the window is foreground);
    /// otherwise it unclips and sets `GraphicsParams::m_Cursors[cursor]`. The entries are
    /// loaded at startup as the system `IDC_ARROW`, `IDC_CROSS`, `IDC_HAND`, and `IDC_NO`
    /// cursors. Called from [`WndProc`](crate::window::WndProc) on `WM_SETCURSOR`.
    pub unsafe fn UpdateCursor(&mut self) {
        unsafe {
            let f: unsafe extern "system" fn(this: *mut Self) = ::std::mem::transmute(
                Self::UpdateCursor_ADDRESS,
            );
            f(self as *mut Self as _)
        }
    }
}
impl std::convert::AsRef<GraphicsEngine> for GraphicsEngine {
    fn as_ref(&self) -> &GraphicsEngine {
        self
    }
}
impl std::convert::AsMut<GraphicsEngine> for GraphicsEngine {
    fn as_mut(&mut self) -> &mut GraphicsEngine {
        self
    }
}
#[repr(C, align(8))]
pub struct GraphicsParams {
    pub m_AppTitle: *const u8,
    pub m_Cursors: [crate::graphics_engine::graphics_engine::HICON; 4],
    pub m_Hwnd: crate::graphics_engine::graphics_engine::HWND,
    pub m_FullscreenWidth: i32,
    pub m_FullscreenHeight: i32,
    pub m_WindowedWidth: i32,
    pub m_WindowedHeight: i32,
    pub m_Fullscreen: bool,
    pub m_HighResShadows: bool,
    _field_42: [u8; 2],
    pub m_Width: u32,
    pub m_Height: u32,
    pub m_IsHighDef: bool,
    _field_4d: [u8; 3],
    pub m_DisplayPresentationInterval: u32,
    pub m_RendertargetCount: u32,
    pub m_RefreshRate: u16,
    _field_5a: [u8; 22],
}
fn _GraphicsParams_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0x70], GraphicsParams>([0u8; 0x70]);
    }
    unreachable!()
}
impl GraphicsParams {}
impl std::convert::AsRef<GraphicsParams> for GraphicsParams {
    fn as_ref(&self) -> &GraphicsParams {
        self
    }
}
impl std::convert::AsMut<GraphicsParams> for GraphicsParams {
    fn as_mut(&mut self) -> &mut GraphicsParams {
        self
    }
}
#[repr(C, align(8))]
/// A constant buffer handle.
pub struct HConstantBuffer_t {
    pub m_Buffer: crate::graphics_engine::device::ID3D11Buffer,
}
fn _HConstantBuffer_t_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0x8], HConstantBuffer_t>([0u8; 0x8]);
    }
    unreachable!()
}
impl HConstantBuffer_t {}
impl std::convert::AsRef<HConstantBuffer_t> for HConstantBuffer_t {
    fn as_ref(&self) -> &HConstantBuffer_t {
        self
    }
}
impl std::convert::AsMut<HConstantBuffer_t> for HConstantBuffer_t {
    fn as_mut(&mut self) -> &mut HConstantBuffer_t {
        self
    }
}
#[repr(C, align(8))]
/// A GPU context handle: the engine's wrapper over the D3D11 immediate context, carrying the deferred,
/// dirty-tracked pipeline state that [`SetupRenderStates`](crate::graphics_engine::graphics_engine::SetupRenderStates) flushes to D3D before each draw. Partial:
/// only the depth-stencil state index and stencil ref are mapped.
pub struct HContext_t {
    _field_0: [u8; 33120],
    /// The fragment program [`SetFragmentProgram`](crate::graphics_engine::draw::SetFragmentProgram) last
    /// bound on this context, or null for none. The call compares the program it is given with this
    /// one and skips the bind when they are the same.
    pub m_FragmentProgram: *mut crate::graphics_engine::draw::HFragmentProgram_t,
    _field_8168: [u8; 2904],
    /// The packed depth-stencil state index staged by the granular stencil/depth setters and flushed by
    /// [`SetupRenderStates`](crate::graphics_engine::graphics_engine::SetupRenderStates) into a cached `ID3D11DepthStencilState`. Bit layout, low dword: bit0
    /// `DepthEnable`, bit1 `DepthWriteMask`, bits2-5 `DepthFunc`, bit6 `StencilEnable`, bits7-10
    /// `StencilFunc`, bits11-18 `StencilReadMask`, bits19-26 `StencilWriteMask`, bits27-30
    /// `StencilFailOp`; high dword bits0-3 `StencilDepthFailOp`, bits4-7 `StencilPassOp`. The D3D enum
    /// values are stored verbatim (`D3D11_COMPARISON_*`, `D3D11_STENCIL_OP_*`).
    pub m_DepthStencilStateIndex: u64,
    _field_8cc8: [u8; 4],
    /// The stencil reference value bound alongside the depth-stencil state.
    pub m_StencilRef: u32,
}
fn _HContext_t_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0x8CD0], HContext_t>([0u8; 0x8CD0]);
    }
    unreachable!()
}
impl HContext_t {}
impl std::convert::AsRef<HContext_t> for HContext_t {
    fn as_ref(&self) -> &HContext_t {
        self
    }
}
impl std::convert::AsMut<HContext_t> for HContext_t {
    fn as_mut(&mut self) -> &mut HContext_t {
        self
    }
}
#[repr(C, align(8))]
/// A GPU device handle.
pub struct HDevice_t {}
impl HDevice_t {}
impl std::convert::AsRef<HDevice_t> for HDevice_t {
    fn as_ref(&self) -> &HDevice_t {
        self
    }
}
impl std::convert::AsMut<HDevice_t> for HDevice_t {
    fn as_mut(&mut self) -> &mut HDevice_t {
        self
    }
}
pub use windows::Win32::UI::WindowsAndMessaging::HICON as HICON;
#[repr(C, align(8))]
/// A render-target configuration a pass draws into: the output views bound via `OMSetRenderTargets`,
/// and optionally a fixed viewport. Applied by [`SetRenderSetup`](crate::graphics_engine::graphics_engine::SetRenderSetup). Partial: the unordered-access
/// outputs between the colour targets and their count are not mapped, and the type extends past the
/// viewport (`min_size` is the 8-aligned bound just past the last field).
pub struct HRenderSetup_t {
    /// The depth-stencil target, whose [`m_DSV`](crate::graphics_engine::texture::Texture::m_DSV) [`SetRenderSetup`](crate::graphics_engine::graphics_engine::SetRenderSetup) binds; null for a
    /// setup without depth.
    pub m_DepthTexture: *mut crate::graphics_engine::texture::Texture,
    /// The colour targets, whose [`m_RTV`](crate::graphics_engine::texture::Texture::m_RTV)s [`SetRenderSetup`](crate::graphics_engine::graphics_engine::SetRenderSetup) binds in order; the
    /// first [`m_ColorTextureCount`](crate::graphics_engine::graphics_engine::HRenderSetup_t::m_ColorTextureCount) entries are live. The first colour
    /// target sizes the synthesized viewport, and the depth target does when there is none.
    pub m_ColorTextures: [*mut crate::graphics_engine::texture::Texture; 8],
    _field_48: [u8; 128],
    /// How many entries of [`m_ColorTextures`](crate::graphics_engine::graphics_engine::HRenderSetup_t::m_ColorTextures) the setup binds.
    pub m_ColorTextureCount: u32,
    _field_cc: [u8; 12],
    /// When set, [`SetRenderSetup`](crate::graphics_engine::graphics_engine::SetRenderSetup) applies [`m_Viewport`](crate::graphics_engine::graphics_engine::HRenderSetup_t::m_Viewport) as the
    /// rasterizer viewport; when clear, it synthesizes a viewport covering the full render target.
    pub m_HasCustomViewport: bool,
    _field_d9: [u8; 3],
    /// The fixed rasterizer viewport applied when
    /// [`m_HasCustomViewport`](crate::graphics_engine::graphics_engine::HRenderSetup_t::m_HasCustomViewport) is set.
    pub m_Viewport: crate::graphics_engine::graphics_engine::D3D11Viewport,
    _field_f4: [u8; 4],
}
fn _HRenderSetup_t_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0xF8], HRenderSetup_t>([0u8; 0xF8]);
    }
    unreachable!()
}
impl HRenderSetup_t {}
impl std::convert::AsRef<HRenderSetup_t> for HRenderSetup_t {
    fn as_ref(&self) -> &HRenderSetup_t {
        self
    }
}
impl std::convert::AsMut<HRenderSetup_t> for HRenderSetup_t {
    fn as_mut(&mut self) -> &mut HRenderSetup_t {
        self
    }
}
#[repr(C, align(8))]
/// A handle of a buffer that shaders read as a texture.
pub struct HTextureBuffer_t {
    pub m_Buffer: crate::graphics_engine::device::ID3D11Buffer,
}
fn _HTextureBuffer_t_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0x8], HTextureBuffer_t>([0u8; 0x8]);
    }
    unreachable!()
}
impl HTextureBuffer_t {}
impl std::convert::AsRef<HTextureBuffer_t> for HTextureBuffer_t {
    fn as_ref(&self) -> &HTextureBuffer_t {
        self
    }
}
impl std::convert::AsMut<HTextureBuffer_t> for HTextureBuffer_t {
    fn as_mut(&mut self) -> &mut HTextureBuffer_t {
        self
    }
}
#[repr(C, align(8))]
/// A GPU texture handle.
pub struct HTexture_t {}
impl HTexture_t {}
impl std::convert::AsRef<HTexture_t> for HTexture_t {
    fn as_ref(&self) -> &HTexture_t {
        self
    }
}
impl std::convert::AsMut<HTexture_t> for HTexture_t {
    fn as_mut(&mut self) -> &mut HTexture_t {
        self
    }
}
#[repr(C, align(8))]
/// A GPU timestamp-disjoint query handle (an `ID3D11Query` of `D3D11_QUERY_TIMESTAMP_DISJOINT`):
/// brackets an interval and yields the GPU tick frequency plus whether the interval's timestamps
/// are reliable.
pub struct HTimeStampDisjointQuery_t {}
impl HTimeStampDisjointQuery_t {}
impl std::convert::AsRef<HTimeStampDisjointQuery_t> for HTimeStampDisjointQuery_t {
    fn as_ref(&self) -> &HTimeStampDisjointQuery_t {
        self
    }
}
impl std::convert::AsMut<HTimeStampDisjointQuery_t> for HTimeStampDisjointQuery_t {
    fn as_mut(&mut self) -> &mut HTimeStampDisjointQuery_t {
        self
    }
}
#[repr(C, align(8))]
/// A GPU timestamp query handle (an `ID3D11Query` of `D3D11_QUERY_TIMESTAMP`).
pub struct HTimeStampQuery_t {}
impl HTimeStampQuery_t {}
impl std::convert::AsRef<HTimeStampQuery_t> for HTimeStampQuery_t {
    fn as_ref(&self) -> &HTimeStampQuery_t {
        self
    }
}
impl std::convert::AsMut<HTimeStampQuery_t> for HTimeStampQuery_t {
    fn as_mut(&mut self) -> &mut HTimeStampQuery_t {
        self
    }
}
#[repr(C, align(8))]
/// A vertex-declaration handle: the input layout a render block binds before its draws, passed to the
/// render block types' `Setup` and on to `Graphics::SetVertexDeclaration`.
///
/// [`CreateVertexDeclarationInstanced`](crate::graphics_engine::graphics_engine::CreateVertexDeclarationInstanced) and its non-instanced sibling build it from an element array
/// that the creating code assembles on its stack (each render block type's `Create` does so once,
/// at registration). The handle keeps only the D3D layout and each stream's byte size, and D3D11 offers
/// no way to read a layout's elements back.
pub struct HVertexDeclaration_t {
    /// The D3D input layout `Graphics::SetVertexDeclaration` binds.
    pub m_Layout: crate::graphics_engine::device::ID3D11InputLayout,
    /// Each vertex stream's byte size: the sum of the sizes of the elements the declaration placed on
    /// that stream, in declaration order, which is also how each element's byte offset was assigned.
    pub m_element_bytesize: [u32; 4],
}
fn _HVertexDeclaration_t_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0x18], HVertexDeclaration_t>([0u8; 0x18]);
    }
    unreachable!()
}
impl HVertexDeclaration_t {}
impl std::convert::AsRef<HVertexDeclaration_t> for HVertexDeclaration_t {
    fn as_ref(&self) -> &HVertexDeclaration_t {
        self
    }
}
impl std::convert::AsMut<HVertexDeclaration_t> for HVertexDeclaration_t {
    fn as_mut(&mut self) -> &mut HVertexDeclaration_t {
        self
    }
}
#[repr(C, align(8))]
/// A vertex program handle: the D3D vertex shader and the bytecode it was created from, which an
/// input layout is validated against at creation.
pub struct HVertexProgram_t {
    _field_0: [u8; 8],
    pub m_Code: *const u8,
    pub m_CodeSize: u64,
}
fn _HVertexProgram_t_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0x18], HVertexProgram_t>([0u8; 0x18]);
    }
    unreachable!()
}
impl HVertexProgram_t {}
impl std::convert::AsRef<HVertexProgram_t> for HVertexProgram_t {
    fn as_ref(&self) -> &HVertexProgram_t {
        self
    }
}
impl std::convert::AsMut<HVertexProgram_t> for HVertexProgram_t {
    fn as_mut(&mut self) -> &mut HVertexProgram_t {
        self
    }
}
pub use windows::Win32::Foundation::HWND as HWND;
#[repr(C, align(1))]
/// The scene occluder / beam-frustum-based-culling manager. Its cull frustum is built (and cached
/// per camera and time) from a camera's `m_View` and `m_ProjectionF`, and every scene-geometry,
/// terrain, streaming, and occlusion consumer reads it through
/// [`GetBFBCFrustumParamsForCameraAndTime`](crate::graphics_engine::graphics_engine::OccluderCollectionManager::GetBFBCFrustumParamsForCameraAndTime).
///
/// The main cull camera is the manager's own copy of the active centre camera, embedded at
/// [`CULLING_CAMERA_OFFSET`](crate::graphics_engine::graphics_engine::OccluderCollectionManager::CULLING_CAMERA_OFFSET) (the consumer identity every main-view BFBC
/// consumer passes; shadow and reflection culls use separate functions). The layout around it is not
/// yet mapped, so the offset is carried as a named constant rather than a field.
pub struct OccluderCollectionManager {
    _field_0: [u8; 8],
}
fn _OccluderCollectionManager_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0x8], OccluderCollectionManager>([0u8; 0x8]);
    }
    unreachable!()
}
impl OccluderCollectionManager {
    pub const GetBFBCFrustumParamsForCameraAndTime_ADDRESS: usize = 0x1400D68B0;
    /// Build or fetch the cached BFBC cull-frustum parameters for `camera` at `time`. The frustum is
    /// derived from `camera.m_View` combined with `camera.m_ProjectionF`.
    /// `out_params` and `out_state` receive pointers into the manager's per-camera cache slot;
    /// `*out_params` is the [`BFBCFrustumCullParameters`](crate::graphics_engine::bfbc::BFBCFrustumCullParameters).
    pub unsafe fn GetBFBCFrustumParamsForCameraAndTime(
        &mut self,
        camera: *const crate::camera::camera::Camera,
        time: i32,
        out_params: *mut *mut crate::graphics_engine::bfbc::BFBCFrustumCullParameters,
        out_state: *mut *mut crate::graphics_engine::bfbc::BFBCProcessState,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *mut Self,
                camera: *const crate::camera::camera::Camera,
                time: i32,
                out_params: *mut *mut crate::graphics_engine::bfbc::BFBCFrustumCullParameters,
                out_state: *mut *mut crate::graphics_engine::bfbc::BFBCProcessState,
            ) = ::std::mem::transmute(
                Self::GetBFBCFrustumParamsForCameraAndTime_ADDRESS,
            );
            f(self as *mut Self as _, camera, time, out_params, out_state)
        }
    }
}
impl OccluderCollectionManager {
    /// The main cull camera the manager embeds at [`CULLING_CAMERA_OFFSET`](crate::graphics_engine::graphics_engine::OccluderCollectionManager::CULLING_CAMERA_OFFSET):
    /// a verbatim copy of the active centre camera, used as the identity every main-view BFBC consumer
    /// (terrain, dynamic/static models, streaming, AO volumes) passes to
    /// [`GetBFBCFrustumParamsForCameraAndTime`](crate::graphics_engine::graphics_engine::OccluderCollectionManager::GetBFBCFrustumParamsForCameraAndTime).
    pub const CULLING_CAMERA_OFFSET: u64 = 8;
}
impl std::convert::AsRef<OccluderCollectionManager> for OccluderCollectionManager {
    fn as_ref(&self) -> &OccluderCollectionManager {
        self
    }
}
impl std::convert::AsMut<OccluderCollectionManager> for OccluderCollectionManager {
    fn as_mut(&mut self) -> &mut OccluderCollectionManager {
        self
    }
}
#[repr(C, align(8))]
/// The per-view render context the render passes read: the camera matrices (view, projection, the
/// translation-free offset view-projection, and the separate camera world position), shadow data, and
/// per-frame flags. Filled each dispatch by [`RenderPass::SetRenderContextCamera`](crate::graphics_engine::render_pass::RenderPass::SetRenderContextCamera).
pub struct RenderContext {
    _field_0: [u8; 24],
    /// The world→view matrix for this dispatch, copied from [`Camera::m_View`](crate::camera::camera::Camera::m_View) by
    /// [`SetRenderContextCamera`](crate::graphics_engine::render_pass::RenderPass::SetRenderContextCamera). Row 3 carries the camera
    /// translation; [`CalculateOffsetViewProjectionMatrix`](crate::graphics_engine::render_pass::CalculateOffsetViewProjectionMatrix) zeroes it before
    /// multiplying by [`m_ProjectionF`](crate::graphics_engine::graphics_engine::RenderContext::m_ProjectionF) to produce
    /// [`m_OffsetViewProjection`](crate::graphics_engine::graphics_engine::RenderContext::m_OffsetViewProjection). The clustered deferred-lighting
    /// pass uploads rows 0..2 with a `(0, 0, 0, 1)` fourth row as the light-assignment vertex
    /// shader's `ViewMatrix`, which transforms light proxy vertices the CPU has already made
    /// relative to [`m_RenderCameraPosition`](crate::graphics_engine::graphics_engine::RenderContext::m_RenderCameraPosition) into view space.
    pub m_View: crate::types::math::Matrix4,
    /// The projection matrix for this dispatch, copied from [`Camera::m_ProjectionF`](crate::camera::camera::Camera::m_ProjectionF) by
    /// [`SetRenderContextCamera`](crate::graphics_engine::render_pass::RenderPass::SetRenderContextCamera). The deferred-lighting
    /// clustered pass reads it to build the geometry proxy transform (cb0) and the froxel tile
    /// bounds (cb1).
    pub m_ProjectionF: crate::types::math::Matrix4,
    /// The world→clip view-projection for this dispatch, copied verbatim from
    /// [`Camera::m_ViewProjectionF`](crate::camera::camera::Camera::m_ViewProjectionF) by
    /// [`SetRenderContextCamera`](crate::graphics_engine::render_pass::RenderPass::SetRenderContextCamera) — the reverse-Z projection
    /// applied to the translation-bearing view, so it maps absolute world positions to clip space.
    /// Distinct from [`m_OffsetViewProjection`](crate::graphics_engine::graphics_engine::RenderContext::m_OffsetViewProjection), which drops the camera
    /// translation and is what the camera-relative geometry paths bake. The water block types build
    /// their screen-space reflection/refraction lookup from it.
    pub m_ViewProjectionF: crate::types::math::Matrix4,
    /// The translation-free view-projection for this dispatch (the rotation and projection without the
    /// camera world translation). The tessellation constant buffers bake it directly (e.g.
    /// [`RenderBlockTypeTerrain::SetupConstantBuffers`](crate::graphics_engine::render_block::RenderBlockTypeTerrain)),
    /// so it carries the per-view projection.
    pub m_OffsetViewProjection: crate::types::math::Matrix4,
    _field_118: [u8; 256],
    /// The camera world position for this dispatch, copied from the camera's transform translation
    /// by [`SetRenderContextCamera`](crate::graphics_engine::render_pass::RenderPass::SetRenderContextCamera). Camera-relative geometry
    /// subtracts it per object, and [`RenderPass::DoDraw`](crate::graphics_engine::render_pass::RenderPass::DoDraw) hands it to
    /// [`SortList`](crate::graphics_engine::render_pass::RenderPass::SortList) as the sort camera position.
    pub m_CameraPosition: crate::types::math::Vector3,
    _field_224: [u8; 12],
    /// The world transform of the camera this dispatch draws with, copied from the camera's
    /// `m_TransformF` by [`SetRenderContextCamera`](crate::graphics_engine::render_pass::RenderPass::SetRenderContextCamera). Its
    /// translation row is the same world position as
    /// [`m_CameraPosition`](crate::graphics_engine::graphics_engine::RenderContext::m_CameraPosition);
    /// [`SetGlobalShaderProgramCameraConstants`](crate::graphics_engine::render_engine::RenderEngine::SetGlobalShaderProgramCameraConstants)
    /// uploads that row and the forward row to the vertex GlobalConstants.
    pub m_CameraTransform: crate::types::math::Matrix4,
    _field_270: [u8; 24],
    /// The world position of the camera manager's render camera — the translation row of
    /// `CCameraManager::GetRenderCamera()`'s `m_TransformF` — written each pass by
    /// `CRenderPass::SetupRenderContext`. Distinct from
    /// [`m_CameraPosition`](crate::graphics_engine::graphics_engine::RenderContext::m_CameraPosition), which follows whichever camera the pass draws
    /// with (a light camera during the shadow passes); this always holds the main scene camera's
    /// position. `CLightManager::SetupLightingData` and the clustered deferred-lighting pass
    /// subtract it from each light's world position to build the camera-relative light proxies.
    /// `CRenderEngine::SetFog` reads its `y` (height) component.
    pub m_RenderCameraPosition: crate::types::math::Vector3,
    /// The six world-space frustum planes of the camera this dispatch draws with, copied from the
    /// camera by [`SetRenderContextCamera`](crate::graphics_engine::render_pass::RenderPass::SetRenderContextCamera).
    /// [`SetGlobalShaderProgramCameraConstants`](crate::graphics_engine::render_engine::RenderEngine::SetGlobalShaderProgramCameraConstants)
    /// uploads them as vertex GlobalConstants rows 38..43.
    pub m_FrustumPlanes: [crate::types::math::Vector4; 6],
    _field_2f4: [u8; 8],
    /// The vertical field of view in radians, copied from [`Camera::m_FOV`](crate::camera::camera::Camera::m_FOV) by
    /// [`SetRenderContextCamera`](crate::graphics_engine::render_pass::RenderPass::SetRenderContextCamera).
    pub CameraFOV: f32,
    _field_300: [u8; 4],
    /// The near clip plane distance, copied from [`Camera::m_Near`](crate::camera::camera::Camera::m_Near) by
    /// [`SetRenderContextCamera`](crate::graphics_engine::render_pass::RenderPass::SetRenderContextCamera).
    pub CameraNear: f32,
    /// The far clip plane distance, copied from [`Camera::m_Far`](crate::camera::camera::Camera::m_Far) by
    /// [`SetRenderContextCamera`](crate::graphics_engine::render_pass::RenderPass::SetRenderContextCamera).
    pub CameraFar: f32,
    /// The display width in pixels. The clustered deferred-lighting pass derives the froxel tile
    /// count from this (width / 64).
    pub m_DisplayWidth: i32,
    /// The display height in pixels. The clustered deferred-lighting pass derives the froxel tile
    /// count from this (height / 64).
    pub m_DisplayHeight: i32,
    /// The display aspect ratio (`m_DisplayWidth / m_DisplayHeight`).
    pub m_DisplayRatio: f32,
    /// The graphics context this dispatch draws through. The render blocks' draw paths and the
    /// scope markers ([`BeginScopeMarker`](crate::graphics_engine::graphics_engine::BeginScopeMarker) / [`EndScopeMarker`](crate::graphics_engine::graphics_engine::EndScopeMarker)) read it off the render context.
    pub m_Context: *mut crate::graphics_engine::graphics_engine::HContext_t,
    /// The vertex GlobalConstants constant buffer, copied per pass from the render engine by
    /// `CRenderEngine::UpdateRenderContextGlobals`. Render blocks and full-screen passes bind it as
    /// vertex constant buffer 0.
    pub m_VPGlobals: *mut ::std::ffi::c_void,
    /// The fragment GlobalConstants constant buffer, copied per pass from the render engine by
    /// `CRenderEngine::UpdateRenderContextGlobals`. Render blocks and full-screen passes bind it as
    /// fragment constant buffer 0.
    pub m_FPGlobals: *mut ::std::ffi::c_void,
    /// The composite environment cube map (static env blended with the dynamic sky cube), the
    /// ambient specular source the material shaders sample. Written per frame from the render
    /// engine's composite cube. [`SetupLightingTextures`](crate::graphics_engine::render_engine::RenderBlockTypeBase::SetupLightingTextures)
    /// binds it on fragment texture slot 11.
    pub m_EnvCubeTexture: *mut ::std::ffi::c_void,
    /// The dynamic (planar) reflection colour texture. `CNvWaterHighEndRenderBlock::Setup` binds it
    /// on fragment slot 1 (clearing the slot when the pointer is null).
    pub m_DynamicReflectionColorTexture: *mut crate::graphics_engine::texture::Texture,
    /// The dynamic (planar) reflection alpha texture, paired with
    /// [`m_DynamicReflectionColorTexture`](crate::graphics_engine::graphics_engine::RenderContext::m_DynamicReflectionColorTexture).
    /// `CNvWaterHighEndRenderBlock::Setup` binds it on fragment slot 12 (clearing the slot when the
    /// pointer is null).
    pub m_DynamicReflectionAlphaTexture: *mut crate::graphics_engine::texture::Texture,
    /// The scene colour texture as of this pass, the screen-space refraction source.
    /// `CNvWaterHighEndRenderBlock::Setup` binds it on fragment slot 3.
    /// The light falloff texture, copied per frame from the light manager.
    /// [`SetupLightingTextures`](crate::graphics_engine::render_engine::RenderBlockTypeBase::SetupLightingTextures)
    /// binds it on fragment texture slot 12.
    pub m_LightFalloffTexture: *mut crate::graphics_engine::texture::Texture,
    pub m_BackBufferTexture: *mut crate::graphics_engine::texture::Texture,
    /// The scene depth texture. `CNvWaterHighEndRenderBlock::Setup` binds it on fragment slot 0.
    pub m_DepthBufferTexture: *mut crate::graphics_engine::texture::Texture,
    /// The half-resolution depth texture, copied per pass from
    /// [`GraphicsEngine::m_DownSampledDepthTexture`](crate::graphics_engine::graphics_engine::GraphicsEngine::m_DownSampledDepthTexture).
    pub m_DownsampledDepthBufferTexture: *mut crate::graphics_engine::texture::Texture,
    _field_368: [u8; 8],
    /// The linear-filtered lighting sampler, copied per frame from the light manager.
    /// [`SetupLightingTextures`](crate::graphics_engine::render_engine::RenderBlockTypeBase::SetupLightingTextures)
    /// binds it on fragment sampler slot 10.
    pub m_SamplerStateLightingLinear: *mut ::std::ffi::c_void,
    /// The cube-map lighting sampler, bound on fragment sampler slot 11.
    pub m_SamplerStateLightingCube: *mut ::std::ffi::c_void,
    _field_380: [u8; 4],
    pub m_Flags: crate::graphics_engine::graphics_engine::RenderContextFlags,
    _field_385: [u8; 3],
    /// The night-light reference level for the current time of day, interpolated from the
    /// atmosphere's 24-entry per-hour table and copied in per frame from the light manager's
    /// frame-info ring.
    pub m_CurrentNightLightReference: f32,
    _field_38c: [u8; 4],
    /// The frame delta time in seconds.
    pub m_Dt: f32,
    /// The time of day in hours (0-24), copied per frame from the world time.
    pub m_TimeOfDay: f32,
    /// The emissive intensity scale for the current time of day, set each pass by
    /// `CRenderPass::SetupRenderContext` from
    /// [`LightManager::m_TimeOfDayLightModulator`](crate::graphics_engine::light_manager::LightManager::m_TimeOfDayLightModulator)
    /// (through `CLightManager::GetTimeOfDayLightModulator`).
    pub m_TimeOfDayEmissiveScale: f32,
    /// The G-buffer UV scale (`UVScale`), copied each pass by `CRenderPass::SetupRenderContext` from
    /// [`GraphicsEngine::m_UVScale`](crate::graphics_engine::graphics_engine::GraphicsEngine::m_UVScale). The clustered deferred-lighting
    /// resolve uploads the register starting here as its vertex `cb1[5]`, which the fullscreen
    /// reconstruction vertex shaders multiply into their G-buffer UV, and
    /// [`RenderPass::PreDraw`](crate::graphics_engine::render_pass::RenderPass::PreDraw) scales the
    /// depth-resolve rectangle (the display size) by it.
    pub m_UVScale: [f32; 2],
    _field_3a4: [u8; 4],
    /// The clustered-lighting frame constant buffer (`LightingFrameConsts`: the packed point, spot,
    /// and projection light arrays), copied per frame by `CLightManager::UpdateRenderContext`.
    /// [`SetupForwardLightingResources`](crate::graphics_engine::render_engine::RenderBlockTypeBase::SetupForwardLightingResources)
    /// and the clustered resolve bind it as fragment constant buffer 3.
    pub m_LightBuffer: *mut ::std::ffi::c_void,
    /// The clustered light-grid lookup texture for this frame. `CLightManager::UpdateRenderContext`
    /// copies it from the light manager's per-frame ring (indexed by the render context frame
    /// counter modulo [`RING_SIZE`](crate::graphics_engine::graphics_engine::RenderFrameCounters::RING_SIZE)), or from a single light-assignment output texture when the
    /// clustered light-assignment path is active
    /// ([`m_UseClusteredLightAssignment`](crate::graphics_engine::graphics_engine::RenderContextFlags::m_UseClusteredLightAssignment)).
    /// [`SetupLightingTextures`](crate::graphics_engine::render_engine::RenderBlockTypeBase::SetupLightingTextures)
    /// binds it on fragment texture slot 31.
    pub m_LightLookup: *mut ::std::ffi::c_void,
    /// The render setup the second (fill) phase of the clustered light assignment draws into.
    /// `CRenderBlockDeferredLighting::DrawClustered` binds it, samples
    /// [`m_LightAssignmentTexture`](crate::graphics_engine::graphics_engine::RenderContext::m_LightAssignmentTexture) on fragment slot 0, and draws a
    /// fullscreen triangle per depth slice. Copied per frame by `CLightManager::UpdateRenderContext`.
    pub m_LightAssignmentFillRenderSetup: *mut crate::graphics_engine::graphics_engine::HRenderSetup_t,
    /// The first light-assignment phase's output texture (one texel per 64-pixel tile, arrayed over
    /// light chunks), read by the fill phase. Copied per frame by
    /// `CLightManager::UpdateRenderContext`.
    pub m_LightAssignmentTexture: *mut crate::graphics_engine::texture::Texture,
    /// The render setup the first clustered light-assignment phase draws into (the light proxy
    /// spheres and cones rasterized against the tile grid). `CRenderBlockDeferredLighting::DrawClustered`
    /// binds it and clears every colour target to one before drawing. Copied per frame by
    /// `CLightManager::UpdateRenderContext`.
    pub m_LightAssignmentRenderSetup: *mut crate::graphics_engine::graphics_engine::HRenderSetup_t,
    /// The first of the paired terrain horizon maps (large-scale sky-visibility occlusion), copied by
    /// [`SetRenderContextCamera`](crate::graphics_engine::render_pass::RenderPass::SetRenderContextCamera) from the shadow manager's
    /// parity-indexed pair
    /// ([`ShadowManager::m_HorizonMaps`](crate::graphics_engine::shadow_manager::ShadowManager::m_HorizonMaps)).
    /// [`SetupLightingTextures`](crate::graphics_engine::render_engine::RenderBlockTypeBase::SetupLightingTextures)
    /// binds it on fragment texture slot 44, substituting
    /// [`ShadowManager::m_HorizonMapFallback`](crate::graphics_engine::shadow_manager::ShadowManager::m_HorizonMapFallback)
    /// when it is null.
    pub m_HorizonMap0: *mut crate::graphics_engine::texture::Texture,
    /// The second of the paired terrain horizon maps, copied like
    /// [`m_HorizonMap0`](crate::graphics_engine::graphics_engine::RenderContext::m_HorizonMap0) and bound on fragment texture slot 45.
    pub m_HorizonMap1: *mut crate::graphics_engine::texture::Texture,
    /// The frame's packed point-light records (72 bytes each), from the light manager's per-frame
    /// ring slot. The clustered light assignment reads each light's position from them.
    pub m_PointLightInfo: *mut ::std::ffi::c_void,
    /// The number of point lights active for this render frame, copied by
    /// `CRenderPass::SetupRenderContext` from
    /// `CLightManager::GetActiveRenderPointLightCount`. The clustered deferred-lighting pass uses it
    /// as the instance count of its sphere-proxy draw, and skips the whole light-assignment phase
    /// (including its render-target clear) when it and
    /// [`m_ActiveSpotLightCount`](crate::graphics_engine::graphics_engine::RenderContext::m_ActiveSpotLightCount) are both zero.
    pub m_ActivePointLightCount: i32,
    _field_3ec: [u8; 4],
    /// The frame's packed spot-light records (96 bytes each), from the light manager's per-frame
    /// ring slot. The clustered light assignment reads each light's position and cone from them.
    pub m_SpotLightInfo: *mut ::std::ffi::c_void,
    /// The number of spot lights active for this render frame, copied by
    /// `CRenderPass::SetupRenderContext` from
    /// `CLightManager::GetActiveRenderSpotLightCount`. The clustered deferred-lighting pass uses it
    /// as the instance count of its cone-proxy draw.
    pub m_ActiveSpotLightCount: i32,
    /// The direction toward the global light (the sun, or the moon at night) for this dispatch.
    /// The atmospheric-scattering scene composite uploads it directly and derives its sky and fog
    /// brightness factors from the elevation (`y`) component.
    pub m_GlobalLightVector: crate::types::math::Vector3,
    /// The sun direction for this dispatch, copied by `CRenderPass::SetupRenderContext` from the
    /// render engine's sun vector.
    pub m_SunVector: crate::types::math::Vector3,
    /// The global light's diffuse colour, copied by `CRenderPass::SetupRenderContext` from
    /// [`LightManager::m_GlobalLightDiffuse`](crate::graphics_engine::light_manager::LightManager::m_GlobalLightDiffuse).
    pub m_GlobalLightDiffuse: crate::types::math::Vector3,
    /// The up vector of the shadow-casting light camera, written by
    /// [`SetRenderContextCamera`](crate::graphics_engine::render_pass::RenderPass::SetRenderContextCamera) (`(0, 0, 1)` outside the shadow
    /// passes).
    pub m_UniformShadowUpVector: crate::types::math::Vector3,
    /// The precipitation density, copied per pass from the render engine.
    pub m_PrecipitationDensity: f32,
    /// The wind strength, copied per pass from the render engine.
    pub m_WindStrength: f32,
    /// The wind animation phase, copied per pass from the render engine.
    pub m_WindAnimation: f32,
    /// The id (`ERenderPass`, see
    /// [`RenderPassId`](crate::graphics_engine::render_engine::RenderPassId)) of the pass currently
    /// drawing through this context, written by `SetupRenderContext` from the pass's index.
    /// [`RP_NONE`](crate::graphics_engine::render_engine::RenderPassId::RP_NONE) outside a pass body.
    pub m_ActiveRenderPass: i32,
    _field_43c: [u8; 12],
    /// The per-real-frame stamp for this dispatch, set from [`render_frame_counters`](get_render_frame_counters)'s `m_FrameIndex`
    /// during render-context setup. Passes that cache per-frame state key on it — the terrain
    /// tessellation blocks compare it against their per-slot
    /// [`m_WasCBApplied`](crate::graphics_engine::render_block::RenderBlockTypeTerrain::m_WasCBApplied) stamp
    /// to decide whether to re-upload the constant buffer.
    pub m_RenderFrameNo: u32,
    /// The render-frame ring slot for this dispatch, `m_RenderFrameNo %`
    /// [`RING_SIZE`](crate::graphics_engine::graphics_engine::RenderFrameCounters::RING_SIZE), written by
    /// `CRenderPass::SetupRenderContext`. It selects the current slot of every per-frame ring the
    /// draw side reads, including the instance-transform slot the render blocks pass to
    /// [`RBIInfo::GetMatrix`](crate::graphics_engine::render_block::RBIInfo::GetMatrix).
    pub m_RenderFrameIndex: u32,
    /// The previous render frame's ring slot, `(m_RenderFrameNo + RING_SIZE - 1) %`
    /// [`RING_SIZE`](crate::graphics_engine::graphics_engine::RenderFrameCounters::RING_SIZE), written alongside
    /// [`m_RenderFrameIndex`](crate::graphics_engine::graphics_engine::RenderContext::m_RenderFrameIndex).
    pub m_PreviousRenderFrameIndex: u32,
    /// The per-atlas-slice projective shadow transforms, copied per dispatch from the shadow
    /// manager's parity storage. The deferred lighting shaders index them dynamically by a light's
    /// packed slice index (`cb0[63 + 4*slice .. 66 + 4*slice]` in the GlobalConstants) to project a
    /// light-relative position into its shadow-atlas slice; the sun resolve uses
    /// [`m_ShadowCascades`](crate::graphics_engine::graphics_engine::RenderContext::m_ShadowCascades) instead.
    pub m_ShadowMatrices: [crate::types::math::Matrix4; 8],
    /// The forward-material cascaded sun-shadow transform + cascade box-test parameters.
    pub m_ShadowCascades: crate::graphics_engine::graphics_engine::ShadowCascades,
    /// The number of active cascades this frame, copied per dispatch from the shadow manager's
    /// parity storage (a byte store in [`RenderPass::SetRenderContextCamera`](crate::graphics_engine::render_pass::RenderPass::SetRenderContextCamera)).
    pub m_ActiveCascadeCount: u8,
    _field_775: [u8; 3],
    /// The pass-family status bits for the current draw. Render blocks branch on the shadow-map
    /// bits ([`RENDERSTATUS_SHADOWMAP`](crate::graphics_engine::render_pass::RenderStatus::RENDERSTATUS_SHADOWMAP)) to select the
    /// shadow/depth-only path versus the full material path.
    pub m_RenderStatus: crate::graphics_engine::render_pass::RenderStatus,
    _field_77c: [u8; 4],
    /// The render setup this context draws into. On the graphics engine's own context this is the
    /// context's copy of [`GraphicsEngine::m_BackBufferRenderSetup`](crate::graphics_engine::graphics_engine::GraphicsEngine::m_BackBufferRenderSetup), written by
    /// [`CreateRenderSetups`](crate::graphics_engine::graphics_engine::GraphicsEngine::CreateRenderSetups) immediately after the engine
    /// field.
    pub m_RenderSetup: *mut crate::graphics_engine::graphics_engine::HRenderSetup_t,
    /// The render setup the translucent pass draws into.
    pub m_TranslucentRenderSetup: *mut crate::graphics_engine::graphics_engine::HRenderSetup_t,
}
fn _RenderContext_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0x790], RenderContext>([0u8; 0x790]);
    }
    unreachable!()
}
impl RenderContext {}
impl std::convert::AsRef<RenderContext> for RenderContext {
    fn as_ref(&self) -> &RenderContext {
        self
    }
}
impl std::convert::AsMut<RenderContext> for RenderContext {
    fn as_mut(&mut self) -> &mut RenderContext {
        self
    }
}
crate::__bitflags! {
    #[doc =
    " Per-frame packed state bits carried by a [`RenderContext`](crate::graphics_engine::graphics_engine::RenderContext) (the packed bools that follow the"]
    #[doc = " aniso field)."] pub struct RenderContextFlags : u8 { const
    m_CameraUnderwater = 1usize as _; const m_UseSoftParticles = 2usize as _; const
    m_UsePointLightSpecular = 4usize as _; const m_IsIndoor = 8usize as _; const
    m_Wireframe = 16usize as _; const m_UseSecondSun = 64usize as _; const
    m_UseClusteredLightAssignment = 128usize as _; }
}
fn _RenderContextFlags_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0x1], RenderContextFlags>([0u8; 0x1]);
    }
    unreachable!()
}
#[derive(Copy, Clone)]
#[repr(C, align(4))]
/// Per-real-frame counters, advanced once in the [`GraphicsEngine::Draw`](crate::graphics_engine::graphics_engine::GraphicsEngine::Draw) prologue. `m_FrameIndex`
/// (set from the post-incrementing `m_Counter`) drives the TAA jitter phase and shadow parity;
/// `m_RingIndex` is the slot of the constant-buffer ring, which has
/// [`RING_SIZE`](crate::graphics_engine::graphics_engine::RenderFrameCounters::RING_SIZE) slots.
pub struct RenderFrameCounters {
    pub m_Counter: u32,
    pub m_FrameIndex: u32,
    pub m_RingIndex: u32,
}
fn _RenderFrameCounters_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0xC], RenderFrameCounters>([0u8; 0xC]);
    }
    unreachable!()
}
impl RenderFrameCounters {}
impl RenderFrameCounters {
    /// The number of slots in the per-frame rings (`m_RingIndex = m_FrameIndex % RING_SIZE`), which
    /// also sizes the light manager's per-frame light lookups and the render-block transform slots.
    pub const RING_SIZE: u32 = 3;
}
impl std::convert::AsRef<RenderFrameCounters> for RenderFrameCounters {
    fn as_ref(&self) -> &RenderFrameCounters {
        self
    }
}
impl std::convert::AsMut<RenderFrameCounters> for RenderFrameCounters {
    fn as_mut(&mut self) -> &mut RenderFrameCounters {
        self
    }
}
#[derive(Copy, Clone)]
#[repr(C, align(4))]
/// One per-instance element of a vertex declaration: an [`SVertexElement`](crate::graphics_engine::graphics_engine::SVertexElement) whose semantic comes from
/// the instanced-semantic table (the `INST_`-prefixed names) and which advances once every
/// [`m_StepRate`](crate::graphics_engine::graphics_engine::SInstancedVertexElement::m_StepRate) instances.
pub struct SInstancedVertexElement {
    pub m_Stream: i32,
    pub m_Size: i32,
    pub m_Type: i32,
    pub m_Usage: i32,
    pub m_UsageIndex: i32,
    /// The D3D `InstanceDataStepRate` of the element.
    pub m_StepRate: i32,
}
fn _SInstancedVertexElement_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0x18], SInstancedVertexElement>([0u8; 0x18]);
    }
    unreachable!()
}
impl SInstancedVertexElement {}
impl std::convert::AsRef<SInstancedVertexElement> for SInstancedVertexElement {
    fn as_ref(&self) -> &SInstancedVertexElement {
        self
    }
}
impl std::convert::AsMut<SInstancedVertexElement> for SInstancedVertexElement {
    fn as_mut(&mut self) -> &mut SInstancedVertexElement {
        self
    }
}
#[derive(Copy, Clone)]
#[repr(C, align(4))]
/// One per-vertex element of a vertex declaration, as [`CreateVertexDeclarationInstanced`](crate::graphics_engine::graphics_engine::CreateVertexDeclarationInstanced) takes it.
/// The type and size select the element's DXGI format and byte size through the engine's format
/// tables; the usage selects its semantic name, and one usage value marks padding that occupies bytes
/// on its stream but emits no input element.
pub struct SVertexElement {
    /// The vertex stream (input slot), below four.
    pub m_Stream: i32,
    /// The component count.
    pub m_Size: i32,
    /// The component type (`Graphics::EType`).
    pub m_Type: i32,
    /// The semantic (`Graphics::EVertexDeclarationUsage`).
    pub m_Usage: i32,
    /// The semantic index.
    pub m_UsageIndex: i32,
}
fn _SVertexElement_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0x14], SVertexElement>([0u8; 0x14]);
    }
    unreachable!()
}
impl SVertexElement {}
impl std::convert::AsRef<SVertexElement> for SVertexElement {
    fn as_ref(&self) -> &SVertexElement {
        self
    }
}
impl std::convert::AsMut<SVertexElement> for SVertexElement {
    fn as_mut(&mut self) -> &mut SVertexElement {
        self
    }
}
#[repr(i32)]
#[derive(PartialEq, Eq, PartialOrd, Ord, Debug, Copy, Clone)]
/// When a pending screenshot is taken relative to the UI draw
/// (`CGraphicsEngine::EScreenshotMode`).
pub enum ScreenshotMode {
    ScreenshotWithUI = 0isize as _,
    ScreenshotWithoutUI = 1isize as _,
}
fn _ScreenshotMode_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0x4], ScreenshotMode>([0u8; 0x4]);
    }
    unreachable!()
}
#[repr(C, align(4))]
/// The cascaded sun-shadow constants for the forward-material resolve: the cascade transform plus the
/// per-cascade box-test parameters, staged into cb0 by [`SetGlobalShaderConstants`](crate::graphics_engine::render_engine::RenderEngine::SetGlobalShaderConstants).
pub struct ShadowCascades {
    /// Maps a camera-relative world position into cascade/texture space (row-major, row-vector; its
    /// columns are `cb0[45..47]` in the GlobalConstants, the translation `cb0[48]`). The
    /// forward-material shadow resolve evaluates `(worldPos - cameraPos) * M + translation`, with the
    /// camera position from `cb0[4]`; `CShadowManager::UpdateCascade` bakes the transform relative to
    /// the active camera's position.
    pub m_Transform: crate::types::math::Matrix4,
    pub m_TextureSize: crate::types::math::Vector4,
    pub m_Params: crate::types::math::Vector4,
    /// Per-cascade scale + blend-band (`.w`), one per cascade.
    pub m_ScaleBlend: [crate::types::math::Vector4; 6],
    /// Per-cascade offset + texture-array slice (`.w`), one per cascade.
    pub m_OffsetRadius: [crate::types::math::Vector4; 6],
}
fn _ShadowCascades_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0x120], ShadowCascades>([0u8; 0x120]);
    }
    unreachable!()
}
impl ShadowCascades {}
impl std::convert::AsRef<ShadowCascades> for ShadowCascades {
    fn as_ref(&self) -> &ShadowCascades {
        self
    }
}
impl std::convert::AsMut<ShadowCascades> for ShadowCascades {
    fn as_mut(&mut self) -> &mut ShadowCascades {
        self
    }
}
/// The QPC timestamp [`GraphicsEngine::HandleDrawThreadTask`](crate::graphics_engine::graphics_engine::GraphicsEngine::HandleDrawThreadTask) records on entry; its tail measures
/// [`GraphicsEngine::m_DrawTime`](crate::graphics_engine::graphics_engine::GraphicsEngine::m_DrawTime) from it.
pub unsafe fn get_draw_start_time() -> &'static mut i64 {
    unsafe { &mut *(0x142ED0F58 as *mut i64) }
}
pub unsafe fn get_graphics_params() -> &'static mut crate::graphics_engine::graphics_engine::GraphicsParams {
    unsafe {
        &mut *(0x142D3A850
            as *mut crate::graphics_engine::graphics_engine::GraphicsParams)
    }
}
/// The previous frame's [`RenderFrameCounters::m_RingIndex`](crate::graphics_engine::graphics_engine::RenderFrameCounters::m_RingIndex), saved by the [`GraphicsEngine::Draw`](crate::graphics_engine::graphics_engine::GraphicsEngine::Draw)
/// prologue before it recomputes the ring index (`CGraphicsEngine::PrevRenderContextFrameIndex`).
pub unsafe fn get_previous_render_context_frame_index() -> &'static mut u32 {
    unsafe { &mut *(0x142E5B670 as *mut u32) }
}
pub unsafe fn get_render_frame_counters() -> &'static mut crate::graphics_engine::graphics_engine::RenderFrameCounters {
    unsafe {
        &mut *(0x142D3A6AC
            as *mut crate::graphics_engine::graphics_engine::RenderFrameCounters)
    }
}
/// `m_Counter %` [`RING_SIZE`](crate::graphics_engine::graphics_engine::RenderFrameCounters::RING_SIZE) after the [`GraphicsEngine::Draw`](crate::graphics_engine::graphics_engine::GraphicsEngine::Draw)
/// prologue increments the counter
/// (`CGraphicsEngine::RenderFrameIndex`).
pub unsafe fn get_render_frame_index() -> &'static mut u32 {
    unsafe { &mut *(0x142E5B664 as *mut u32) }
}
pub const CreateVertexDeclarationInstanced_ADDRESS: usize = 0x1419530A0;
/// Creates a vertex declaration with per-instance elements. Converts `parameters` into per-vertex
/// D3D input elements and then `inst_parameters` into per-instance ones (`D3D11_INPUT_PER_INSTANCE_DATA`
/// with each element's [`m_StepRate`](crate::graphics_engine::graphics_engine::SInstancedVertexElement::m_StepRate)), assigning each element
/// the running byte offset of its stream, creates the D3D input layout against `program`'s bytecode
/// (raising the graphics critical-error path on failure), and records the streams' byte sizes in the
/// returned handle. The element arrays are not retained. Nothing is cached: every call allocates a
/// new handle from the device's allocator and creates a new D3D layout.
/// [`RenderBlockTypeGeneralMkIII::Create`](crate::graphics_engine::render_block::RenderBlockTypeGeneralMkIII::Create)
/// calls it once per hardware-instanced layout of the type, and the bark, foliage, and occluder types'
/// `Create` call it for theirs.
pub unsafe fn CreateVertexDeclarationInstanced(
    device: *mut crate::graphics_engine::graphics_engine::HDevice_t,
    parameters: *const crate::graphics_engine::graphics_engine::SVertexElement,
    parameters_count: i32,
    inst_parameters: *const crate::graphics_engine::graphics_engine::SInstancedVertexElement,
    inst_parameters_count: i32,
    program: *mut crate::graphics_engine::graphics_engine::HVertexProgram_t,
) -> *mut crate::graphics_engine::graphics_engine::HVertexDeclaration_t {
    unsafe {
        let f: unsafe extern "system" fn(
            device: *mut crate::graphics_engine::graphics_engine::HDevice_t,
            parameters: *const crate::graphics_engine::graphics_engine::SVertexElement,
            parameters_count: i32,
            inst_parameters: *const crate::graphics_engine::graphics_engine::SInstancedVertexElement,
            inst_parameters_count: i32,
            program: *mut crate::graphics_engine::graphics_engine::HVertexProgram_t,
        ) -> *mut crate::graphics_engine::graphics_engine::HVertexDeclaration_t = ::std::mem::transmute(
            CreateVertexDeclarationInstanced_ADDRESS,
        );
        f(
            device,
            parameters,
            parameters_count,
            inst_parameters,
            inst_parameters_count,
            program,
        )
    }
}
pub const CreateVertexDeclaration_ADDRESS: usize = 0x141952F00;
/// Creates a vertex declaration with per-vertex elements only: the conversion
/// [`CreateVertexDeclarationInstanced`](crate::graphics_engine::graphics_engine::CreateVertexDeclarationInstanced) applies to its `parameters`, the same allocation, and the same
/// critical-error path on failure.
pub unsafe fn CreateVertexDeclaration(
    device: *mut crate::graphics_engine::graphics_engine::HDevice_t,
    parameters: *const crate::graphics_engine::graphics_engine::SVertexElement,
    parameters_count: i32,
    program: *mut crate::graphics_engine::graphics_engine::HVertexProgram_t,
) -> *mut crate::graphics_engine::graphics_engine::HVertexDeclaration_t {
    unsafe {
        let f: unsafe extern "system" fn(
            device: *mut crate::graphics_engine::graphics_engine::HDevice_t,
            parameters: *const crate::graphics_engine::graphics_engine::SVertexElement,
            parameters_count: i32,
            program: *mut crate::graphics_engine::graphics_engine::HVertexProgram_t,
        ) -> *mut crate::graphics_engine::graphics_engine::HVertexDeclaration_t = ::std::mem::transmute(
            CreateVertexDeclaration_ADDRESS,
        );
        f(device, parameters, parameters_count, program)
    }
}
pub const DestroyVertexDeclaration_ADDRESS: usize = 0x1419532D0;
/// Destroys a vertex declaration: releases its D3D input layout and returns the handle to the
/// device's allocator.
pub unsafe fn DestroyVertexDeclaration(
    device: *mut crate::graphics_engine::graphics_engine::HDevice_t,
    declaration: *mut crate::graphics_engine::graphics_engine::HVertexDeclaration_t,
) {
    unsafe {
        let f: unsafe extern "system" fn(
            device: *mut crate::graphics_engine::graphics_engine::HDevice_t,
            declaration: *mut crate::graphics_engine::graphics_engine::HVertexDeclaration_t,
        ) = ::std::mem::transmute(DestroyVertexDeclaration_ADDRESS);
        f(device, declaration)
    }
}
pub const CreateConstantBuffer_ADDRESS: usize = 0x141952DC0;
/// Creates a constant buffer of `register_count` 16-byte registers with the given usage
/// (`Graphics::EUsageType`; the dynamic usage adds CPU write access), initialised from `data` when it
/// is non-null. Allocates the handle from the device's allocator and raises the graphics
/// critical-error path when the D3D creation fails.
pub unsafe fn CreateConstantBuffer(
    device: *mut crate::graphics_engine::graphics_engine::HDevice_t,
    register_count: i32,
    usage: i32,
    data: *const ::std::ffi::c_void,
    tag: bool,
) -> *mut ::std::ffi::c_void {
    unsafe {
        let f: unsafe extern "system" fn(
            device: *mut crate::graphics_engine::graphics_engine::HDevice_t,
            register_count: i32,
            usage: i32,
            data: *const ::std::ffi::c_void,
            tag: bool,
        ) -> *mut ::std::ffi::c_void = ::std::mem::transmute(
            CreateConstantBuffer_ADDRESS,
        );
        f(device, register_count, usage, data, tag)
    }
}
pub const SetupRenderStates_ADDRESS: usize = 0x14195FEA0;
/// The pre-draw pipeline-state flush at the top of every draw wrapper: for each dirty state category
/// (samplers, depth-stencil, blend, rasterizer) it decodes the packed state index staged on the context
/// -- creating and caching the D3D state object on first use ([`CreateDepthStencilState`](crate::graphics_engine::graphics_engine::CreateDepthStencilState)) -- binds it,
/// and clears the dirty flag. The depth-stencil bind reads
/// [`HContext_t::m_DepthStencilStateIndex`](crate::graphics_engine::graphics_engine::HContext_t::m_DepthStencilStateIndex) / [`HContext_t::m_StencilRef`](crate::graphics_engine::graphics_engine::HContext_t::m_StencilRef) and issues the sole
/// `OMSetDepthStencilState`, only when the index or ref changed since the last draw.
pub unsafe fn SetupRenderStates(
    context: *mut crate::graphics_engine::graphics_engine::HContext_t,
    a2: *mut ::std::ffi::c_void,
) {
    unsafe {
        let f: unsafe extern "system" fn(
            context: *mut crate::graphics_engine::graphics_engine::HContext_t,
            a2: *mut ::std::ffi::c_void,
        ) = ::std::mem::transmute(SetupRenderStates_ADDRESS);
        f(context, a2)
    }
}
pub const CreateDepthStencilState_ADDRESS: usize = 0x14195F9D0;
/// Decodes a packed depth-stencil state index (see [`HContext_t::m_DepthStencilStateIndex`](crate::graphics_engine::graphics_engine::HContext_t::m_DepthStencilStateIndex)) into a
/// `D3D11_DEPTH_STENCIL_DESC` and creates+caches the `ID3D11DepthStencilState`. Called by
/// [`SetupRenderStates`](crate::graphics_engine::graphics_engine::SetupRenderStates) on the first bind of each distinct index.
pub unsafe fn CreateDepthStencilState(
    context: *mut crate::graphics_engine::graphics_engine::HContext_t,
    index: u64,
) -> u64 {
    unsafe {
        let f: unsafe extern "system" fn(
            context: *mut crate::graphics_engine::graphics_engine::HContext_t,
            index: u64,
        ) -> u64 = ::std::mem::transmute(CreateDepthStencilState_ADDRESS);
        f(context, index)
    }
}
pub const SetRenderSetup_ADDRESS: usize = 0x141966D20;
/// Binds a render setup as the active output on the context and sets the viewport. Applies the setup's
/// render-target views and depth-stencil (`OMSetRenderTargets`), then sets the rasterizer viewport:
/// [`HRenderSetup_t::m_Viewport`](crate::graphics_engine::graphics_engine::HRenderSetup_t::m_Viewport) when [`HRenderSetup_t::m_HasCustomViewport`](crate::graphics_engine::graphics_engine::HRenderSetup_t::m_HasCustomViewport) is set, otherwise a
/// synthesized viewport covering the full render target (`0, 0, width, height, 0, 1`). It is the single
/// viewport write on the render-setup path -- the passes that draw after it inherit this viewport.
/// `force` re-applies the setup even when it matches the currently-bound one; its exact effect is
/// unconfirmed.
pub unsafe fn SetRenderSetup(
    context: *mut crate::graphics_engine::graphics_engine::HContext_t,
    setup: *mut crate::graphics_engine::graphics_engine::HRenderSetup_t,
    force: bool,
) {
    unsafe {
        let f: unsafe extern "system" fn(
            context: *mut crate::graphics_engine::graphics_engine::HContext_t,
            setup: *mut crate::graphics_engine::graphics_engine::HRenderSetup_t,
            force: bool,
        ) = ::std::mem::transmute(SetRenderSetup_ADDRESS);
        f(context, setup, force)
    }
}
pub const ScaleRenderSetups_ADDRESS: usize = 0x1400B8AA0;
/// Gives each render setup in the vector a custom viewport of its own full size times the scale,
/// rounded up, at the target's top left. A scale of one still sets the custom viewport.
pub unsafe fn ScaleRenderSetups(
    setups: *mut crate::types::std_vector::Vector<
        *mut crate::graphics_engine::graphics_engine::HRenderSetup_t,
    >,
    scale_x: f32,
    scale_y: f32,
) {
    unsafe {
        let f: unsafe extern "system" fn(
            setups: *mut crate::types::std_vector::Vector<
                *mut crate::graphics_engine::graphics_engine::HRenderSetup_t,
            >,
            scale_x: f32,
            scale_y: f32,
        ) = ::std::mem::transmute(ScaleRenderSetups_ADDRESS);
        f(setups, scale_x, scale_y)
    }
}
pub const SetRenderSetupViewport_ADDRESS: usize = 0x141956540;
/// Sets or clears a render setup's custom viewport ([`HRenderSetup_t::m_HasCustomViewport`](crate::graphics_engine::graphics_engine::HRenderSetup_t::m_HasCustomViewport) and
/// [`HRenderSetup_t::m_Viewport`](crate::graphics_engine::graphics_engine::HRenderSetup_t::m_Viewport)). With `enable` clear, the other arguments are ignored.
pub unsafe fn SetRenderSetupViewport(
    setup: *mut crate::graphics_engine::graphics_engine::HRenderSetup_t,
    enable: bool,
    width: i32,
    x: i32,
    height: i32,
    y: i32,
    depth_range: f32,
    min_depth: f32,
) {
    unsafe {
        let f: unsafe extern "system" fn(
            setup: *mut crate::graphics_engine::graphics_engine::HRenderSetup_t,
            enable: bool,
            width: i32,
            x: i32,
            height: i32,
            y: i32,
            depth_range: f32,
            min_depth: f32,
        ) = ::std::mem::transmute(SetRenderSetupViewport_ADDRESS);
        f(setup, enable, width, x, height, y, depth_range, min_depth)
    }
}
pub const GetRenderSetupViewport_ADDRESS: usize = 0x141956460;
/// Reads a render setup's viewport: the custom one when it is set, and otherwise the size of its
/// first colour target or, without one, its depth target.
pub unsafe fn GetRenderSetupViewport(
    setup: *const crate::graphics_engine::graphics_engine::HRenderSetup_t,
    enabled: *mut bool,
    width: *mut i32,
    x: *mut i32,
    height: *mut i32,
    y: *mut i32,
    depth_range: *mut f32,
    min_depth: *mut f32,
) {
    unsafe {
        let f: unsafe extern "system" fn(
            setup: *const crate::graphics_engine::graphics_engine::HRenderSetup_t,
            enabled: *mut bool,
            width: *mut i32,
            x: *mut i32,
            height: *mut i32,
            y: *mut i32,
            depth_range: *mut f32,
            min_depth: *mut f32,
        ) = ::std::mem::transmute(GetRenderSetupViewport_ADDRESS);
        f(setup, enabled, width, x, height, y, depth_range, min_depth)
    }
}
pub const CreateTimeStampQuery_ADDRESS: usize = 0x141955850;
/// Creates a `D3D11_QUERY_TIMESTAMP` query on the device (device vtable `CreateQuery`); raises the
/// graphics critical-error path on failure.
pub unsafe fn CreateTimeStampQuery(
    device: *mut crate::graphics_engine::graphics_engine::HDevice_t,
) -> *mut crate::graphics_engine::graphics_engine::HTimeStampQuery_t {
    unsafe {
        let f: unsafe extern "system" fn(
            device: *mut crate::graphics_engine::graphics_engine::HDevice_t,
        ) -> *mut crate::graphics_engine::graphics_engine::HTimeStampQuery_t = ::std::mem::transmute(
            CreateTimeStampQuery_ADDRESS,
        );
        f(device)
    }
}
pub const DestroyTimeStampQuery_ADDRESS: usize = 0x1419558A0;
/// Releases a timestamp query.
pub unsafe fn DestroyTimeStampQuery(
    device: *mut crate::graphics_engine::graphics_engine::HDevice_t,
    query: *mut crate::graphics_engine::graphics_engine::HTimeStampQuery_t,
) {
    unsafe {
        let f: unsafe extern "system" fn(
            device: *mut crate::graphics_engine::graphics_engine::HDevice_t,
            query: *mut crate::graphics_engine::graphics_engine::HTimeStampQuery_t,
        ) = ::std::mem::transmute(DestroyTimeStampQuery_ADDRESS);
        f(device, query)
    }
}
pub const SetTimeStampQuery_ADDRESS: usize = 0x1419558B0;
/// Records a timestamp on the context (`ID3D11DeviceContext::End` on the query), under the context
/// mutex when present.
pub unsafe fn SetTimeStampQuery(
    context: *mut crate::graphics_engine::graphics_engine::HContext_t,
    query: *mut crate::graphics_engine::graphics_engine::HTimeStampQuery_t,
) {
    unsafe {
        let f: unsafe extern "system" fn(
            context: *mut crate::graphics_engine::graphics_engine::HContext_t,
            query: *mut crate::graphics_engine::graphics_engine::HTimeStampQuery_t,
        ) = ::std::mem::transmute(SetTimeStampQuery_ADDRESS);
        f(context, query)
    }
}
pub const QueryTimeStamp_ADDRESS: usize = 0x141955920;
/// Reads a timestamp query's tick value (`GetData`, non-blocking). Returns `0` while the result is
/// still pending.
pub unsafe fn QueryTimeStamp(
    context: *mut crate::graphics_engine::graphics_engine::HContext_t,
    query: *mut crate::graphics_engine::graphics_engine::HTimeStampQuery_t,
) -> u64 {
    unsafe {
        let f: unsafe extern "system" fn(
            context: *mut crate::graphics_engine::graphics_engine::HContext_t,
            query: *mut crate::graphics_engine::graphics_engine::HTimeStampQuery_t,
        ) -> u64 = ::std::mem::transmute(QueryTimeStamp_ADDRESS);
        f(context, query)
    }
}
pub const CreateTimeStampDisjointQuery_ADDRESS: usize = 0x1419559C0;
/// Creates a `D3D11_QUERY_TIMESTAMP_DISJOINT` query on the device; raises the graphics
/// critical-error path on failure.
pub unsafe fn CreateTimeStampDisjointQuery(
    device: *mut crate::graphics_engine::graphics_engine::HDevice_t,
) -> *mut crate::graphics_engine::graphics_engine::HTimeStampDisjointQuery_t {
    unsafe {
        let f: unsafe extern "system" fn(
            device: *mut crate::graphics_engine::graphics_engine::HDevice_t,
        ) -> *mut crate::graphics_engine::graphics_engine::HTimeStampDisjointQuery_t = ::std::mem::transmute(
            CreateTimeStampDisjointQuery_ADDRESS,
        );
        f(device)
    }
}
pub const DestroyTimeStampDisjointQuery_ADDRESS: usize = 0x141955A10;
/// Releases a timestamp-disjoint query.
pub unsafe fn DestroyTimeStampDisjointQuery(
    device: *mut crate::graphics_engine::graphics_engine::HDevice_t,
    query: *mut crate::graphics_engine::graphics_engine::HTimeStampDisjointQuery_t,
) {
    unsafe {
        let f: unsafe extern "system" fn(
            device: *mut crate::graphics_engine::graphics_engine::HDevice_t,
            query: *mut crate::graphics_engine::graphics_engine::HTimeStampDisjointQuery_t,
        ) = ::std::mem::transmute(DestroyTimeStampDisjointQuery_ADDRESS);
        f(device, query)
    }
}
pub const BeginTimeStampDisjointQuery_ADDRESS: usize = 0x141955A20;
/// Begins the disjoint interval (`ID3D11DeviceContext::Begin`), under the context mutex when
/// present.
pub unsafe fn BeginTimeStampDisjointQuery(
    context: *mut crate::graphics_engine::graphics_engine::HContext_t,
    query: *mut crate::graphics_engine::graphics_engine::HTimeStampDisjointQuery_t,
) {
    unsafe {
        let f: unsafe extern "system" fn(
            context: *mut crate::graphics_engine::graphics_engine::HContext_t,
            query: *mut crate::graphics_engine::graphics_engine::HTimeStampDisjointQuery_t,
        ) = ::std::mem::transmute(BeginTimeStampDisjointQuery_ADDRESS);
        f(context, query)
    }
}
pub const EndTimeStampDisjointQuery_ADDRESS: usize = 0x1419558B0;
/// Ends the disjoint interval (`ID3D11DeviceContext::End`). The body is
/// identical-code-folded with [`SetTimeStampQuery`](crate::graphics_engine::graphics_engine::SetTimeStampQuery) (both call `End` under the context mutex), so
/// this shares its address. IDA places this name on an unrelated
/// two-instruction stub.
pub unsafe fn EndTimeStampDisjointQuery(
    context: *mut crate::graphics_engine::graphics_engine::HContext_t,
    query: *mut crate::graphics_engine::graphics_engine::HTimeStampDisjointQuery_t,
) {
    unsafe {
        let f: unsafe extern "system" fn(
            context: *mut crate::graphics_engine::graphics_engine::HContext_t,
            query: *mut crate::graphics_engine::graphics_engine::HTimeStampDisjointQuery_t,
        ) = ::std::mem::transmute(EndTimeStampDisjointQuery_ADDRESS);
        f(context, query)
    }
}
pub const QueryTimeStampFrequency_ADDRESS: usize = 0x141955B00;
/// Reads a disjoint query's result (`GetData`, non-blocking): writes the GPU tick frequency to
/// `out_frequency` (`0` while pending) and returns the interval's status.
pub unsafe fn QueryTimeStampFrequency(
    context: *mut crate::graphics_engine::graphics_engine::HContext_t,
    query: *mut crate::graphics_engine::graphics_engine::HTimeStampDisjointQuery_t,
    out_frequency: *mut u64,
) -> crate::graphics_engine::graphics_engine::FrequencyStatus {
    unsafe {
        let f: unsafe extern "system" fn(
            context: *mut crate::graphics_engine::graphics_engine::HContext_t,
            query: *mut crate::graphics_engine::graphics_engine::HTimeStampDisjointQuery_t,
            out_frequency: *mut u64,
        ) -> crate::graphics_engine::graphics_engine::FrequencyStatus = ::std::mem::transmute(
            QueryTimeStampFrequency_ADDRESS,
        );
        f(context, query, out_frequency)
    }
}
pub const BeginScopeMarker_ADDRESS: usize = 0x141954D10;
/// The developer scope-marker begin: opens a named instrumentation scope on the context. Compiled
/// to an empty function, but its call sites and name strings survive
/// throughout the renderer -- the frame stages in `CGraphicsEngine::HandleDrawThreadTask`
/// (`"Frame setup"`, `"CopyEffectTextures"`, `"Debug UI"`), the post-effect stack (SMAA, FXAA,
/// depth of field, motion blur, lens flare, glare, tone mapping), deferred lighting, SSAO, SSR,
/// environment reflections, water, terrain restores, and the per-render-block-type runs opened by
/// [`RenderPass::ChangeRenderBlockType`](crate::graphics_engine::render_pass::RenderPass::ChangeRenderBlockType)
/// (named by each type's
/// [`GetTypeName`](crate::graphics_engine::render_engine::RenderBlockTypeBase::GetTypeName)). Scopes nest
/// per context and are closed by [`EndScopeMarker`](crate::graphics_engine::graphics_engine::EndScopeMarker); the RAII wrapper `Graphics::CScopeMarker`
/// calls the pair from its constructor and destructor.
pub unsafe fn BeginScopeMarker(
    context: *mut crate::graphics_engine::graphics_engine::HContext_t,
    name: *const u8,
) {
    unsafe {
        let f: unsafe extern "system" fn(
            context: *mut crate::graphics_engine::graphics_engine::HContext_t,
            name: *const u8,
        ) = ::std::mem::transmute(BeginScopeMarker_ADDRESS);
        f(context, name)
    }
}
pub const EndScopeMarker_ADDRESS: usize = 0x141954D20;
/// Closes the innermost scope opened by [`BeginScopeMarker`](crate::graphics_engine::graphics_engine::BeginScopeMarker) on the context. Compiled to an empty
/// function; the call sites survive.
pub unsafe fn EndScopeMarker(
    context: *mut crate::graphics_engine::graphics_engine::HContext_t,
) {
    unsafe {
        let f: unsafe extern "system" fn(
            context: *mut crate::graphics_engine::graphics_engine::HContext_t,
        ) = ::std::mem::transmute(EndScopeMarker_ADDRESS);
        f(context)
    }
}
pub const graphics_flip_ADDRESS: usize = 0x14195A820;
/// The low-level present.
unsafe fn graphics_flip(
    device: *mut crate::graphics_engine::graphics_engine::HDevice_t,
) -> i32 {
    unsafe {
        let f: unsafe extern "system" fn(
            device: *mut crate::graphics_engine::graphics_engine::HDevice_t,
        ) -> i32 = ::std::mem::transmute(graphics_flip_ADDRESS);
        f(device)
    }
}
pub const HandleDrawThreadTaskProxy_ADDRESS: usize = 0x1400F2C70;
/// The fragment-job trampoline `CGraphicsEngine::DispatchDraw` posts when the draw runs on a worker:
/// loads the graphics engine singleton and tail-calls
/// [`HandleDrawThreadTask`](crate::graphics_engine::graphics_engine::GraphicsEngine::HandleDrawThreadTask) with `param`.
pub unsafe fn HandleDrawThreadTaskProxy(
    param: *mut crate::graphics_engine::graphics_engine::DrawThreadTaskParam,
) -> u32 {
    unsafe {
        let f: unsafe extern "system" fn(
            param: *mut crate::graphics_engine::graphics_engine::DrawThreadTaskParam,
        ) -> u32 = ::std::mem::transmute(HandleDrawThreadTaskProxy_ADDRESS);
        f(param)
    }
}
