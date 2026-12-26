#![cfg_attr(any(), rustfmt::skip)]
#[repr(i32)]
#[derive(PartialEq, Eq, PartialOrd, Ord, Debug, Copy, Clone)]
/// Anti-aliasing resolve mode.
pub enum AAMode {
    AA_NONE = 0isize as _,
    AA_FXAA_COMPUTE = 1isize as _,
    AA_SMAA = 2isize as _,
    AA_SMAA_T2X = 3isize as _,
    AA_FXAA = 4isize as _,
}
fn _AAMode_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0x4], AAMode>([0u8; 0x4]);
    }
    unreachable!()
}
#[repr(C, align(8))]
/// The anti-aliasing resolve. [`AAMode::AA_SMAA_T2X`](crate::graphics_engine::post_effects::AAMode::AA_SMAA_T2X) additionally reprojects against a previous-frame
/// history texture.
pub struct AntiAliasingEffect {
    _field_0: [u8; 768],
    pub m_Mode: crate::graphics_engine::post_effects::AAMode,
    _field_304: [u8; 4],
}
fn _AntiAliasingEffect_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0x308], AntiAliasingEffect>([0u8; 0x308]);
    }
    unreachable!()
}
impl AntiAliasingEffect {
    pub const Apply_ADDRESS: usize = 0x1400BC9A0;
    /// `slot` is the in/out post-effect result-slot index.
    pub unsafe fn Apply(
        &mut self,
        ctx: *mut crate::graphics_engine::graphics_engine::HContext_t,
        pec: *mut crate::graphics_engine::post_effects::PostEffectContext,
        mgr: *mut crate::graphics_engine::post_effects::PostEffectsManager,
        slot: *mut u32,
    ) -> u64 {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *mut Self,
                ctx: *mut crate::graphics_engine::graphics_engine::HContext_t,
                pec: *mut crate::graphics_engine::post_effects::PostEffectContext,
                mgr: *mut crate::graphics_engine::post_effects::PostEffectsManager,
                slot: *mut u32,
            ) -> u64 = ::std::mem::transmute(Self::Apply_ADDRESS);
            f(self as *mut Self as _, ctx, pec, mgr, slot)
        }
    }
    pub const ApplySubsampleJitter_ADDRESS: usize = 0x1400C7700;
    /// Post-multiplies the sub-pixel clip-space jitter translation onto `proj`, only when the resolve
    /// mode is [`AAMode::AA_SMAA_T2X`](crate::graphics_engine::post_effects::AAMode::AA_SMAA_T2X). The phase comes from the previous-frame counter parity.
    pub unsafe fn ApplySubsampleJitter(
        &self,
        proj: *mut crate::types::math::Matrix4,
        width: i32,
        height: i32,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *const Self,
                proj: *mut crate::types::math::Matrix4,
                width: i32,
                height: i32,
            ) = ::std::mem::transmute(Self::ApplySubsampleJitter_ADDRESS);
            f(self as *const Self as _, proj, width, height)
        }
    }
    pub const CreateRenderTargetResources_ADDRESS: usize = 0x1400A5E30;
    /// Allocates the temporal history ping-pong textures and their render setups, sized `width` by
    /// `height`.
    pub unsafe fn CreateRenderTargetResources(
        &mut self,
        mgr: *const crate::graphics_engine::post_effects::PostEffectsManager,
        width: i32,
        height: i32,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *mut Self,
                mgr: *const crate::graphics_engine::post_effects::PostEffectsManager,
                width: i32,
                height: i32,
            ) = ::std::mem::transmute(Self::CreateRenderTargetResources_ADDRESS);
            f(self as *mut Self as _, mgr, width, height)
        }
    }
}
impl std::convert::AsRef<AntiAliasingEffect> for AntiAliasingEffect {
    fn as_ref(&self) -> &AntiAliasingEffect {
        self
    }
}
impl std::convert::AsMut<AntiAliasingEffect> for AntiAliasingEffect {
    fn as_mut(&mut self) -> &mut AntiAliasingEffect {
        self
    }
}
#[repr(i32)]
#[derive(PartialEq, Eq, PartialOrd, Ord, Debug, Copy, Clone)]
/// How [`GlareEffect::Apply`](crate::graphics_engine::post_effects::GlareEffect::Apply) turns its levels into the bloom.
pub enum BloomTechnique {
    Separate = 1isize as _,
    Accumulated = 2isize as _,
}
fn _BloomTechnique_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0x4], BloomTechnique>([0u8; 0x4]);
    }
    unreachable!()
}
#[repr(C, align(8))]
/// The Gaussian blur, used on the non-bokeh path.
pub struct BlurEffect {}
impl BlurEffect {
    pub const Apply_ADDRESS: usize = 0x1400BCB10;
    pub unsafe fn Apply(
        &mut self,
        ctx: *mut crate::graphics_engine::graphics_engine::HContext_t,
        pec: *mut crate::graphics_engine::post_effects::PostEffectContext,
        mgr: *mut crate::graphics_engine::post_effects::PostEffectsManager,
    ) -> bool {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *mut Self,
                ctx: *mut crate::graphics_engine::graphics_engine::HContext_t,
                pec: *mut crate::graphics_engine::post_effects::PostEffectContext,
                mgr: *mut crate::graphics_engine::post_effects::PostEffectsManager,
            ) -> bool = ::std::mem::transmute(Self::Apply_ADDRESS);
            f(self as *mut Self as _, ctx, pec, mgr)
        }
    }
}
impl std::convert::AsRef<BlurEffect> for BlurEffect {
    fn as_ref(&self) -> &BlurEffect {
        self
    }
}
impl std::convert::AsMut<BlurEffect> for BlurEffect {
    fn as_mut(&mut self) -> &mut BlurEffect {
        self
    }
}
#[repr(C, align(8))]
/// The bokeh blur, used when [`PostEffectsManager::IsBokehActive`](crate::graphics_engine::post_effects::PostEffectsManager::IsBokehActive); runs after
/// [`DownScale2x2PackFocus`](crate::graphics_engine::post_effects::DownScale2x2PackFocus).
pub struct BlurEffectBokeh {}
impl BlurEffectBokeh {
    pub const Apply_ADDRESS: usize = 0x1400A7870;
    pub unsafe fn Apply(
        &mut self,
        ctx: *mut crate::graphics_engine::graphics_engine::HContext_t,
        pec: *mut crate::graphics_engine::post_effects::PostEffectContext,
        mgr: *mut crate::graphics_engine::post_effects::PostEffectsManager,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *mut Self,
                ctx: *mut crate::graphics_engine::graphics_engine::HContext_t,
                pec: *mut crate::graphics_engine::post_effects::PostEffectContext,
                mgr: *mut crate::graphics_engine::post_effects::PostEffectsManager,
            ) = ::std::mem::transmute(Self::Apply_ADDRESS);
            f(self as *mut Self as _, ctx, pec, mgr)
        }
    }
}
impl std::convert::AsRef<BlurEffectBokeh> for BlurEffectBokeh {
    fn as_ref(&self) -> &BlurEffectBokeh {
        self
    }
}
impl std::convert::AsMut<BlurEffectBokeh> for BlurEffectBokeh {
    fn as_mut(&mut self) -> &mut BlurEffectBokeh {
        self
    }
}
#[repr(C, align(8))]
pub struct DepthOfFieldEffect {}
impl DepthOfFieldEffect {
    pub const Apply_ADDRESS: usize = 0x1400C7890;
    pub unsafe fn Apply(
        &mut self,
        ctx: *mut crate::graphics_engine::graphics_engine::HContext_t,
        pec: *mut crate::graphics_engine::post_effects::PostEffectContext,
        mgr: *mut crate::graphics_engine::post_effects::PostEffectsManager,
        input: u32,
    ) -> u32 {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *mut Self,
                ctx: *mut crate::graphics_engine::graphics_engine::HContext_t,
                pec: *mut crate::graphics_engine::post_effects::PostEffectContext,
                mgr: *mut crate::graphics_engine::post_effects::PostEffectsManager,
                input: u32,
            ) -> u32 = ::std::mem::transmute(Self::Apply_ADDRESS);
            f(self as *mut Self as _, ctx, pec, mgr, input)
        }
    }
}
impl std::convert::AsRef<DepthOfFieldEffect> for DepthOfFieldEffect {
    fn as_ref(&self) -> &DepthOfFieldEffect {
        self
    }
}
impl std::convert::AsMut<DepthOfFieldEffect> for DepthOfFieldEffect {
    fn as_mut(&mut self) -> &mut DepthOfFieldEffect {
        self
    }
}
#[repr(C, align(8))]
/// The bokeh depth-of-field downscale prepass: a 2x2 pack plus focus.
pub struct DownScale2x2PackFocus {
    _field_0: [u8; 192],
    /// The effect's own working resolution, at a quarter of the scene's.
    pub m_Width: u32,
    pub m_Height: u32,
}
fn _DownScale2x2PackFocus_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0xC8], DownScale2x2PackFocus>([0u8; 0xC8]);
    }
    unreachable!()
}
impl DownScale2x2PackFocus {
    pub const Apply_ADDRESS: usize = 0x1400C82E0;
    /// Runs the prepass: a near-field circle-of-confusion prologue built entirely out of compute
    /// dispatches, then the packing draw.
    ///
    /// The prologue works on a quarter-resolution pair of single-channel textures (the effect's own
    /// [`m_Width`](crate::graphics_engine::post_effects::DownScale2x2PackFocus::m_Width)/[`m_Height`](crate::graphics_engine::post_effects::DownScale2x2PackFocus::m_Height) divided by four in each dimension),
    /// and every
    /// [`Dispatch`](crate::graphics_engine::draw::Dispatch) in it is sized `ceil(width / 4 / 32)` by
    /// `ceil(height / 4 / 8)` groups of 32x8 threads, covering that whole texture:
    ///
    /// 1. `bokehextractneardof` reads the depth texture and the manager's focal parameters and writes
    ///    the near-field coverage into the first of the two textures. It takes no view or projection
    ///    matrix -- only the depth-to-linear terms and the focal tuning -- so its result does not
    ///    depend on the camera's projection shape.
    /// 2. `bokehblurneardof` runs four times, two horizontal-then-vertical rounds ping-ponging the two
    ///    textures, so the blurred coverage ends up back in the first. Compute constant 0's `xy` is the
    ///    integer step direction for the round ((1, 0) or (0, 1)) and is the program's only input
    ///    besides the source texture. The kernel is a fixed 7-tap Gaussian, `-3..+3` texels along the
    ///    step, so two rounds reach 6 texels along each axis. Like the extract, the program addresses
    ///    its source and destination directly by `SV_DispatchThreadID`, with no origin or offset term
    ///    and no bounds clamp -- taps outside the texture read zero.
    ///
    /// The packing draw then downsamples the scene into the effect's own render setup with the blurred
    /// near-field coverage bound as a texture, colouring it with the time-of-day haze terms. That draw
    /// is the sole consumer of [`GetViewProjInverse`](crate::graphics_engine::post_effects::GetViewProjInverse), which it uploads as vertex constants 1..4; no
    /// part of the compute prologue reads it.
    pub unsafe fn Apply(
        &mut self,
        ctx: *mut crate::graphics_engine::graphics_engine::HContext_t,
        pec: *mut crate::graphics_engine::post_effects::PostEffectContext,
        mgr: *mut crate::graphics_engine::post_effects::PostEffectsManager,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *mut Self,
                ctx: *mut crate::graphics_engine::graphics_engine::HContext_t,
                pec: *mut crate::graphics_engine::post_effects::PostEffectContext,
                mgr: *mut crate::graphics_engine::post_effects::PostEffectsManager,
            ) = ::std::mem::transmute(Self::Apply_ADDRESS);
            f(self as *mut Self as _, ctx, pec, mgr)
        }
    }
}
impl std::convert::AsRef<DownScale2x2PackFocus> for DownScale2x2PackFocus {
    fn as_ref(&self) -> &DownScale2x2PackFocus {
        self
    }
}
impl std::convert::AsMut<DownScale2x2PackFocus> for DownScale2x2PackFocus {
    fn as_mut(&mut self) -> &mut DownScale2x2PackFocus {
        self
    }
}
#[repr(C, align(8))]
/// The alpha-blended fade quad over the scene.
pub struct FadeEffect {}
impl FadeEffect {
    pub const Apply_ADDRESS: usize = 0x1400A9570;
    pub unsafe fn Apply(
        &mut self,
        ctx: *mut crate::graphics_engine::graphics_engine::HContext_t,
        a3: *mut ::std::ffi::c_void,
    ) -> u64 {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *mut Self,
                ctx: *mut crate::graphics_engine::graphics_engine::HContext_t,
                a3: *mut ::std::ffi::c_void,
            ) -> u64 = ::std::mem::transmute(Self::Apply_ADDRESS);
            f(self as *mut Self as _, ctx, a3)
        }
    }
}
impl std::convert::AsRef<FadeEffect> for FadeEffect {
    fn as_ref(&self) -> &FadeEffect {
        self
    }
}
impl std::convert::AsMut<FadeEffect> for FadeEffect {
    fn as_mut(&mut self) -> &mut FadeEffect {
        self
    }
}
#[repr(C, align(8))]
/// The bloom / glare generator. Writes its own scratch targets, composited later.
pub struct GlareEffect {
    _field_0: [u8; 704],
    /// How the levels become the bloom, [`BloomTechnique::Accumulated`](crate::graphics_engine::post_effects::BloomTechnique::Accumulated) from construction.
    pub m_Technique: crate::graphics_engine::post_effects::BloomTechnique,
    /// How many times the accumulated technique's smallest level is halved from the screen's size, one
    /// to four. Four from construction.
    pub m_MaxDownSamplePower: i32,
    /// Which of the two temporal targets holds the latest result.
    pub m_FinalFrameIndex: u32,
    /// The share of the new result the temporal blend takes, from zero to one.
    pub m_BloomAdaptationSpeed: f32,
    /// Whether the bright pass is eroded and dilated, which drops lone bright pixels. Clear from
    /// construction.
    pub m_UseMorphologicalOpening: bool,
    /// Whether the result is blended with the last frame's. Clear from construction.
    pub m_UseTemporalSmoothing: bool,
    _field_2d2: [u8; 2],
    /// Whether anything blooms: clear, the threshold is out of reach. Set from construction.
    pub m_Enabled: bool,
    _field_2d5: [u8; 3],
}
fn _GlareEffect_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0x2D8], GlareEffect>([0u8; 0x2D8]);
    }
    unreachable!()
}
impl GlareEffect {
    pub const Apply_ADDRESS: usize = 0x1400AA510;
    /// Draws the bloom and the secondary bloom of `source`, the scene at half its size. The bright pass
    /// takes [`PostEffectContext::m_Exposure`](crate::graphics_engine::post_effects::PostEffectContext::m_Exposure) and the threshold's scale from `pec`, and the
    /// threshold and contrast from the manager's
    /// [`m_WorldContext`](crate::graphics_engine::post_effects::PostEffectsManager::m_WorldContext).
    pub unsafe fn Apply(
        &mut self,
        ctx: *mut crate::graphics_engine::graphics_engine::HContext_t,
        pec: *mut crate::graphics_engine::post_effects::PostEffectContext,
        mgr: *mut crate::graphics_engine::post_effects::PostEffectsManager,
        source: *mut crate::graphics_engine::graphics_engine::HTexture_t,
    ) -> u64 {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *mut Self,
                ctx: *mut crate::graphics_engine::graphics_engine::HContext_t,
                pec: *mut crate::graphics_engine::post_effects::PostEffectContext,
                mgr: *mut crate::graphics_engine::post_effects::PostEffectsManager,
                source: *mut crate::graphics_engine::graphics_engine::HTexture_t,
            ) -> u64 = ::std::mem::transmute(Self::Apply_ADDRESS);
            f(self as *mut Self as _, ctx, pec, mgr, source)
        }
    }
}
impl std::convert::AsRef<GlareEffect> for GlareEffect {
    fn as_ref(&self) -> &GlareEffect {
        self
    }
}
impl std::convert::AsMut<GlareEffect> for GlareEffect {
    fn as_mut(&mut self) -> &mut GlareEffect {
        self
    }
}
#[repr(C, align(8))]
pub struct MotionBlurEffect {}
impl MotionBlurEffect {
    pub const Apply_ADDRESS: usize = 0x1400C8E20;
    pub unsafe fn Apply(
        &mut self,
        ctx: *mut crate::graphics_engine::graphics_engine::HContext_t,
        pec: *mut crate::graphics_engine::post_effects::PostEffectContext,
        mgr: *mut crate::graphics_engine::post_effects::PostEffectsManager,
        input: u32,
        blur: f32,
        flag0: bool,
        flag1: bool,
    ) -> u32 {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *mut Self,
                ctx: *mut crate::graphics_engine::graphics_engine::HContext_t,
                pec: *mut crate::graphics_engine::post_effects::PostEffectContext,
                mgr: *mut crate::graphics_engine::post_effects::PostEffectsManager,
                input: u32,
                blur: f32,
                flag0: bool,
                flag1: bool,
            ) -> u32 = ::std::mem::transmute(Self::Apply_ADDRESS);
            f(self as *mut Self as _, ctx, pec, mgr, input, blur, flag0, flag1)
        }
    }
}
impl std::convert::AsRef<MotionBlurEffect> for MotionBlurEffect {
    fn as_ref(&self) -> &MotionBlurEffect {
        self
    }
}
impl std::convert::AsMut<MotionBlurEffect> for MotionBlurEffect {
    fn as_mut(&mut self) -> &mut MotionBlurEffect {
        self
    }
}
#[repr(C, align(8))]
/// The red damage vignette.
pub struct PlayerDamageEffect {
    _field_0: [u8; 64],
    /// The clamped damage strength uploaded as the fragment program's first constant; zero skips the
    /// draw.
    pub m_Strength: f32,
    /// The contrast scale uploaded as the fragment program's third constant; the shader applies it
    /// only when the contrast enable is set.
    pub m_Contrast: f32,
}
fn _PlayerDamageEffect_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0x48], PlayerDamageEffect>([0u8; 0x48]);
    }
    unreachable!()
}
impl PlayerDamageEffect {
    pub const Apply_ADDRESS: usize = 0x1400F76E0;
    /// Clamps [`PostEffectContext::m_DamageAmount`](crate::graphics_engine::post_effects::PostEffectContext::m_DamageAmount) to the unit range and stores it in
    /// [`m_Strength`](crate::graphics_engine::post_effects::PlayerDamageEffect::m_Strength). When the strength is zero, draws nothing and returns
    /// `input` unchanged. Otherwise
    /// uploads four fragment constants to the effect's full-screen draw -- the strength, the
    /// contrast enable, the contrast scale, and zero: the strength blends the scene towards
    /// greyscale, and when the contrast enable is set the contrast scale first stretches the luma
    /// about mid-grey, clamped to the unit range. The contrast enable is set, and the draw runs
    /// with no stencil test, when [`PostEffectContext::m_DamageContrast`](crate::graphics_engine::post_effects::PostEffectContext::m_DamageContrast) is set. Otherwise the
    /// contrast enable is clear, the draw tests stencil `NOT_EQUAL` against
    /// [`damage_effect_stencil_bit`](get_damage_effect_stencil_bit) with both the reference and read mask taking that bit and
    /// all stencil operations `KEEP`, and a second draw through the `2DTexSimple` pass-through
    /// program tests `EQUAL` against the same bit: the first overlays every pixel but those the
    /// masked dynamic pass marked, and the second copies the marked pixels back from the input.
    /// The stencil test is disabled again afterwards. Returns the next of the effect's two
    /// alternating render setups, `(input + 1) % 2`.
    pub unsafe fn Apply(
        &mut self,
        ctx: *mut crate::graphics_engine::graphics_engine::HContext_t,
        pec: *mut crate::graphics_engine::post_effects::PostEffectContext,
        mgr: *mut crate::graphics_engine::post_effects::PostEffectsManager,
        input: u32,
    ) -> u32 {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *mut Self,
                ctx: *mut crate::graphics_engine::graphics_engine::HContext_t,
                pec: *mut crate::graphics_engine::post_effects::PostEffectContext,
                mgr: *mut crate::graphics_engine::post_effects::PostEffectsManager,
                input: u32,
            ) -> u32 = ::std::mem::transmute(Self::Apply_ADDRESS);
            f(self as *mut Self as _, ctx, pec, mgr, input)
        }
    }
}
impl std::convert::AsRef<PlayerDamageEffect> for PlayerDamageEffect {
    fn as_ref(&self) -> &PlayerDamageEffect {
        self
    }
}
impl std::convert::AsMut<PlayerDamageEffect> for PlayerDamageEffect {
    fn as_mut(&mut self) -> &mut PlayerDamageEffect {
        self
    }
}
#[repr(C, align(8))]
pub struct PostEffectContext {
    pub m_RenderContext: *mut crate::graphics_engine::graphics_engine::RenderContext,
    _field_8: [u8; 48],
    /// The smoothed bright point of the exposure-weighted histogram, published alongside
    /// [`m_Exposure`](crate::graphics_engine::post_effects::PostEffectContext::m_Exposure) each post-effects block draw.
    pub m_HistogramBrightPointAfterExposure: f32,
    /// The applied auto-exposure multiplier. Published each post-effects block draw from the
    /// tone-mapping effect's smoothed exposure, and uploaded by [`DepthOfFieldEffect::Apply`](crate::graphics_engine::post_effects::DepthOfFieldEffect::Apply) as
    /// the composite's exposure fragment constant (c2.x).
    pub m_Exposure: f32,
    _field_40: [u8; 18],
    /// When the post-effects manager is disabled, selects the tonemap-only composite shader instead
    /// of the raw passthrough.
    pub m_TonemapWhenDisabled: bool,
    _field_53: [u8; 1],
    /// Selects the tone-mapping operator family for the composite shaders.
    pub m_ToneMappingTechnique: crate::graphics_engine::post_effects::ToneMappingTechnique,
    _field_58: [u8; 40],
    /// The share of the exposure that [`ToneMappingEffect::Update`](crate::graphics_engine::tone_mapping::ToneMappingEffect::Update) keeps each frame while its target is
    /// at or below it. The rest is taken from the target.
    pub m_ExposureSpeedDown: f32,
    /// The share of the exposure that [`ToneMappingEffect::Update`](crate::graphics_engine::tone_mapping::ToneMappingEffect::Update) keeps each frame while its target is
    /// above it.
    pub m_ExposureSpeedUp: f32,
    /// The lowest target the exposure takes.
    pub m_MinExposure: f32,
    /// The highest target the exposure takes.
    pub m_MaxExposure: f32,
    _field_90: [u8; 8],
    /// The highest scene brightness the exposure's histogram covers.
    pub m_MaxRawHdrRange: f32,
    /// The auto-exposure target numerator. [`ToneMappingEffect::Update`](crate::graphics_engine::tone_mapping::ToneMappingEffect::Update) sets the exposure target to
    /// this divided by the raw-brightness histogram mid-point.
    pub m_AutoExposureKey: f32,
    _field_a0: [u8; 36],
    /// The weight the composite adds the bloom with.
    pub m_BloomLighten: f32,
    /// The weight the composite adds the secondary bloom with everywhere, beside what
    /// [`m_BloomLensDirtAmount`](crate::graphics_engine::post_effects::PostEffectContext::m_BloomLensDirtAmount) adds.
    pub m_BloomSecondaryLighten: f32,
    /// The share of the brightest exposed scene above which it blooms. [`GlareEffect::Apply`](crate::graphics_engine::post_effects::GlareEffect::Apply)
    /// multiplies it by [`m_MaxRawHdrRange`](crate::graphics_engine::post_effects::PostEffectContext::m_MaxRawHdrRange) and
    /// [`m_HistogramBrightPointAfterExposure`](crate::graphics_engine::post_effects::PostEffectContext::m_HistogramBrightPointAfterExposure).
    pub m_BloomThreshold: f32,
    /// The power the bright pass raises what is above the threshold to.
    pub m_BloomContrast: f32,
    /// The weight the composite adds the secondary bloom with where the lens is dirty.
    pub m_BloomLensDirtAmount: f32,
    _field_d8: [u8; 104],
    /// The player's damage amount, which [`PlayerDamageEffect::Apply`](crate::graphics_engine::post_effects::PlayerDamageEffect::Apply) clamps to the unit range and
    /// uses as the blend from the scene towards its greyscale form.
    pub m_DamageAmount: f32,
    _field_144: [u8; 2],
    /// When set, [`PlayerDamageEffect::Apply`](crate::graphics_engine::post_effects::PlayerDamageEffect::Apply) applies its contrast form over every pixel and skips
    /// the stencil test that leaves the marked dynamic models untouched; clear, it draws the plain
    /// blend and stencils around those models.
    pub m_DamageContrast: bool,
    _field_147: [u8; 1],
}
fn _PostEffectContext_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0x148], PostEffectContext>([0u8; 0x148]);
    }
    unreachable!()
}
impl PostEffectContext {}
impl std::convert::AsRef<PostEffectContext> for PostEffectContext {
    fn as_ref(&self) -> &PostEffectContext {
        self
    }
}
impl std::convert::AsMut<PostEffectContext> for PostEffectContext {
    fn as_mut(&mut self) -> &mut PostEffectContext {
        self
    }
}
#[repr(C, align(8))]
pub struct PostEffectsManager {
    _field_0: [u8; 272],
    /// The anti-aliasing effect, which [`ApplySubsampleJitter`](crate::graphics_engine::post_effects::PostEffectsManager::ApplySubsampleJitter) forwards
    /// to.
    pub m_AntiAliasing: *mut crate::graphics_engine::post_effects::AntiAliasingEffect,
    _field_118: [u8; 80],
    /// The post-effect context of the world pass chain, whose
    /// [`m_DamageContrast`](crate::graphics_engine::post_effects::PostEffectContext::m_DamageContrast) selects the damage effect's
    /// contrast form.
    pub m_WorldContext: *mut crate::graphics_engine::post_effects::PostEffectContext,
    /// The post-effect context of the global-filter pass.
    pub m_GlobalContext: *mut crate::graphics_engine::post_effects::PostEffectContext,
    _field_178: [u8; 4],
    /// The smoothed near focus distance used by the bokeh depth-of-field focal parameters.
    pub m_NearFocusDistance: f32,
    /// The smoothed far focus distance used by the bokeh depth-of-field focal parameters.
    pub m_FarFocusDistance: f32,
    _field_184: [u8; 60],
    /// The smoothed near maximum depth of field: the near focal range is active only when this and
    /// [`m_NearFocusDistance`](crate::graphics_engine::post_effects::PostEffectsManager::m_NearFocusDistance) are both positive.
    pub m_NearMaxDof: f32,
    /// The smoothed far maximum depth of field: the far focal range is active only when this and
    /// [`m_FarFocusDistance`](crate::graphics_engine::post_effects::PostEffectsManager::m_FarFocusDistance) are both positive.
    pub m_FarMaxDof: f32,
    /// The smoothed near focus differential, which scales the near focal coefficients
    /// [`DOFUtil::GetFocalParams`](crate::graphics_engine::post_effects::GetFocalParams) builds.
    pub m_NearFocusDifferential: f32,
    /// The smoothed far focus differential, which scales the far focal coefficients
    /// [`DOFUtil::GetFocalParams`](crate::graphics_engine::post_effects::GetFocalParams) builds.
    pub m_FarFocusDifferential: f32,
    _field_1d0: [u8; 4],
    /// The smoothed heat-haze strength; a positive value makes [`IsBokehActive`](crate::graphics_engine::post_effects::PostEffectsManager::IsBokehActive)
    /// true even without a focal range.
    pub m_HeatHazeStrength: f32,
    _field_1d8: [u8; 54],
    /// Master enable for the post-effects chain. When clear, [`DepthOfFieldEffect::Apply`](crate::graphics_engine::post_effects::DepthOfFieldEffect::Apply) swaps the
    /// full composite (exposure, grading, depth of field) for the tonemap-only or passthrough
    /// shader, and the manager skips the sun halo, fade, and global-pass enqueue.
    pub m_Enabled: bool,
    _field_20f: [u8; 1],
    /// One of the three bokeh enable flags [`IsBokehActive`](crate::graphics_engine::post_effects::PostEffectsManager::IsBokehActive) ORs; cleared at
    /// creation, and its writer is unverified.
    pub m_EnableBokeh: bool,
    /// One of the three bokeh enable flags: set by
    /// [`EnableBokehWhenForceLowQualityVisuals`](crate::graphics_engine::post_effects::PostEffectsManager::EnableBokehWhenForceLowQualityVisuals) from
    /// the sequence effect's start and deactivation.
    pub m_BokehWhenForceLowQualityVisuals: bool,
    /// One of the three bokeh enable flags: set by
    /// [`EnableBokehWhenForceLowQualityVisuals_UIManagerVersion`](crate::graphics_engine::post_effects::PostEffectsManager::EnableBokehWhenForceLowQualityVisuals_UIManagerVersion)
    /// from [`UIManager::UpdatePostEffects`](crate::ui::ui_manager::UIManager::UpdatePostEffects) while the
    /// UI's post-effect weight is positive (the pause and map backdrop blur).
    pub m_BokehFromUi: bool,
    _field_213: [u8; 109],
    /// The sRGB views of the post chain's full-screen temporary textures, one per ring slot.
    pub m_FullscreenSrgbTempTexture: [*mut crate::graphics_engine::graphics_engine::HTexture_t; 3],
    /// The linear views of the post chain's full-screen temporary textures, one per ring slot: the
    /// slot-indexed results the effects hand along the chain.
    pub m_FullscreenLinearTempTexture: [*mut crate::graphics_engine::graphics_engine::HTexture_t; 3],
    _field_2b0: [u8; 96],
    /// The high-precision composite velocity texture SMAA's temporal blend reads.
    pub m_HighPrecisionCompositeVelocityTexture: *mut crate::graphics_engine::graphics_engine::HTexture_t,
    _field_318: [u8; 384],
    /// The render setup the chain's final copy draws into.
    pub m_TargetRenderSetup: *mut crate::graphics_engine::graphics_engine::HRenderSetup_t,
}
fn _PostEffectsManager_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0x4A0], PostEffectsManager>([0u8; 0x4A0]);
    }
    unreachable!()
}
impl PostEffectsManager {
    pub const IsUnderWater_ADDRESS: usize = 0x1400F9CE0;
    /// Whether the render camera
    /// ([`m_RenderCameraPosition`](crate::graphics_engine::graphics_engine::RenderContext::m_RenderCameraPosition)) is
    /// under water, which `CRenderPass::SetupRenderContext` stores in
    /// [`m_CameraUnderwater`](crate::graphics_engine::graphics_engine::RenderContextFlags::m_CameraUnderwater) for
    /// every pass. It compares the camera with the manager's sea level parameter, which the environment
    /// blends to the height of the calm open sea, so neither the waves nor the water boxes count.
    pub unsafe fn IsUnderWater(
        &self,
        rc: *const crate::graphics_engine::graphics_engine::RenderContext,
    ) -> bool {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *const Self,
                rc: *const crate::graphics_engine::graphics_engine::RenderContext,
            ) -> bool = ::std::mem::transmute(Self::IsUnderWater_ADDRESS);
            f(self as *const Self as _, rc)
        }
    }
    pub const ApplyWorldFilters_ADDRESS: usize = 0x14014BFE0;
    /// Enqueues the world post-effect block, then steps the world fade accumulator
    /// ([`ApplyWorldFadeFilter`](crate::graphics_engine::post_effects::PostEffectsManager::ApplyWorldFadeFilter)). `dt` flows only into
    /// that accumulator; the texture arguments are the scene inputs.
    pub unsafe fn ApplyWorldFilters(
        &mut self,
        dt: f32,
        setup: *mut crate::graphics_engine::graphics_engine::HRenderSetup_t,
        a4: *mut crate::graphics_engine::graphics_engine::HTexture_t,
        a5: *mut crate::graphics_engine::graphics_engine::HTexture_t,
        a6: *mut crate::graphics_engine::graphics_engine::HTexture_t,
        a7: *mut crate::graphics_engine::graphics_engine::HTexture_t,
        a8: *mut crate::graphics_engine::graphics_engine::HTexture_t,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *mut Self,
                dt: f32,
                setup: *mut crate::graphics_engine::graphics_engine::HRenderSetup_t,
                a4: *mut crate::graphics_engine::graphics_engine::HTexture_t,
                a5: *mut crate::graphics_engine::graphics_engine::HTexture_t,
                a6: *mut crate::graphics_engine::graphics_engine::HTexture_t,
                a7: *mut crate::graphics_engine::graphics_engine::HTexture_t,
                a8: *mut crate::graphics_engine::graphics_engine::HTexture_t,
            ) = ::std::mem::transmute(Self::ApplyWorldFilters_ADDRESS);
            f(self as *mut Self as _, dt, setup, a4, a5, a6, a7, a8)
        }
    }
    pub const ApplyGlobalFilters_ADDRESS: usize = 0x14014C0C0;
    /// Enqueues the global post-effect block and advances its `dt`-driven accumulators: the screen
    /// fade alpha and the sun-direction / heat-haze accumulator.
    pub unsafe fn ApplyGlobalFilters(
        &mut self,
        dt: f32,
        ctx: *mut crate::graphics_engine::graphics_engine::HContext_t,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *mut Self,
                dt: f32,
                ctx: *mut crate::graphics_engine::graphics_engine::HContext_t,
            ) = ::std::mem::transmute(Self::ApplyGlobalFilters_ADDRESS);
            f(self as *mut Self as _, dt, ctx)
        }
    }
    pub const ApplyWorldFadeFilter_ADDRESS: usize = 0x1400F9BD0;
    /// Steps the world fade accumulator.
    pub unsafe fn ApplyWorldFadeFilter(&mut self, dt: f32) {
        unsafe {
            let f: unsafe extern "system" fn(this: *mut Self, dt: f32) = ::std::mem::transmute(
                Self::ApplyWorldFadeFilter_ADDRESS,
            );
            f(self as *mut Self as _, dt)
        }
    }
    pub const IsBokehActive_ADDRESS: usize = 0x1400A0270;
    /// Whether the bokeh depth-of-field path is active, selecting the downscale plus bokeh blur over
    /// the plain [`BlurEffect`](crate::graphics_engine::post_effects::BlurEffect). Holds while the chain is enabled
    /// ([`m_Enabled`](crate::graphics_engine::post_effects::PostEffectsManager::m_Enabled)), at least one of the three bokeh enable flags is set
    /// ([`m_EnableBokeh`](crate::graphics_engine::post_effects::PostEffectsManager::m_EnableBokeh),
    /// [`m_BokehWhenForceLowQualityVisuals`](crate::graphics_engine::post_effects::PostEffectsManager::m_BokehWhenForceLowQualityVisuals), or
    /// [`m_BokehFromUi`](crate::graphics_engine::post_effects::PostEffectsManager::m_BokehFromUi)), and either a focal range is active (a positive
    /// focus distance with its maximum depth of field positive) or the heat haze strength is
    /// positive.
    pub unsafe fn IsBokehActive(&self) -> bool {
        unsafe {
            let f: unsafe extern "system" fn(this: *const Self) -> bool = ::std::mem::transmute(
                Self::IsBokehActive_ADDRESS,
            );
            f(self as *const Self as _)
        }
    }
    pub const SetParameter_ADDRESS: usize = 0x1400F9D00;
    /// Stores a post-effect parameter request: when `threshold` exceeds the current threshold for
    /// parameter `parameter`, stores `value` and the new threshold. Applies to the manager's
    /// parameter table, which [`UpdateParameterRequests`](crate::graphics_engine::post_effects::PostEffectsManager::UpdateParameterRequests) smooths
    /// into the active values each frame.
    pub unsafe fn SetParameter(&mut self, parameter: i32, value: f32, threshold: f32) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *mut Self,
                parameter: i32,
                value: f32,
                threshold: f32,
            ) = ::std::mem::transmute(Self::SetParameter_ADDRESS);
            f(self as *mut Self as _, parameter, value, threshold)
        }
    }
    pub const UpdateParameterRequests_ADDRESS: usize = 0x1400FA180;
    /// Smooths the pending parameter requests into the manager's active parameter values and
    /// resets the request thresholds.
    pub unsafe fn UpdateParameterRequests(&mut self) {
        unsafe {
            let f: unsafe extern "system" fn(this: *mut Self) = ::std::mem::transmute(
                Self::UpdateParameterRequests_ADDRESS,
            );
            f(self as *mut Self as _)
        }
    }
    pub const SetEnabled_ADDRESS: usize = 0x1400F9B20;
    /// Sets the chain's master enable ([`m_Enabled`](crate::graphics_engine::post_effects::PostEffectsManager::m_Enabled)).
    pub unsafe fn SetEnabled(&mut self, enabled: bool) {
        unsafe {
            let f: unsafe extern "system" fn(this: *mut Self, enabled: bool) = ::std::mem::transmute(
                Self::SetEnabled_ADDRESS,
            );
            f(self as *mut Self as _, enabled)
        }
    }
    pub const EnableBokehWhenForceLowQualityVisuals_ADDRESS: usize = 0x1400FA120;
    /// Sets [`m_BokehWhenForceLowQualityVisuals`](crate::graphics_engine::post_effects::PostEffectsManager::m_BokehWhenForceLowQualityVisuals).
    pub unsafe fn EnableBokehWhenForceLowQualityVisuals(&mut self, enabled: bool) {
        unsafe {
            let f: unsafe extern "system" fn(this: *mut Self, enabled: bool) = ::std::mem::transmute(
                Self::EnableBokehWhenForceLowQualityVisuals_ADDRESS,
            );
            f(self as *mut Self as _, enabled)
        }
    }
    pub const EnableBokehWhenForceLowQualityVisuals_UIManagerVersion_ADDRESS: usize = 0x1400FA130;
    /// Sets [`m_BokehFromUi`](crate::graphics_engine::post_effects::PostEffectsManager::m_BokehFromUi).
    pub unsafe fn EnableBokehWhenForceLowQualityVisuals_UIManagerVersion(
        &mut self,
        enabled: bool,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(this: *mut Self, enabled: bool) = ::std::mem::transmute(
                Self::EnableBokehWhenForceLowQualityVisuals_UIManagerVersion_ADDRESS,
            );
            f(self as *mut Self as _, enabled)
        }
    }
    pub const IsMotionBlurActive_ADDRESS: usize = 0x1400FA3E0;
    /// Whether motion blur is active.
    pub unsafe fn IsMotionBlurActive(&self) -> bool {
        unsafe {
            let f: unsafe extern "system" fn(this: *const Self) -> bool = ::std::mem::transmute(
                Self::IsMotionBlurActive_ADDRESS,
            );
            f(self as *const Self as _)
        }
    }
    pub const ApplySubsampleJitter_ADDRESS: usize = 0x1400FA050;
    /// Post-multiplies the temporal sub-pixel jitter onto `proj`. Effective only when the resolve mode
    /// is [`AAMode::AA_SMAA_T2X`](crate::graphics_engine::post_effects::AAMode::AA_SMAA_T2X).
    pub unsafe fn ApplySubsampleJitter(
        &self,
        proj: *mut crate::types::math::Matrix4,
        width: i32,
        height: i32,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *const Self,
                proj: *mut crate::types::math::Matrix4,
                width: i32,
                height: i32,
            ) = ::std::mem::transmute(Self::ApplySubsampleJitter_ADDRESS);
            f(self as *const Self as _, proj, width, height)
        }
    }
}
impl PostEffectsManager {
    /// The number of full-screen temporary textures in the post chain's slot ring
    /// (`s_FullscreenTempTextureCount`); effects advance the slot as
    /// `(slot + 1) % FULLSCREEN_TEMP_TEXTURE_COUNT`.
    pub const FULLSCREEN_TEMP_TEXTURE_COUNT: u32 = 3;
    /// The slot-base the slot-returning effects' result textures live at in the manager's texture
    /// array: a stage's current result is `CTX[slot + RESULT_TEXTURE_SLOT_BASE]` (an entry of
    /// [`m_FullscreenLinearTempTexture`](crate::graphics_engine::post_effects::PostEffectsManager::m_FullscreenLinearTempTexture)), where `CTX` is the
    /// manager argument the post block passes to the effect chain and `slot` is the effect's declared
    /// slot index.
    pub const RESULT_TEXTURE_SLOT_BASE: u64 = 83;
    /// The qword index of [`m_FullscreenSrgbTempTexture`](crate::graphics_engine::post_effects::PostEffectsManager::m_FullscreenSrgbTempTexture) in the
    /// manager: the sRGB view of the slot's result is `CTX[slot + SRGB_RESULT_TEXTURE_SLOT_BASE]`.
    /// SMAA's edge detection and
    /// final blend read the current slot through it.
    pub const SRGB_RESULT_TEXTURE_SLOT_BASE: u64 = 80;
}
impl std::convert::AsRef<PostEffectsManager> for PostEffectsManager {
    fn as_ref(&self) -> &PostEffectsManager {
        self
    }
}
impl std::convert::AsMut<PostEffectsManager> for PostEffectsManager {
    fn as_mut(&mut self) -> &mut PostEffectsManager {
        self
    }
}
#[repr(C, align(8))]
/// The render block for the post-effects pass. Its [`Draw`](crate::graphics_engine::post_effects::RenderBlockPostEffects::Draw) runs the
/// HDR post chain in order: histogram generation, sun-halo pre-apply, blur (bokeh or plain), glare,
/// depth of field, motion blur, the HDR-to-LDR tonemap, the player-damage vignette, anti-aliasing,
/// sun halo, and the final fade.
///
/// It threads a single result-texture slot index through the slot-returning effects
/// ([`DepthOfFieldEffect`](crate::graphics_engine::post_effects::DepthOfFieldEffect), [`MotionBlurEffect`](crate::graphics_engine::post_effects::MotionBlurEffect), [`PlayerDamageEffect`](crate::graphics_engine::post_effects::PlayerDamageEffect), [`AntiAliasingEffect`](crate::graphics_engine::post_effects::AntiAliasingEffect)),
/// moving between the
/// [`FULLSCREEN_TEMP_TEXTURE_COUNT`](crate::graphics_engine::post_effects::PostEffectsManager::FULLSCREEN_TEMP_TEXTURE_COUNT) full-screen
/// temporary textures.
pub struct RenderBlockPostEffects {}
impl RenderBlockPostEffects {
    pub const Draw_ADDRESS: usize = 0x14016A260;
    pub unsafe fn Draw(
        &mut self,
        ctx: *mut crate::graphics_engine::graphics_engine::RenderContext,
        info: *const crate::graphics_engine::render_block::RBIInfo,
    ) -> u64 {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *mut Self,
                ctx: *mut crate::graphics_engine::graphics_engine::RenderContext,
                info: *const crate::graphics_engine::render_block::RBIInfo,
            ) -> u64 = ::std::mem::transmute(Self::Draw_ADDRESS);
            f(self as *mut Self as _, ctx, info)
        }
    }
}
impl std::convert::AsRef<RenderBlockPostEffects> for RenderBlockPostEffects {
    fn as_ref(&self) -> &RenderBlockPostEffects {
        self
    }
}
impl std::convert::AsMut<RenderBlockPostEffects> for RenderBlockPostEffects {
    fn as_mut(&mut self) -> &mut RenderBlockPostEffects {
        self
    }
}
#[repr(C, align(8))]
/// The sun halo. [`PreApply`](crate::graphics_engine::post_effects::SunHaloEffect::PreApply) prepares it and sets the ready flag;
/// [`Apply`](crate::graphics_engine::post_effects::SunHaloEffect::Apply) composites it. The post block calls both when
/// [`PostEffectsManager`](crate::graphics_engine::post_effects::PostEffectsManager) has the effect, but nothing ever makes it, so the game draws no halo.
pub struct SunHaloEffect {
    _field_0: [u8; 276],
    /// The ready flag: [`PreApply`](crate::graphics_engine::post_effects::SunHaloEffect::PreApply) sets it when the halo is prepared, and
    /// [`Apply`](crate::graphics_engine::post_effects::SunHaloEffect::Apply) early-outs when it is clear.
    pub m_Ready: bool,
    _field_115: [u8; 3],
}
fn _SunHaloEffect_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0x118], SunHaloEffect>([0u8; 0x118]);
    }
    unreachable!()
}
impl SunHaloEffect {
    pub const PreApply_ADDRESS: usize = 0x140118450;
    pub unsafe fn PreApply(
        &mut self,
        ctx: *mut crate::graphics_engine::graphics_engine::HContext_t,
        a3: *mut ::std::ffi::c_void,
        mgr: *mut crate::graphics_engine::post_effects::PostEffectsManager,
    ) -> u64 {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *mut Self,
                ctx: *mut crate::graphics_engine::graphics_engine::HContext_t,
                a3: *mut ::std::ffi::c_void,
                mgr: *mut crate::graphics_engine::post_effects::PostEffectsManager,
            ) -> u64 = ::std::mem::transmute(Self::PreApply_ADDRESS);
            f(self as *mut Self as _, ctx, a3, mgr)
        }
    }
    pub const Apply_ADDRESS: usize = 0x1400F8030;
    pub unsafe fn Apply(
        &mut self,
        ctx: *mut crate::graphics_engine::graphics_engine::HContext_t,
    ) -> u64 {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *mut Self,
                ctx: *mut crate::graphics_engine::graphics_engine::HContext_t,
            ) -> u64 = ::std::mem::transmute(Self::Apply_ADDRESS);
            f(self as *mut Self as _, ctx)
        }
    }
}
impl std::convert::AsRef<SunHaloEffect> for SunHaloEffect {
    fn as_ref(&self) -> &SunHaloEffect {
        self
    }
}
impl std::convert::AsMut<SunHaloEffect> for SunHaloEffect {
    fn as_mut(&mut self) -> &mut SunHaloEffect {
        self
    }
}
#[repr(i32)]
#[derive(PartialEq, Eq, PartialOrd, Ord, Debug, Copy, Clone)]
/// The tone-mapping operator applied by the HDR-to-LDR composite in
/// [`DepthOfFieldEffect::Apply`](crate::graphics_engine::post_effects::DepthOfFieldEffect::Apply).
pub enum ToneMappingTechnique {
    Reinhard = 0isize as _,
    U2Filmic = 1isize as _,
    Photographic = 2isize as _,
}
fn _ToneMappingTechnique_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0x4], ToneMappingTechnique>([0u8; 0x4]);
    }
    unreachable!()
}
/// The stencil bit [`PlayerDamageEffect::Apply`](crate::graphics_engine::post_effects::PlayerDamageEffect::Apply) compares against: its reference and read mask
/// are this bit (`g_PlayerDamageStencilBit`, statically initialised in the module image).
pub unsafe fn get_damage_effect_stencil_bit() -> &'static mut u8 {
    unsafe { &mut *(0x142D3BB50 as *mut u8) }
}
/// The stencil bits SMAA's edge detection writes and its blend pass tests (`g_EdgeStencilBitMask`,
/// statically initialised in the module image).
pub unsafe fn get_edge_stencil_bit_mask() -> &'static mut u8 {
    unsafe { &mut *(0x142D3A6FE as *mut u8) }
}
/// Whether SMAA's edge-detection pass marks detected edges in the stencil buffer
/// (`g_EnableEdgeStencil`, default set), so the blend pass runs only where the stencil matches.
pub unsafe fn get_edge_stencil_enabled() -> &'static mut bool {
    unsafe { &mut *(0x142D3A6F3 as *mut bool) }
}
/// The scale applied to [`jittered_samples`](get_jittered_samples) (`g_JitterScaleFactor`).
pub unsafe fn get_jitter_scale_factor() -> &'static mut f32 {
    unsafe { &mut *(0x142D3A708 as *mut f32) }
}
/// The temporal anti-aliasing (SMAA T2X) sub-pixel jitter offsets in pixels, indexed by
/// `[m_FrameIndex & 1][axis]` (`g_JitteredSamples`). [`AntiAliasingEffect::ApplySubsampleJitter`](crate::graphics_engine::post_effects::AntiAliasingEffect::ApplySubsampleJitter)
/// scales them by [`jitter_scale_factor`](get_jitter_scale_factor) and divides by the target size.
pub unsafe fn get_jittered_samples() -> &'static mut [[f32; 2]; 2] {
    unsafe { &mut *(0x142305360 as *mut [[f32; 2]; 2]) }
}
pub const GetViewProjInverse_ADDRESS: usize = 0x1400C77E0;
/// Builds the depth-of-field chain's clip-to-world basis into `out`, which is also returned.
///
/// It rebuilds the clip-to-view inverse from the post-effect render context's vertical field of view,
/// aspect ratio, and far/near planes via [`Matrix4::PerspectiveFovInverse`](crate::types::math::Matrix4), then
/// multiplies that by the context's camera transform with the translation row replaced by
/// `(0, 0, 0, 1)`, so the result maps clip space to a camera-relative world direction. Being rebuilt
/// from a field of view and an aspect ratio, it can only describe a symmetric frustum, whatever
/// projection the context actually carries.
///
/// Its one caller is [`DownScale2x2PackFocus::Apply`](crate::graphics_engine::post_effects::DownScale2x2PackFocus::Apply), which uploads the result as vertex constants
/// 1..4 of the packing draw that ends the bokeh downscale prepass.
pub unsafe fn GetViewProjInverse(
    out: *mut crate::types::math::Matrix4,
    ctx: *mut crate::graphics_engine::post_effects::PostEffectContext,
) -> *mut crate::types::math::Matrix4 {
    unsafe {
        let f: unsafe extern "system" fn(
            out: *mut crate::types::math::Matrix4,
            ctx: *mut crate::graphics_engine::post_effects::PostEffectContext,
        ) -> *mut crate::types::math::Matrix4 = ::std::mem::transmute(
            GetViewProjInverse_ADDRESS,
        );
        f(out, ctx)
    }
}
pub const GetFocalParams_ADDRESS: usize = 0x1400A7B70;
/// Builds the bokeh depth-of-field's four focal coefficients into `out`, which is also returned,
/// from the manager's smoothed focus distances, maximum depths of field, and focus differentials.
/// A side with a non-positive focus distance leaves its coefficient pair zero; a positive distance
/// clamps its differential to a minimum and its reciprocal becomes the pair's scale.
pub unsafe fn GetFocalParams(
    out: *mut crate::types::math::Vector4,
    mgr: *mut crate::graphics_engine::post_effects::PostEffectsManager,
) -> *mut crate::types::math::Vector4 {
    unsafe {
        let f: unsafe extern "system" fn(
            out: *mut crate::types::math::Vector4,
            mgr: *mut crate::graphics_engine::post_effects::PostEffectsManager,
        ) -> *mut crate::types::math::Vector4 = ::std::mem::transmute(
            GetFocalParams_ADDRESS,
        );
        f(out, mgr)
    }
}
