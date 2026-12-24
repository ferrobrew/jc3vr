#![cfg_attr(any(), rustfmt::skip)]
#[derive(Copy, Clone)]
#[repr(C, align(4))]
/// The settings of the ambient occlusion (`SSAOParams`). The occlusion is gathered from a disc about
/// each point; the disc's radius, the bias, and the strength each go from a near to a far value over
/// [`m_Range`](crate::graphics_engine::ssao::SSAOParams::m_Range).
pub struct SSAOParams {
    pub m_Radius: f32,
    pub m_BiasFactor: f32,
    pub m_DepthFade: f32,
    pub m_Power: f32,
    /// The view depth at which the far values are reached and the occlusion has faded out, metres.
    pub m_Range: f32,
    pub m_RejectDiff: f32,
    /// How far apart the blur's taps are, in texels.
    pub m_BlurAmount: f32,
    /// The disc's radius at the camera, metres.
    pub m_RadiusNear: f32,
    /// The disc's radius at the far end of the range, metres.
    pub m_RadiusFar: f32,
    pub m_BiasFactorNear: f32,
    pub m_BiasFactorFar: f32,
    pub m_PowerNear: f32,
    pub m_PowerFar: f32,
    /// How sharply the blur stops at a step in the depth.
    pub m_EdgeSharpness: f32,
    /// The exponent the gathered occlusion is raised to.
    pub m_OcclusionFalloff: f32,
}
fn _SSAOParams_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0x3C], SSAOParams>([0u8; 0x3C]);
    }
    unreachable!()
}
impl SSAOParams {}
impl std::convert::AsRef<SSAOParams> for SSAOParams {
    fn as_ref(&self) -> &SSAOParams {
        self
    }
}
impl std::convert::AsMut<SSAOParams> for SSAOParams {
    fn as_mut(&mut self) -> &mut SSAOParams {
        self
    }
}
#[repr(C, align(8))]
/// The screen-space ambient-occlusion render pass.
///
/// It maintains a two-slot temporal AO history, blended in when `m_EnableTemporalFilter` is set. The
/// history index advances once per render-block draw (an inlined `SetNextHistoryBuffer` at the end of
/// the apply), not in the per-frame list rotation.
///
/// The render block's final composite draw is outside the `m_EnableTemporalFilter` branch: with the
/// flag clear the block skips the temporal resolve and the history blur, and the composite reads the
/// blurred occlusion target instead of the current history slot (through the same sampler), and the
/// history index does not advance. `m_FirstPass` is the engine's "no valid history, compute fresh"
/// lever: it skips the history blur and weights the temporal shader fully toward the current AO. The
/// render block clears it inside the temporal branch, so it stays set while the flag is clear.
pub struct SSAOPass {
    _field_0: [u8; 2464],
    /// The previously-resolved slot of the two-slot temporal AO history; the resolve samples it. It
    /// advances once per draw (the inlined `SetNextHistoryBuffer`), independent of `m_FirstPass`.
    pub m_PrevFrameIndex: u32,
    /// The current slot the resolve writes and the final composite samples; advances with
    /// [`m_PrevFrameIndex`](crate::graphics_engine::ssao::SSAOPass::m_PrevFrameIndex).
    pub m_CurrFrameIndex: u32,
    _field_9a8: [u8; 8],
    /// Enables the temporal filter, blending the current AO against the previous frame's result
    /// through the history ping-pong. Defaults on. With it clear the composite reads the blurred
    /// occlusion directly and the history is neither written nor advanced. The history reset that
    /// keeps the filter running is [`m_FirstPass`](crate::graphics_engine::ssao::SSAOPass::m_FirstPass).
    pub m_EnableTemporalFilter: bool,
    pub m_EnableDisocclusionTest: bool,
    pub m_EnableDeltaWeighting: bool,
    /// The "no valid history" lever. When set, it skips the history resolve and weights the temporal
    /// shader fully toward the current AO; the render block clears it after the first apply.
    pub m_FirstPass: bool,
    _field_9b4: [u8; 100],
    /// The scene depth the pass reads.
    pub m_DepthBufferCopy: *mut crate::graphics_engine::texture::Texture,
    /// The scene's normals the pass reads, in world space.
    pub m_NormalBuffer: *mut crate::graphics_engine::texture::Texture,
    _field_a28: [u8; 32],
    pub m_SSAOParams: crate::graphics_engine::ssao::SSAOParams,
    _field_a84: [u8; 12],
    /// Whether the pass draws at all.
    pub m_EnableSSAO: bool,
    _field_a91: [u8; 3],
    /// The scale of the pass's working size against the display size, 1 by default.
    /// [`ResizeTextures`](crate::graphics_engine::ssao::SSAOPass::ResizeTextures) reads it, and nothing else does, so a change takes
    /// effect at the next resize.
    pub m_Resolution: f32,
    _field_a98: [u8; 8],
}
fn _SSAOPass_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0xAA0], SSAOPass>([0u8; 0xAA0]);
    }
    unreachable!()
}
impl SSAOPass {
    pub const Draw_ADDRESS: usize = 0x1401A3ED0;
    /// Sets up the render context and enqueues the AO render block onto the active draw list.
    pub unsafe fn Draw(&mut self) {
        unsafe {
            let f: unsafe extern "system" fn(this: *mut Self) = ::std::mem::transmute(
                Self::Draw_ADDRESS,
            );
            f(self as *mut Self as _)
        }
    }
    pub const ResizeTextures_ADDRESS: usize = 0x140175570;
    /// Resizes the pass's targets for a display of `width` by `height` and re-creates their render
    /// setups: the linearised depth and its mip chain at the display size times
    /// [`m_Resolution`](crate::graphics_engine::ssao::SSAOPass::m_Resolution), and the occlusion, its blur, and the temporal history at
    /// half of that on each axis. Called from `CRenderEngine::ResizeTextures`. Returns whether every
    /// resize succeeded.
    pub unsafe fn ResizeTextures(
        &mut self,
        device: *mut crate::graphics_engine::device::Device,
        width: i32,
        height: i32,
    ) -> bool {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *mut Self,
                device: *mut crate::graphics_engine::device::Device,
                width: i32,
                height: i32,
            ) -> bool = ::std::mem::transmute(Self::ResizeTextures_ADDRESS);
            f(self as *mut Self as _, device, width, height)
        }
    }
}
impl std::convert::AsRef<SSAOPass> for SSAOPass {
    fn as_ref(&self) -> &SSAOPass {
        self
    }
}
impl std::convert::AsMut<SSAOPass> for SSAOPass {
    fn as_mut(&mut self) -> &mut SSAOPass {
        self
    }
}
