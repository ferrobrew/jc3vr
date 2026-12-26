#![cfg_attr(any(), rustfmt::skip)]
#[repr(C, align(8))]
/// The terrain detail render block *type* (`NGraphicsEngine::CTerrainRenderBlockDetail::CDetailRBType`).
pub struct DetailRBType {}
impl DetailRBType {
    pub const Setup_ADDRESS: usize = 0x140349C40;
    /// The type-level per-pass setup (the `IRenderBlockType::Setup` override).
    pub unsafe fn Setup(
        &self,
        render_context: *mut crate::graphics_engine::graphics_engine::RenderContext,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *const Self,
                render_context: *mut crate::graphics_engine::graphics_engine::RenderContext,
            ) = ::std::mem::transmute(Self::Setup_ADDRESS);
            f(self as *const Self as _, render_context)
        }
    }
}
impl std::convert::AsRef<DetailRBType> for DetailRBType {
    fn as_ref(&self) -> &DetailRBType {
        self
    }
}
impl std::convert::AsMut<DetailRBType> for DetailRBType {
    fn as_mut(&mut self) -> &mut DetailRBType {
        self
    }
}
#[derive(Copy, Clone)]
#[repr(C, align(4))]
/// A 3x4 skinning-palette bone matrix. The layout differs per render block (empirically, by the
/// block's vertex format/shader variant): some blocks store four 3-float columns with the
/// translation in the final three floats, others three 4-float rows with the translation in each
/// row's fourth element. The 3x3 rotation is orthonormal only under the correct reading. The skinning palette is an array of these, one per skeleton
/// bone, built per frame by
/// [`PoseProducer::MakeSkinningPalette`](crate::animation::pose_producer::PoseProducer::MakeSkinningPalette).
pub struct Matrix3x4 {
    pub m: [f32; 12],
}
fn _Matrix3x4_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0x30], Matrix3x4>([0u8; 0x30]);
    }
    unreachable!()
}
impl Matrix3x4 {}
impl std::convert::AsRef<Matrix3x4> for Matrix3x4 {
    fn as_ref(&self) -> &Matrix3x4 {
        self
    }
}
impl std::convert::AsMut<Matrix3x4> for Matrix3x4 {
    fn as_mut(&mut self) -> &mut Matrix3x4 {
        self
    }
}
#[repr(C, align(8))]
/// The WaveWorks water render block (`NGraphicsEngine::CNvWaterHighEndRenderBlock`): the ocean
/// surface at the higher water-quality settings, simulated and tessellated through NVIDIA WaveWorks
/// (`gfsdk_waveworks.win64.dll`) rather than through the engine's own patch grid.
///
/// Its block type registers itself as `"NvWaterHighEnd"` and owns the whole `NvWater*` shader family
/// — `NvWaterShader_lod0[_tess]`, `NvWaterShader_lod1[_tess]`, `NvWaterBelow`,
/// `NvWaterBelowShader_lod1`, `NvWaterLake`, and `NvWaterBox[_tess]` — selecting among them per draw
/// from the tessellation cvar and the block's above/below-surface flag. It also owns the two
/// constant buffers those permutations read: a 10-register buffer bound to **vertex and domain slot
/// 1** and a 15-register buffer bound to **fragment slot 1**.
pub struct NvWaterHighEndRenderBlock {
    _field_0: [u8; 389],
    /// When set, [`Draw`](crate::graphics_engine::render_block::NvWaterHighEndRenderBlock::Draw) skips the ocean simulation step
    /// ([`WaveWorksSimulationStep`](crate::graphics_engine::render_block::WaveWorksSimulationStep)) and `UpdateSimulation` stops
    /// advancing [`m_RenderTime`](crate::graphics_engine::render_block::NvWaterHighEndRenderBlock::m_RenderTime), freezing the simulated sea state. Driven by
    /// the camera's altitude above the water.
    pub m_AltitudeSimulationPause: bool,
    _field_186: [u8; 30],
    /// Whether the camera is below the ocean surface. [`Draw`](crate::graphics_engine::render_block::NvWaterHighEndRenderBlock::Draw) selects the below-water
    /// vertex/fragment permutations when set, and [`Setup`](crate::graphics_engine::render_block::NvWaterHighEndRenderBlock::Setup) stages the underwater
    /// tweak set (specular, transparency depth, refraction disturbance) instead of the above-water
    /// one. The surface is drawn without culling
    /// ([`SetCullFace`](crate::graphics_engine::draw::SetCullFace)), so the one choice holds for both of its sides.
    /// [`Setup`](crate::graphics_engine::render_block::NvWaterHighEndRenderBlock::Setup) decides it once a frame, in
    /// [`PRE_RP_WATER_CS_PRE`](crate::graphics_engine::render_engine::RenderPassId::PRE_RP_WATER_CS_PRE), from the height of
    /// the water and of its waves at the render camera.
    pub m_UnderWater: bool,
    _field_1a5: [u8; 15723],
    /// The ocean simulation clock in seconds, advanced once per game frame by `UpdateSimulation`
    /// (`m_deltaTime * m_TimeScale` per step, skipped while
    /// [`m_AltitudeSimulationPause`](crate::graphics_engine::render_block::NvWaterHighEndRenderBlock::m_AltitudeSimulationPause) is set). [`Draw`](crate::graphics_engine::render_block::NvWaterHighEndRenderBlock::Draw)
    /// hands it to the simulation step as the simulation time, and [`Setup`](crate::graphics_engine::render_block::NvWaterHighEndRenderBlock::Setup) bakes it
    /// into the vertex/domain constants as the shader time.
    pub m_RenderTime: f64,
}
fn _NvWaterHighEndRenderBlock_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0x3F18], NvWaterHighEndRenderBlock>([0u8; 0x3F18]);
    }
    unreachable!()
}
impl NvWaterHighEndRenderBlock {
    pub const Setup_ADDRESS: usize = 0x140365040;
    /// Bakes the per-view WaveWorks matrices and stages both of the block type's constant buffers.
    ///
    /// The block keeps three 4x4 matrices of its own, all rebuilt here from the render context:
    /// - the WaveWorks **view** matrix, `Y/Z-swap · `[`RenderContext::m_View`](crate::graphics_engine::graphics_engine::RenderContext::m_View)
    ///   (WaveWorks works in a Z-up frame, the engine in a Y-up one);
    /// - the WaveWorks **projection** matrix, a verbatim copy of
    ///   [`RenderContext::m_ProjectionF`](crate::graphics_engine::graphics_engine::RenderContext::m_ProjectionF);
    /// - their product, the `g_ModelViewProjectionMatrix` the `NvWater*` vertex and domain shaders
    ///   write clip position from.
    ///
    /// It then maps the vertex/domain constant buffer write-discard and writes that product into
    /// **registers 0..3**, followed by the top-down-camera offset/scale, wind direction, character
    /// world position, time, and Gerstner tuning through byte offset 148; and maps the fragment
    /// constant buffer, writing the WaveWorks view matrix into its registers 0..3 followed by the
    /// water colour, scattering, fog, and foam tuning. Neither buffer is written anywhere else, and
    /// [`Draw`](crate::graphics_engine::render_block::NvWaterHighEndRenderBlock::Draw) restages nothing — it hands the same two block-held matrices straight to
    /// WaveWorks — so the whole family's view depends solely on the render context this call read.
    ///
    /// The body is selected by [`RenderContext::m_ActiveRenderPass`](crate::graphics_engine::graphics_engine::RenderContext::m_ActiveRenderPass):
    /// [`PRE_RP_WATER_CS_PRE`](crate::graphics_engine::render_engine::RenderPassId::PRE_RP_WATER_CS_PRE) only refreshes the block's cached camera info,
    /// [`PRE_RP_WATER_WAKES_PRE`](crate::graphics_engine::render_engine::RenderPassId::PRE_RP_WATER_WAKES_PRE) and
    /// [`PRE_RP_WATER_FOAM_PRE`](crate::graphics_engine::render_engine::RenderPassId::PRE_RP_WATER_FOAM_PRE) only set the blend state and the wake/foam viewport
    /// offsets, and every other pass takes the matrix-and-constant-buffer path described above.
    ///
    /// `sort_id` and `previous_sort_id` come from the draw-list walk in
    /// [`RenderPass::DoDraw`](crate::graphics_engine::render_pass::RenderPass): the element's sort id, and
    /// `~0` on a block-type change. This override reads neither.
    pub unsafe fn Setup(
        &self,
        rc: *mut crate::graphics_engine::graphics_engine::RenderContext,
        sort_id: u64,
        previous_sort_id: u64,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *const Self,
                rc: *mut crate::graphics_engine::graphics_engine::RenderContext,
                sort_id: u64,
                previous_sort_id: u64,
            ) = ::std::mem::transmute(Self::Setup_ADDRESS);
            f(self as *const Self as _, rc, sort_id, previous_sort_id)
        }
    }
    pub const Draw_ADDRESS: usize = 0x14037AE00;
    /// Draws the WaveWorks ocean: the simulation step, the quadtree surface, the water-box surfaces,
    /// and the far LOD skirt.
    ///
    /// On the same three-way pass split as [`Setup`](crate::graphics_engine::render_block::NvWaterHighEndRenderBlock::Setup), [`PRE_RP_WATER_CS_PRE`](crate::graphics_engine::render_engine::RenderPassId::PRE_RP_WATER_CS_PRE)
    /// runs the compute foam sub-pass and [`PRE_RP_WATER_FOAM_PRE`](crate::graphics_engine::render_engine::RenderPassId::PRE_RP_WATER_FOAM_PRE)
    /// the painted foam; every other pass takes
    /// the main body, which in order: advances the ocean simulation
    /// ([`WaveWorksSimulationStep`](crate::graphics_engine::render_block::WaveWorksSimulationStep)) unless the block's
    /// simulation-suppressed flag is set; binds the render context's render setup, the `NvWater*`
    /// program permutation for the current tessellation and above/below-surface state, and the water
    /// depth/stencil state; calls `GFSDK_WaveWorks_Simulation_SetRenderStateD3D11` and
    /// `GFSDK_WaveWorks_Quadtree_DrawD3D11` on the raw `ID3D11DeviceContext`, passing the two matrices
    /// [`Setup`](crate::graphics_engine::render_block::NvWaterHighEndRenderBlock::Setup) baked as the view and projection the quadtree culls and picks LODs
    /// against; draws the registered water-box surfaces through `NWater::DrawWaterBoxSurface`; and
    /// restores the D3D state WaveWorks changed with `GFSDK_WaveWorks_Savestate_RestoreD3D11`. If the
    /// block's far-LOD flag is set it then draws the far skirt quad as a plain [`DrawIndexed`](crate::graphics_engine::draw::DrawIndexed).
    ///
    /// The save and the restore of the WaveWorks savestate both happen inside this call, so no D3D
    /// state it captures outlives the call. With tessellation on
    /// ([`m_TessellationOptions`](crate::graphics_engine::render_block::NvWaterHighEndRenderBlockType::m_TessellationOptions)) the call ends with
    /// [`ResetContext`](crate::graphics_engine::draw::ResetContext) and binds the render setup again, so whatever
    /// was bound for the whole pass is gone after it.
    pub unsafe fn Draw(
        &self,
        rc: *mut crate::graphics_engine::graphics_engine::RenderContext,
        info: *const crate::graphics_engine::render_block::RBIInfo,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *const Self,
                rc: *mut crate::graphics_engine::graphics_engine::RenderContext,
                info: *const crate::graphics_engine::render_block::RBIInfo,
            ) = ::std::mem::transmute(Self::Draw_ADDRESS);
            f(self as *const Self as _, rc, info)
        }
    }
}
impl std::convert::AsRef<NvWaterHighEndRenderBlock> for NvWaterHighEndRenderBlock {
    fn as_ref(&self) -> &NvWaterHighEndRenderBlock {
        self
    }
}
impl std::convert::AsMut<NvWaterHighEndRenderBlock> for NvWaterHighEndRenderBlock {
    fn as_mut(&mut self) -> &mut NvWaterHighEndRenderBlock {
        self
    }
}
#[repr(C, align(8))]
/// The WaveWorks water render block *type*
/// (`CNvWaterHighEndRenderBlock::CNvWaterHighEndRenderBlockType` singleton): the shared state
/// behind every [`NvWaterHighEndRenderBlock`](crate::graphics_engine::render_block::NvWaterHighEndRenderBlock) draw — the `NvWater*` shader family, the two shared
/// constant buffers, and the shared water textures
/// [`Setup`](crate::graphics_engine::render_block::NvWaterHighEndRenderBlock::Setup)/[`Draw`](crate::graphics_engine::render_block::NvWaterHighEndRenderBlock::Draw) bind.
pub struct NvWaterHighEndRenderBlockType {
    _field_0: [u8; 36],
    /// The tessellation option. It selects between the tessellated and untessellated shader
    /// permutations, and indexes the vertex-shader pair the draw binds.
    pub m_TessellationOptions: crate::graphics_engine::render_block::TessellationOptions,
    _field_28: [u8; 320],
    /// The top-down water modulation texture, bound on vertex (or domain, when tessellating)
    /// slot 0 by [`Draw`](crate::graphics_engine::render_block::NvWaterHighEndRenderBlock::Draw).
    pub m_WaterModTexture: *mut crate::graphics_engine::texture::Texture,
    /// The foam detail texture, bound on fragment slot 5 by
    /// [`Setup`](crate::graphics_engine::render_block::NvWaterHighEndRenderBlock::Setup).
    pub m_FoamTexture: *mut crate::graphics_engine::texture::Texture,
    /// The water normal-detail (bump) texture, bound on fragment slot 4 by
    /// [`Setup`](crate::graphics_engine::render_block::NvWaterHighEndRenderBlock::Setup).
    pub m_WaterBumpTexture: *mut crate::graphics_engine::texture::Texture,
    /// The distant (backdrop) planar reflection texture. When
    /// `CWaterPatchManager::m_EnableScreenSpaceWaterReflection` is set,
    /// [`Draw`](crate::graphics_engine::render_block::NvWaterHighEndRenderBlock::Draw) re-binds fragment slot 2 to this in place of
    /// [`m_FullReflectionTexture`](crate::graphics_engine::render_block::NvWaterHighEndRenderBlockType::m_FullReflectionTexture).
    pub m_DistantReflectionTexture: *mut crate::graphics_engine::texture::Texture,
    /// The full planar reflection texture, bound on fragment slot 2 by
    /// [`Setup`](crate::graphics_engine::render_block::NvWaterHighEndRenderBlock::Setup).
    pub m_FullReflectionTexture: *mut crate::graphics_engine::texture::Texture,
}
fn _NvWaterHighEndRenderBlockType_size_check() {
    unsafe {
        ::std::mem::transmute::<
            [u8; 0x190],
            NvWaterHighEndRenderBlockType,
        >([0u8; 0x190]);
    }
    unreachable!()
}
impl NvWaterHighEndRenderBlockType {
    pub unsafe fn get() -> Option<&'static mut Self> {
        unsafe {
            let ptr: *mut Self = *(5417947816usize as *mut *mut Self);
            ptr.as_mut()
        }
    }
}
impl NvWaterHighEndRenderBlockType {}
impl std::convert::AsRef<NvWaterHighEndRenderBlockType>
for NvWaterHighEndRenderBlockType {
    fn as_ref(&self) -> &NvWaterHighEndRenderBlockType {
        self
    }
}
impl std::convert::AsMut<NvWaterHighEndRenderBlockType>
for NvWaterHighEndRenderBlockType {
    fn as_mut(&mut self) -> &mut NvWaterHighEndRenderBlockType {
        self
    }
}
crate::__bitflags! {
    #[doc =
    " What a particle render block draws ([`RenderBlockParticle::m_Flags`](crate::graphics_engine::render_block::RenderBlockParticle::m_Flags)). Only some bits are listed."]
    pub struct ParticleBlockFlags : u32 { const DISTORTION = 2usize as _; const ON_SCREEN
    = 4usize as _; const FLARE = 8usize as _; }
}
fn _ParticleBlockFlags_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0x4], ParticleBlockFlags>([0u8; 0x4]);
    }
    unreachable!()
}
#[repr(C, align(8))]
/// The per-draw render block instance info (`CRBIInfo`): the instance's constant buffers, LOD state,
/// colours, and world transforms. Every block of a model instance is drawn with the one its instance
/// embeds.
///
/// The constant buffers are a ring. [`UpdateConstantBuffer`](crate::graphics_engine::render_block::RBIInfo::UpdateConstantBuffer) writes the next
/// one while a frame is prepared, and
/// [`CalculateConstantBufferIndices`](crate::graphics_engine::render_engine::RenderEngine::CalculateConstantBufferIndices)
/// records, before a frame is dispatched, which one its draws read.
pub struct RBIInfo {
    /// The tagged metadata word: the address of the instance's
    /// [`MetaData`](crate::graphics_engine::window_damage::MetaData) block, or zero for none, in the bits outside
    /// [`META_TAG_MASK`](crate::graphics_engine::model_instance::ModelInstance::META_TAG_MASK). With
    /// [`META_INDIRECT`](crate::graphics_engine::model_instance::ModelInstance::META_INDIRECT) set the address is
    /// of a shared record instead, which holds the block's address at
    /// [`META_INDIRECT_OFFSET`](crate::graphics_engine::model_instance::ModelInstance::META_INDIRECT_OFFSET). The
    /// window render block, the bullets' window damage, and the vehicle parts' window damage all
    /// resolve the block this way.
    pub m_MetaFlags: u64,
    /// The ring of constant buffers. Only the first
    /// [`m_NumConstantBuffers`](crate::graphics_engine::render_block::RBIInfo::m_NumConstantBuffers) are used.
    pub m_ConstantBuffers: [*mut crate::graphics_engine::graphics_engine::HConstantBuffer_t; 3],
    /// How many times the constants have been written, above
    /// [`UPDATE_COUNT_SHIFT`](crate::graphics_engine::render_block::RBIInfo::UPDATE_COUNT_SHIFT), and whether they have changed since
    /// ([`CONSTANTS_DIRTY`](crate::graphics_engine::render_block::RBIInfo::CONSTANTS_DIRTY)). Written atomically. A change of the transform or of
    /// a colour sets the bit.
    pub m_ConstantBufferUpdates: u32,
    /// The constant buffer the dispatched frame's draws read: the last one written when the frame was
    /// dispatched.
    pub m_ConstantBufferDrawIndex: u8,
    /// How many constant buffers the ring has. Zero until the first is created.
    pub m_NumConstantBuffers: u8,
    /// The level of detail, for the odd and the even frames.
    pub m_LOD: [u8; 2],
    /// How far the instance is through its level of detail, for the odd and the even frames.
    pub m_LODFraction: [u8; 2],
    /// Which shadow cascades hold the instance, for the odd and the even frames.
    pub m_Shadows: [u8; 2],
    /// The colours the constants carry, each as red, green, blue, and alpha. The alpha of the first is
    /// the instance's fade, 255 for fully shown.
    pub m_aColor: [[u8; 4]; 5],
    /// The world transforms, one for each slot of the frame ring.
    pub m_Transform: [crate::graphics_engine::render_block::RBIInfoTransform; 3],
}
fn _RBIInfo_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0xD0], RBIInfo>([0u8; 0xD0]);
    }
    unreachable!()
}
impl RBIInfo {
    pub const UpdateConstantBuffer_ADDRESS: usize = 0x1404CBA20;
    /// Writes the instance's constants (the current and the previous transform and the colours) to the
    /// next buffer of the ring and clears [`CONSTANTS_DIRTY`](crate::graphics_engine::render_block::RBIInfo::CONSTANTS_DIRTY), or does nothing when
    /// the bit is not set. The bit is taken atomically, so of two callers one writes. `context` is the
    /// device's master context; `device` is unused.
    pub unsafe fn UpdateConstantBuffer(
        &mut self,
        device: *mut crate::graphics_engine::device::Device,
        context: *mut crate::graphics_engine::device::Context,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *mut Self,
                device: *mut crate::graphics_engine::device::Device,
                context: *mut crate::graphics_engine::device::Context,
            ) = ::std::mem::transmute(Self::UpdateConstantBuffer_ADDRESS);
            f(self as *mut Self as _, device, context)
        }
    }
    pub const GetMatrix_ADDRESS: usize = 0x1400B1850;
    /// Writes the instance world transform for the given transform slot into `out` (also returned).
    /// The render blocks pass [`RenderContext::m_RenderFrameIndex`](crate::graphics_engine::graphics_engine::RenderContext::m_RenderFrameIndex)
    /// as the slot for the current dispatch.
    pub unsafe fn GetMatrix(
        &self,
        out: *mut crate::types::math::Matrix4,
        index: i32,
    ) -> *mut crate::types::math::Matrix4 {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *const Self,
                out: *mut crate::types::math::Matrix4,
                index: i32,
            ) -> *mut crate::types::math::Matrix4 = ::std::mem::transmute(
                Self::GetMatrix_ADDRESS,
            );
            f(self as *const Self as _, out, index)
        }
    }
}
impl RBIInfo {
    /// The bit of [`m_ConstantBufferUpdates`](crate::graphics_engine::render_block::RBIInfo::m_ConstantBufferUpdates) that marks the constants as
    /// changed.
    pub const CONSTANTS_DIRTY: u32 = 1;
    /// The entry of [`m_aColor`](crate::graphics_engine::render_block::RBIInfo::m_aColor) that holds the colour of the instance's outline or glint.
    /// A block reads an outline's when it is drawn, and draws it [`OUTLINE_GAIN`](crate::graphics_engine::render_block::RBIInfo::OUTLINE_GAIN) times
    /// as bright, less the more of its night-time light
    /// ([`m_TimeOfDayEmissiveScale`](crate::graphics_engine::graphics_engine::RenderContext::m_TimeOfDayEmissiveScale))
    /// the scene has, down to half. It is added to the scene before the exposure.
    pub const OUTLINE_COLOR: u32 = 2;
    /// How much brighter than its colour an outline is drawn.
    pub const OUTLINE_GAIN: f32 = 3.0;
    /// The entry of [`m_aColor`](crate::graphics_engine::render_block::RBIInfo::m_aColor) whose component
    /// [`OUTLINE_THICKNESS_COMPONENT`](crate::graphics_engine::render_block::RBIInfo::OUTLINE_THICKNESS_COMPONENT) is the thickness of the
    /// instance's outline, or the width of its glint. The outline is as thick on the screen at any
    /// distance.
    pub const OUTLINE_THICKNESS_COLOR: u32 = 1;
    /// The component of that entry: its blue.
    pub const OUTLINE_THICKNESS_COMPONENT: u32 = 2;
    /// How far the count in [`m_ConstantBufferUpdates`](crate::graphics_engine::render_block::RBIInfo::m_ConstantBufferUpdates) is shifted.
    pub const UPDATE_COUNT_SHIFT: u32 = 1;
}
impl std::convert::AsRef<RBIInfo> for RBIInfo {
    fn as_ref(&self) -> &RBIInfo {
        self
    }
}
impl std::convert::AsMut<RBIInfo> for RBIInfo {
    fn as_mut(&mut self) -> &mut RBIInfo {
        self
    }
}
#[derive(Copy, Clone)]
#[repr(C, align(4))]
/// One transform of a [`RBIInfo`](crate::graphics_engine::render_block::RBIInfo) (`CRBIInfo::Transform`).
pub struct RBIInfoTransform {
    pub m_WorldTrans: crate::types::math::Vector3,
    /// The rotation and scale, by rows.
    pub m_WorldMatrix: [f32; 9],
}
fn _RBIInfoTransform_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0x30], RBIInfoTransform>([0u8; 0x30]);
    }
    unreachable!()
}
impl RBIInfoTransform {}
impl std::convert::AsRef<RBIInfoTransform> for RBIInfoTransform {
    fn as_ref(&self) -> &RBIInfoTransform {
        self
    }
}
impl std::convert::AsMut<RBIInfoTransform> for RBIInfoTransform {
    fn as_mut(&mut self) -> &mut RBIInfoTransform {
        self
    }
}
#[repr(C, align(8))]
/// The ambient-occlusion volume render block (`NGraphicsEngine::CRenderBlockAOBox`): a box or a
/// sphere, drawn in `RP_AO_VOLUMES`, that darkens the scene inside it with a falloff from its centre.
pub struct RenderBlockAOBox {}
impl RenderBlockAOBox {
    pub const Draw_ADDRESS: usize = 0x1401364B0;
    /// Stages the volume's constants and issues its box geometry as a single `DrawIndexed`.
    ///
    /// On the vertex side it stages the instance's world matrix at slot 1 registers 0..3, the
    /// half-extents at register 4, and the render context's
    /// [`m_UVScale`](crate::graphics_engine::graphics_engine::RenderContext::m_UVScale) at register 5; the
    /// `aobox` vertex shader projects the corners through the full view-projection of the vertex
    /// `GlobalConstants` and hands the pixel shader a projective screen UV, scaled by that UV scale.
    /// On the fragment side it stages the falloff and the shadow floor at slot 1 register 0, and at
    /// registers 1..4 `ScreenToLocal`: the map from the screen UV and the sampled scene depth to the
    /// volume's unit space, composed from the UV-to-NDC flip, the inverse of the rotation-only
    /// [`m_View`](crate::graphics_engine::graphics_engine::RenderContext::m_View) times
    /// [`m_ProjectionF`](crate::graphics_engine::graphics_engine::RenderContext::m_ProjectionF), the inverse
    /// of the world matrix made relative to the camera position, and the inverse half-extents. The pixel shader (`aobox` or
    /// `aosphere`) samples the scene depth and the reflective water planes' depth at the UV, maps
    /// both through the matrix, and multiplies the target by the occlusion.
    pub unsafe fn Draw(
        &self,
        rc: *mut crate::graphics_engine::graphics_engine::RenderContext,
        info: *const crate::graphics_engine::render_block::RBIInfo,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *const Self,
                rc: *mut crate::graphics_engine::graphics_engine::RenderContext,
                info: *const crate::graphics_engine::render_block::RBIInfo,
            ) = ::std::mem::transmute(Self::Draw_ADDRESS);
            f(self as *const Self as _, rc, info)
        }
    }
}
impl std::convert::AsRef<RenderBlockAOBox> for RenderBlockAOBox {
    fn as_ref(&self) -> &RenderBlockAOBox {
        self
    }
}
impl std::convert::AsMut<RenderBlockAOBox> for RenderBlockAOBox {
    fn as_mut(&mut self) -> &mut RenderBlockAOBox {
        self
    }
}
#[repr(C, align(8))]
/// The atmospheric-scattering / aerial-perspective render block. Its `Draw` reconstructs world
/// position from depth via [`Matrix4::PerspectiveFovInverse`](crate::types::math::Matrix4) -- for the whole
/// screen, sky included -- and then ray-marches the sun shadow cascade and aerial perspective over
/// the reconstructed positions.
pub struct RenderBlockAtmosphericScattering {
    _field_0: [u8; 88],
    /// The direction toward the dominant celestial light (the sun, or the moon at night), fed to
    /// both the sky-lighting SH compute and the aerial-perspective fragment constants.
    pub m_TowardsVector: crate::types::math::Vector3,
    _field_64: [u8; 4],
    /// The HDR intensity multiplier applied to the scattering output.
    pub m_HdrMultiplier: f32,
    /// The luminance floor applied at night.
    pub m_MinNightLuminance: f32,
    /// The cloud coverage factor fed to the sky-lighting SH compute.
    pub m_CloudCoverage: f32,
    /// The cloud ambient colour fed to the sky-lighting SH compute.
    pub m_CloudAmbientColor: crate::types::math::Vector3,
}
fn _RenderBlockAtmosphericScattering_size_check() {
    unsafe {
        ::std::mem::transmute::<
            [u8; 0x80],
            RenderBlockAtmosphericScattering,
        >([0u8; 0x80]);
    }
    unreachable!()
}
impl RenderBlockAtmosphericScattering {
    pub const Draw_ADDRESS: usize = 0x14036A820;
    /// Draws the atmospheric-scattering pass. `rc` is the per-view render context; `info` the
    /// instance info. Reconstructs view rays from depth via
    /// [`Matrix4::PerspectiveFovInverse`](crate::types::math::Matrix4) and samples the sun cascade.
    pub unsafe fn Draw(
        &mut self,
        rc: *mut crate::graphics_engine::graphics_engine::RenderContext,
        info: *const crate::graphics_engine::render_block::RBIInfo,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *mut Self,
                rc: *mut crate::graphics_engine::graphics_engine::RenderContext,
                info: *const crate::graphics_engine::render_block::RBIInfo,
            ) = ::std::mem::transmute(Self::Draw_ADDRESS);
            f(self as *mut Self as _, rc, info)
        }
    }
}
impl std::convert::AsRef<RenderBlockAtmosphericScattering>
for RenderBlockAtmosphericScattering {
    fn as_ref(&self) -> &RenderBlockAtmosphericScattering {
        self
    }
}
impl std::convert::AsMut<RenderBlockAtmosphericScattering>
for RenderBlockAtmosphericScattering {
    fn as_mut(&mut self) -> &mut RenderBlockAtmosphericScattering {
        self
    }
}
#[repr(C, align(8))]
/// The tree-trunk/branch render block (`NGraphicsEngine::CRenderBlockBark`, registered name
/// `"VegetationBark"`): the solid woody geometry of trees, as distinct from the leaf cards. Forward-lit
/// vegetation.
pub struct RenderBlockBark {}
impl RenderBlockBark {
    pub const Draw_ADDRESS: usize = 0x140136F90;
    /// Issues the color-pass geometry. The clip transform is a CPU-baked world-view-projection staged
    /// on vertex `cb1` registers 0..3 via [`SetVertexProgramConstants`](crate::graphics_engine::draw::SetVertexProgramConstants) before any draw-kind routing:
    /// `cb1[0..3] = M_model_camera_relative · m_OffsetViewProjection` for the non-instanced case, or
    /// `m_OffsetViewProjection` verbatim for the instanced/billboard cases (the per-instance model
    /// matrix is then applied in-shader). The global `m_VPGlobals` is bound at `cb0` for wind/time
    /// globals only, not the view-projection. One of three draw kinds is selected from the instance-data
    /// pointer in [`CRBIInfo`](crate::graphics_engine::render_block::RBIInfo): a non-instanced
    /// [`DrawIndexedWithBoundState`](crate::graphics_engine::draw::DrawIndexedWithBoundState), a CPU-instanced
    /// [`DrawIndexedInstanced`](crate::graphics_engine::draw::DrawIndexedInstanced) (per-instance stream at slot 2), or a GPU-indirect
    /// [`DrawIndexedInstancedIndirect`](crate::graphics_engine::draw::DrawIndexedInstancedIndirect)
    /// whose instance count lives in the type's `m_InstDrawParams` buffer. `m_RenderStatus` bits select
    /// bounce/GI, billboard, and geometry-program permutations.
    ///
    /// Besides the clip transform, `cb1` carries register 4 = the opacity/fade and UV parameters,
    /// registers 5..8 = the raw instance model matrix
    /// ([`RBIInfo::GetMatrix`](crate::graphics_engine::render_block::RBIInfo::GetMatrix) at
    /// [`m_RenderFrameIndex`](crate::graphics_engine::graphics_engine::RenderContext::m_RenderFrameIndex)), and
    /// registers 9..12 = [`m_View`](crate::graphics_engine::graphics_engine::RenderContext::m_View). The draw
    /// kind is chosen from the instance data the `CRBIInfo` points at: with no instance data, a
    /// non-instanced draw; otherwise a CPU-instancing bit in its flags word selects the CPU-instanced
    /// draw when set and the GPU-indirect draw when clear.
    pub unsafe fn Draw(
        &self,
        render_context: *mut crate::graphics_engine::graphics_engine::RenderContext,
        info: *const crate::graphics_engine::render_block::RBIInfo,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *const Self,
                render_context: *mut crate::graphics_engine::graphics_engine::RenderContext,
                info: *const crate::graphics_engine::render_block::RBIInfo,
            ) = ::std::mem::transmute(Self::Draw_ADDRESS);
            f(self as *const Self as _, render_context, info)
        }
    }
    pub const DrawZ_ADDRESS: usize = 0x140136A90;
    /// Issues the depth-prepass and depth-and-velocity geometry. Same cb1-baked transform as
    /// [`Draw`](crate::graphics_engine::render_block::RenderBlockBark::Draw); the velocity pass
    /// ([`RP_Z_AND_VELOCITY_PASS`](crate::graphics_engine::render_engine::RenderPassId::RP_Z_AND_VELOCITY_PASS)) additionally bakes the previous frame's
    /// world-view-projection into `cb1` registers 5..8: `m_PreviousOffsetViewProjection` for the
    /// instanced kinds, or the instance's previous-frame matrix (at
    /// [`m_PreviousRenderFrameIndex`](crate::graphics_engine::graphics_engine::RenderContext::m_PreviousRenderFrameIndex))
    /// through `CRenderBlock::CalculateOffsetWorldViewProjectionMatrixPrev` for the non-instanced
    /// kind.
    pub unsafe fn DrawZ(
        &self,
        render_context: *mut crate::graphics_engine::graphics_engine::RenderContext,
        info: *const crate::graphics_engine::render_block::RBIInfo,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *const Self,
                render_context: *mut crate::graphics_engine::graphics_engine::RenderContext,
                info: *const crate::graphics_engine::render_block::RBIInfo,
            ) = ::std::mem::transmute(Self::DrawZ_ADDRESS);
            f(self as *const Self as _, render_context, info)
        }
    }
    pub const Setup_ADDRESS: usize = 0x140103130;
    /// The per-block setup (`IRenderBlock::Setup`) for the passes [`Draw`](crate::graphics_engine::render_block::RenderBlockBark::Draw) issues. The
    /// draw kind is in `sort_id`: plain, GPU-indirect, or CPU-instanced. When `change` says the kind
    /// changed since the previous block, it binds the type's vertex program for that kind and the
    /// matching vertex declaration (the instanced declaration for the CPU-instanced kind), selecting
    /// the shadow programs and declarations under the
    /// [`RENDERSTATUS_SHADOWMAP`](crate::graphics_engine::render_pass::RenderStatus::RENDERSTATUS_SHADOWMAP)
    /// bits. It then binds the block's fragment program, textures, samplers, vertex streams, and
    /// index buffer. `Draw` binds no vertex program of its own except on the billboard path.
    pub unsafe fn Setup(
        &self,
        render_context: *mut crate::graphics_engine::graphics_engine::RenderContext,
        sort_id: u64,
        change: u64,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *const Self,
                render_context: *mut crate::graphics_engine::graphics_engine::RenderContext,
                sort_id: u64,
                change: u64,
            ) = ::std::mem::transmute(Self::Setup_ADDRESS);
            f(self as *const Self as _, render_context, sort_id, change)
        }
    }
    pub const SetupZ_ADDRESS: usize = 0x140103020;
    /// The per-block setup for the passes [`DrawZ`](crate::graphics_engine::render_block::RenderBlockBark::DrawZ) issues: binds the depth or the
    /// depth-and-velocity vertex program for the draw kind in `sort_id`, with the depth vertex
    /// declaration, when `change` says the kind changed, then the block's vertex streams (the
    /// per-instance stream too for the CPU-instanced kind) and index buffer.
    pub unsafe fn SetupZ(
        &self,
        render_context: *mut crate::graphics_engine::graphics_engine::RenderContext,
        sort_id: u64,
        change: u64,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *const Self,
                render_context: *mut crate::graphics_engine::graphics_engine::RenderContext,
                sort_id: u64,
                change: u64,
            ) = ::std::mem::transmute(Self::SetupZ_ADDRESS);
            f(self as *const Self as _, render_context, sort_id, change)
        }
    }
}
impl std::convert::AsRef<RenderBlockBark> for RenderBlockBark {
    fn as_ref(&self) -> &RenderBlockBark {
        self
    }
}
impl std::convert::AsMut<RenderBlockBark> for RenderBlockBark {
    fn as_mut(&mut self) -> &mut RenderBlockBark {
        self
    }
}
#[repr(C, align(8))]
/// The bark render block *type* (`NGraphicsEngine::CRenderBlockBark::CRenderBlockBarkType`).
/// `CRenderBlockFactory::PostInitializeFixup3D` allocates it, stores it in the singleton, calls its
/// [`Create`](crate::graphics_engine::render_block::RenderBlockBarkType::Create), and registers it with the factory.
pub struct RenderBlockBarkType {
    _field_0: [u8; 384],
    /// The type's vertex declarations, in the order [`Create`](crate::graphics_engine::render_block::RenderBlockBarkType::Create) fills them: the
    /// per-vertex colour declaration, its hardware-instanced counterpart, the per-vertex shadow
    /// declaration, and its hardware-instanced counterpart.
    pub m_VertexDeclarations: [*mut crate::graphics_engine::graphics_engine::HVertexDeclaration_t; 4],
    _field_1a0: [u8; 64],
}
fn _RenderBlockBarkType_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0x1E0], RenderBlockBarkType>([0u8; 0x1E0]);
    }
    unreachable!()
}
impl RenderBlockBarkType {
    pub unsafe fn get() -> Option<&'static mut Self> {
        unsafe {
            let ptr: *mut Self = *(5417825240usize as *mut *mut Self);
            ptr.as_mut()
        }
    }
}
impl RenderBlockBarkType {
    pub const Create_ADDRESS: usize = 0x140152DF0;
    /// Creates the type's GPU resources ([`RenderBlockTypeBase::Create`](crate::graphics_engine::render_engine::RenderBlockTypeBase::Create)):
    /// registers an environment-parameter callback that captures the type
    /// ([`EnvironmentGfxManager::RegisterCallbackForParameter`](crate::environment::EnvironmentGfxManager::RegisterCallbackForParameter)),
    /// binds every shader holder through the `ShaderCacheGet*Program` family, creates the four
    /// [`m_VertexDeclarations`](crate::graphics_engine::render_block::RenderBlockBarkType::m_VertexDeclarations) from element arrays it assembles on its
    /// stack (the two hardware-instanced ones share one per-instance array), and creates the
    /// sampler states through [`SetupSamplerState`](crate::graphics_engine::render_block::RenderBlockBarkType::SetupSamplerState).
    pub unsafe fn Create(
        &mut self,
        resource_context: *const crate::graphics_engine::render_engine::ResourceContext,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *mut Self,
                resource_context: *const crate::graphics_engine::render_engine::ResourceContext,
            ) = ::std::mem::transmute(Self::Create_ADDRESS);
            f(self as *mut Self as _, resource_context)
        }
    }
    pub const SetupSamplerState_ADDRESS: usize = 0x140102E20;
    /// Creates the type's sampler states.
    pub unsafe fn SetupSamplerState(
        &mut self,
        resource_context: *const crate::graphics_engine::render_engine::ResourceContext,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *mut Self,
                resource_context: *const crate::graphics_engine::render_engine::ResourceContext,
            ) = ::std::mem::transmute(Self::SetupSamplerState_ADDRESS);
            f(self as *mut Self as _, resource_context)
        }
    }
    pub const SetupConstantBuffers_ADDRESS: usize = 0x140102B40;
    /// Binds the per-pass constant buffers (the `IRenderBlockType::SetupConstantBuffers` override): the global
    /// `m_VPGlobals`/`m_FPGlobals` at `cb0`, with the fragment `cb2` sized for the bark material
    /// constants on the colour pass.
    pub unsafe fn SetupConstantBuffers(
        &self,
        render_context: *mut crate::graphics_engine::graphics_engine::RenderContext,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *const Self,
                render_context: *mut crate::graphics_engine::graphics_engine::RenderContext,
            ) = ::std::mem::transmute(Self::SetupConstantBuffers_ADDRESS);
            f(self as *const Self as _, render_context)
        }
    }
}
impl std::convert::AsRef<RenderBlockBarkType> for RenderBlockBarkType {
    fn as_ref(&self) -> &RenderBlockBarkType {
        self
    }
}
impl std::convert::AsMut<RenderBlockBarkType> for RenderBlockBarkType {
    fn as_mut(&mut self) -> &mut RenderBlockBarkType {
        self
    }
}
#[repr(C, align(8))]
/// The skinned character render block (the [`Character`](crate::character::character::Character) RBMDL block type). A character model is
/// composed of one block per material; the same block objects are drawn for every pass, branching
/// internally on [`RenderContext::m_RenderStatus`](crate::graphics_engine::graphics_engine::RenderContext::m_RenderStatus)
/// to select the shadow/depth-only path versus the full material path.
pub struct RenderBlockCharacter {
    _field_0: [u8; 584],
    /// The `std::vector<CSkinBatch>` begin pointer.
    pub m_SkinBatchesBegin: *mut crate::graphics_engine::render_block::SkinBatch,
    /// The `std::vector<CSkinBatch>` end pointer.
    pub m_SkinBatchesEnd: *mut crate::graphics_engine::render_block::SkinBatch,
}
fn _RenderBlockCharacter_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0x258], RenderBlockCharacter>([0u8; 0x258]);
    }
    unreachable!()
}
impl RenderBlockCharacter {
    pub const Setup_ADDRESS: usize = 0x14012A890;
    /// The per-block setup (`IRenderBlock::Setup`). Binds the forward lighting resources through
    /// [`LightManager::SetupForwardLightingResources`](crate::graphics_engine::light_manager::LightManager::SetupForwardLightingResources).
    pub unsafe fn Setup(
        &self,
        render_context: *mut crate::graphics_engine::graphics_engine::RenderContext,
        sort_id: u64,
        change: u64,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *const Self,
                render_context: *mut crate::graphics_engine::graphics_engine::RenderContext,
                sort_id: u64,
                change: u64,
            ) = ::std::mem::transmute(Self::Setup_ADDRESS);
            f(self as *const Self as _, render_context, sort_id, change)
        }
    }
    pub const Draw_ADDRESS: usize = 0x14013A310;
    /// Draws the block for the current pass. Shadow passes (either
    /// [`RENDERSTATUS_SHADOWMAP`](crate::graphics_engine::render_pass::RenderStatus::RENDERSTATUS_SHADOWMAP) bit of
    /// [`RenderContext::m_RenderStatus`](crate::graphics_engine::graphics_engine::RenderContext::m_RenderStatus))
    /// take a depth-only path with the depth vertex shaders; other passes run the full material
    /// setup.
    pub unsafe fn Draw(
        &self,
        rc: *mut crate::graphics_engine::graphics_engine::RenderContext,
        info: *const crate::graphics_engine::render_block::RBIInfo,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *const Self,
                rc: *mut crate::graphics_engine::graphics_engine::RenderContext,
                info: *const crate::graphics_engine::render_block::RBIInfo,
            ) = ::std::mem::transmute(Self::Draw_ADDRESS);
            f(self as *const Self as _, rc, info)
        }
    }
    pub const DrawZ_ADDRESS: usize = 0x140139CD0;
    /// Draws the block for the Z/velocity prepass.
    pub unsafe fn DrawZ(
        &self,
        rc: *mut crate::graphics_engine::graphics_engine::RenderContext,
        info: *const crate::graphics_engine::render_block::RBIInfo,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *const Self,
                rc: *mut crate::graphics_engine::graphics_engine::RenderContext,
                info: *const crate::graphics_engine::render_block::RBIInfo,
            ) = ::std::mem::transmute(Self::DrawZ_ADDRESS);
            f(self as *const Self as _, rc, info)
        }
    }
    pub const SetMatrixPalette_ADDRESS: usize = 0x140108200;
    /// Uploads one batch's bone matrices to the vertex-program palette constants: for each batch
    /// slot, copies `matrices[BatchToSkeletonLookup[slot]]` into the constant registers starting
    /// at `register`. Called from the block's internal `DrawBatches` before each batch's draw.
    pub unsafe fn SetMatrixPalette(
        &self,
        ctx: *mut crate::graphics_engine::graphics_engine::HContext_t,
        matrices: *const crate::graphics_engine::render_block::Matrix3x4,
        batch: *const crate::graphics_engine::render_block::SkinBatch,
        register: u32,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *const Self,
                ctx: *mut crate::graphics_engine::graphics_engine::HContext_t,
                matrices: *const crate::graphics_engine::render_block::Matrix3x4,
                batch: *const crate::graphics_engine::render_block::SkinBatch,
                register: u32,
            ) = ::std::mem::transmute(Self::SetMatrixPalette_ADDRESS);
            f(self as *const Self as _, ctx, matrices, batch, register)
        }
    }
}
impl std::convert::AsRef<RenderBlockCharacter> for RenderBlockCharacter {
    fn as_ref(&self) -> &RenderBlockCharacter {
        self
    }
}
impl std::convert::AsMut<RenderBlockCharacter> for RenderBlockCharacter {
    fn as_mut(&mut self) -> &mut RenderBlockCharacter {
        self
    }
}
#[repr(C, align(8))]
/// The skinned character skin render block (the `CharacterSkin` RBMDL block type): the skin-shaded
/// variant of [`RenderBlockCharacter`](crate::graphics_engine::render_block::RenderBlockCharacter), with the same batch and pass structure.
pub struct RenderBlockCharacterSkin {
    _field_0: [u8; 448],
    /// The `std::vector<CSkinBatch>` begin pointer.
    pub m_SkinBatchesBegin: *mut crate::graphics_engine::render_block::SkinBatch,
    /// The `std::vector<CSkinBatch>` end pointer.
    pub m_SkinBatchesEnd: *mut crate::graphics_engine::render_block::SkinBatch,
}
fn _RenderBlockCharacterSkin_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0x1D0], RenderBlockCharacterSkin>([0u8; 0x1D0]);
    }
    unreachable!()
}
impl RenderBlockCharacterSkin {
    pub const Setup_ADDRESS: usize = 0x14012BA70;
    /// The per-block setup (`IRenderBlock::Setup`). Binds the forward lighting resources through
    /// [`LightManager::SetupForwardLightingResources`](crate::graphics_engine::light_manager::LightManager::SetupForwardLightingResources).
    pub unsafe fn Setup(
        &self,
        render_context: *mut crate::graphics_engine::graphics_engine::RenderContext,
        sort_id: u64,
        change: u64,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *const Self,
                render_context: *mut crate::graphics_engine::graphics_engine::RenderContext,
                sort_id: u64,
                change: u64,
            ) = ::std::mem::transmute(Self::Setup_ADDRESS);
            f(self as *const Self as _, render_context, sort_id, change)
        }
    }
    pub const Draw_ADDRESS: usize = 0x14013B580;
    /// Draws the block for the current pass; see [`RenderBlockCharacter::Draw`](crate::graphics_engine::render_block::RenderBlockCharacter::Draw).
    pub unsafe fn Draw(
        &self,
        rc: *mut crate::graphics_engine::graphics_engine::RenderContext,
        info: *const crate::graphics_engine::render_block::RBIInfo,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *const Self,
                rc: *mut crate::graphics_engine::graphics_engine::RenderContext,
                info: *const crate::graphics_engine::render_block::RBIInfo,
            ) = ::std::mem::transmute(Self::Draw_ADDRESS);
            f(self as *const Self as _, rc, info)
        }
    }
    pub const DrawZ_ADDRESS: usize = 0x14013AF60;
    /// Draws the block for the Z/velocity prepass.
    pub unsafe fn DrawZ(
        &self,
        rc: *mut crate::graphics_engine::graphics_engine::RenderContext,
        info: *const crate::graphics_engine::render_block::RBIInfo,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *const Self,
                rc: *mut crate::graphics_engine::graphics_engine::RenderContext,
                info: *const crate::graphics_engine::render_block::RBIInfo,
            ) = ::std::mem::transmute(Self::DrawZ_ADDRESS);
            f(self as *const Self as _, rc, info)
        }
    }
    pub const SetMatrixPalette_ADDRESS: usize = 0x140108DD0;
    /// See [`RenderBlockCharacter::SetMatrixPalette`](crate::graphics_engine::render_block::RenderBlockCharacter::SetMatrixPalette).
    pub unsafe fn SetMatrixPalette(
        &self,
        ctx: *mut crate::graphics_engine::graphics_engine::HContext_t,
        matrices: *const crate::graphics_engine::render_block::Matrix3x4,
        batch: *const crate::graphics_engine::render_block::SkinBatch,
        register: u32,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *const Self,
                ctx: *mut crate::graphics_engine::graphics_engine::HContext_t,
                matrices: *const crate::graphics_engine::render_block::Matrix3x4,
                batch: *const crate::graphics_engine::render_block::SkinBatch,
                register: u32,
            ) = ::std::mem::transmute(Self::SetMatrixPalette_ADDRESS);
            f(self as *const Self as _, ctx, matrices, batch, register)
        }
    }
}
impl std::convert::AsRef<RenderBlockCharacterSkin> for RenderBlockCharacterSkin {
    fn as_ref(&self) -> &RenderBlockCharacterSkin {
        self
    }
}
impl std::convert::AsMut<RenderBlockCharacterSkin> for RenderBlockCharacterSkin {
    fn as_mut(&mut self) -> &mut RenderBlockCharacterSkin {
        self
    }
}
#[repr(C, align(8))]
/// The deferred-lighting render block. Its `Draw` method dispatches either the clustered (tiled)
/// lighting pass or a pass-through fallback.
pub struct RenderBlockDeferredLighting {}
impl RenderBlockDeferredLighting {
    pub const Draw_ADDRESS: usize = 0x14013E1E0;
    /// Selects between the block's two lighting paths on a single condition:
    /// [`DrawPassThrough`](crate::graphics_engine::render_block::RenderBlockDeferredLighting::DrawPassThrough) when
    /// [`RenderEngine::IsWireframeEnabled`](crate::graphics_engine::render_engine::RenderEngine) reports
    /// wireframe, [`DrawClustered`](crate::graphics_engine::render_block::RenderBlockDeferredLighting::DrawClustered) otherwise. Normal shaded rendering therefore
    /// always takes the clustered path.
    pub unsafe fn Draw(
        &self,
        rc: *mut crate::graphics_engine::graphics_engine::RenderContext,
        info: *const crate::graphics_engine::render_block::RBIInfo,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *const Self,
                rc: *mut crate::graphics_engine::graphics_engine::RenderContext,
                info: *const crate::graphics_engine::render_block::RBIInfo,
            ) = ::std::mem::transmute(Self::Draw_ADDRESS);
            f(self as *const Self as _, rc, info)
        }
    }
    pub const DrawClustered_ADDRESS: usize = 0x14013CFD0;
    /// The clustered-lighting entry point: runs the "LightAssignment" pass (rasterizing light proxy
    /// geometry into the froxel light-lookup target) and the "ClusteredLighting" pass (shading from
    /// it). Called from `Draw` when wireframe is disabled.
    pub unsafe fn DrawClustered(
        &self,
        rc: *mut crate::graphics_engine::graphics_engine::RenderContext,
        a3: *mut ::std::ffi::c_void,
        a4: *mut crate::graphics_engine::graphics_engine::HTexture_t,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *const Self,
                rc: *mut crate::graphics_engine::graphics_engine::RenderContext,
                a3: *mut ::std::ffi::c_void,
                a4: *mut crate::graphics_engine::graphics_engine::HTexture_t,
            ) = ::std::mem::transmute(Self::DrawClustered_ADDRESS);
            f(self as *const Self as _, rc, a3, a4)
        }
    }
    pub const DrawPassThrough_ADDRESS: usize = 0x14013CD00;
    /// The wireframe-only lighting path, reached from [`Draw`](crate::graphics_engine::render_block::RenderBlockDeferredLighting::Draw) exclusively when
    /// [`RenderEngine::IsWireframeEnabled`](crate::graphics_engine::render_engine::RenderEngine) is set, so
    /// it does not run during normal shaded rendering. Like the clustered path it recovers a
    /// clip-to-view basis via [`Matrix4::PerspectiveFovInverse`](crate::types::math::Matrix4).
    pub unsafe fn DrawPassThrough(
        &self,
        rc: *mut crate::graphics_engine::graphics_engine::RenderContext,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *const Self,
                rc: *mut crate::graphics_engine::graphics_engine::RenderContext,
            ) = ::std::mem::transmute(Self::DrawPassThrough_ADDRESS);
            f(self as *const Self as _, rc)
        }
    }
}
impl std::convert::AsRef<RenderBlockDeferredLighting> for RenderBlockDeferredLighting {
    fn as_ref(&self) -> &RenderBlockDeferredLighting {
        self
    }
}
impl std::convert::AsMut<RenderBlockDeferredLighting> for RenderBlockDeferredLighting {
    fn as_mut(&mut self) -> &mut RenderBlockDeferredLighting {
        self
    }
}
#[repr(C, align(8))]
/// The volumetric fog render block (`NGraphicsEngine::CRenderBlockFogVolume`). `CFogManager` draws
/// it in two passes, and its `Draw` branches on the render context's
/// [`m_ActiveRenderPass`](crate::graphics_engine::graphics_engine::RenderContext::m_ActiveRenderPass).
pub struct RenderBlockFogVolume {}
impl RenderBlockFogVolume {
    pub const Draw_ADDRESS: usize = 0x14013FAF0;
    /// Draws one fog-volume pass, doing nothing when the block type is disabled.
    ///
    /// Common to both passes, it saves the bound render setup and binds the type's half-resolution
    /// bilateral-upsample fog render setup, then stages the shared constants. Vertex `cb1` registers
    /// 0..3 receive the instance's world matrix, made relative to
    /// [`m_CameraPosition`](crate::graphics_engine::graphics_engine::RenderContext::m_CameraPosition) and
    /// multiplied by
    /// [`m_OffsetViewProjection`](crate::graphics_engine::graphics_engine::RenderContext::m_OffsetViewProjection).
    /// The block's fullscreen vertex shader reads none of `cb1`; it passes the viewport-covering
    /// triangle through and emits a texture UV spanning the whole bound target. The half-resolution
    /// scene depth, the noise volume, and the two horizon maps are bound. Fragment `cb1` registers
    /// 0..3 (`InvViewProj`) receive a texture-UV-to-world matrix: the scale and offset taking UV to
    /// NDC composed with `Inverse(`[`m_ViewProjectionF`](crate::graphics_engine::graphics_engine::RenderContext::m_ViewProjectionF)`)`.
    /// The same inverse also goes to vertex `cb1` registers 4..7. Fragment `cb1` registers 4, 5, 8, 9,
    /// and 10 carry the distribution, noise, cloud-shadow, and depth parameters. The cloud-shadow
    /// blend reads the height of
    /// [`m_RenderCameraPosition`](crate::graphics_engine::graphics_engine::RenderContext::m_RenderCameraPosition),
    /// and the depth parameters derive from
    /// [`CameraNear`](crate::graphics_engine::graphics_engine::RenderContext::CameraNear) and
    /// [`CameraFar`](crate::graphics_engine::graphics_engine::RenderContext::CameraFar).
    ///
    /// In
    /// [`RP_FOG_VOLUME_GENERATE`](crate::graphics_engine::render_engine::RenderPassId::RP_FOG_VOLUME_GENERATE)
    /// it binds one of the `fogvolumeapply*` fragment programs (chosen by the noise and colour tweak
    /// attributes, or the optimized one) and overwrites the bilateral-upsample fog target.
    /// Each pixel samples depth at its UV, reconstructs the world position through `InvViewProj`, and
    /// ray-marches from the fragment GlobalConstants camera position towards it, sampling the sun
    /// shadow cascade and cloud shadow map along the way. For a camera above
    /// [`m_ActiveWaterPlaneLevel`](crate::graphics_engine::render_engine::RenderEngine::m_ActiveWaterPlaneLevel) and
    /// a position below it, the march ends where the ray meets that height.
    ///
    /// In
    /// [`RP_FOG_VOLUME_UPSAMPLE`](crate::graphics_engine::render_engine::RenderPassId::RP_FOG_VOLUME_UPSAMPLE)
    /// it bilaterally upsamples that result against the full-resolution depth and the reflection
    /// proxy depth. The compute program takes the texel before the first row or column as an unsigned
    /// number limited to the last, so the target's first two rows and columns blend in its last. When compute upsampling is enabled it restores the saved render setup and issues
    /// one compute dispatch sized from
    /// [`m_HiResTextureWidth`](crate::graphics_engine::render_block::RenderBlockTypeFogVolume::m_HiResTextureWidth) and
    /// [`m_HiResTextureHeight`](crate::graphics_engine::render_block::RenderBlockTypeFogVolume::m_HiResTextureHeight). Otherwise it binds
    /// the volume-depth render setup and draws `fogvolumebilateralupsample`. That pass reconstructs no
    /// positions; it reads only the depth parameters. After either pass's draw it restores the saved
    /// render setup. In any other pass it returns before drawing, leaving the fog render setup bound.
    pub unsafe fn Draw(
        &self,
        render_context: *mut crate::graphics_engine::graphics_engine::RenderContext,
        info: *const crate::graphics_engine::render_block::RBIInfo,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *const Self,
                render_context: *mut crate::graphics_engine::graphics_engine::RenderContext,
                info: *const crate::graphics_engine::render_block::RBIInfo,
            ) = ::std::mem::transmute(Self::Draw_ADDRESS);
            f(self as *const Self as _, render_context, info)
        }
    }
}
impl std::convert::AsRef<RenderBlockFogVolume> for RenderBlockFogVolume {
    fn as_ref(&self) -> &RenderBlockFogVolume {
        self
    }
}
impl std::convert::AsMut<RenderBlockFogVolume> for RenderBlockFogVolume {
    fn as_mut(&mut self) -> &mut RenderBlockFogVolume {
        self
    }
}
#[repr(C, align(8))]
/// The grass/foliage render block (`NGraphicsEngine::CRenderBlockFoliage`, registered name
/// `"VegetationFoliage"`): forward-lit ground cover and small plants, drawn in `RP_VEGETATION_OPAQUE`.
/// The bulk is grass drawn GPU-indirect.
pub struct RenderBlockFoliage {}
impl RenderBlockFoliage {
    pub const Draw_ADDRESS: usize = 0x14012DDA0;
    /// Issues the color-pass geometry. The clip transform is staged per draw on vertex `cb2`: register 0
    /// the camera-relative world matrix (from [`CRBIInfo`](crate::graphics_engine::render_block::RBIInfo)'s matrix, translation minus
    /// `m_CameraPosition`), registers 4..7 a per-draw copy of `m_OffsetViewProjection` (byte-identical to
    /// the global `cb0[29..32]`), so the vertex shader composes `clip = world · OffsetVP` from `cb2`
    /// rather than reading `cb0`. `SetupConstantBuffers` binds `cb0 = m_VPGlobals` but only for globals.
    /// One of three draw kinds is selected from the instance-data flags: a CPU-instanced
    /// [`DrawIndexedInstancedNoMutex`](crate::graphics_engine::draw::DrawIndexedInstancedNoMutex) (instance count a CPU `u16`), the dominant grass path
    /// [`DrawIndexedInstancedIndirectNoMutex`](crate::graphics_engine::draw::DrawIndexedInstancedIndirectNoMutex) (instance count in the type's GPU-only `m_InstDrawParams` args
    /// buffer, populated by the vegetation draw-indirect compute pass), or a non-instanced
    /// [`DrawIndexedNoMutex`](crate::graphics_engine::draw::DrawIndexedNoMutex). The pass is forward-lit: the type's `Setup` binds the clustered-lighting
    /// constant buffer, the light-cluster index texture, GI, reflection, and sun-shadow-cascade
    /// resources to the fragment stage.
    pub unsafe fn Draw(
        &self,
        render_context: *mut crate::graphics_engine::graphics_engine::RenderContext,
        info: *const crate::graphics_engine::render_block::RBIInfo,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *const Self,
                render_context: *mut crate::graphics_engine::graphics_engine::RenderContext,
                info: *const crate::graphics_engine::render_block::RBIInfo,
            ) = ::std::mem::transmute(Self::Draw_ADDRESS);
            f(self as *const Self as _, render_context, info)
        }
    }
    pub const DrawZ_ADDRESS: usize = 0x14012D9B0;
    /// Issues the depth-prepass, shadow, velocity, and reflective-shadow geometry. Stages the same
    /// `cb2` transform as [`Draw`](crate::graphics_engine::render_block::RenderBlockFoliage::Draw) — register 0 the camera-relative world matrix, registers
    /// 4..7 a copy of
    /// [`m_OffsetViewProjection`](crate::graphics_engine::graphics_engine::RenderContext::m_OffsetViewProjection)
    /// — plus the fade/detail scalars at registers 8..10; on the velocity pass
    /// ([`RP_Z_AND_VELOCITY_PASS`](crate::graphics_engine::render_engine::RenderPassId::RP_Z_AND_VELOCITY_PASS)) it
    /// additionally stages the previous frame's offset view-projection at registers 11..14, which the
    /// vertex shader differences against the current one to produce the motion vector. Selects between a
    /// CPU-instanced [`DrawIndexedInstancedNoMutex`](crate::graphics_engine::draw::DrawIndexedInstancedNoMutex),
    /// a GPU-indirect
    /// [`DrawIndexedInstancedIndirectNoMutex`](crate::graphics_engine::draw::DrawIndexedInstancedIndirectNoMutex)
    /// fed by two vertex texture buffers, and a non-instanced
    /// [`DrawIndexedNoMutex`](crate::graphics_engine::draw::DrawIndexedNoMutex), on the same instance-data flags [`Draw`](crate::graphics_engine::render_block::RenderBlockFoliage::Draw) routes on.
    pub unsafe fn DrawZ(
        &self,
        render_context: *mut crate::graphics_engine::graphics_engine::RenderContext,
        info: *const crate::graphics_engine::render_block::RBIInfo,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *const Self,
                render_context: *mut crate::graphics_engine::graphics_engine::RenderContext,
                info: *const crate::graphics_engine::render_block::RBIInfo,
            ) = ::std::mem::transmute(Self::DrawZ_ADDRESS);
            f(self as *const Self as _, render_context, info)
        }
    }
    pub const SetupZ_ADDRESS: usize = 0x14010D450;
    /// The per-block setup for the passes [`DrawZ`](crate::graphics_engine::render_block::RenderBlockFoliage::DrawZ) issues: binds the depth or the
    /// depth-and-velocity vertex program for the draw kind in `sort_id`, with the depth vertex
    /// declaration, on every call, then the block's stream, texture, and index buffer.
    pub unsafe fn SetupZ(
        &self,
        render_context: *mut crate::graphics_engine::graphics_engine::RenderContext,
        sort_id: u64,
        change: u64,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *const Self,
                render_context: *mut crate::graphics_engine::graphics_engine::RenderContext,
                sort_id: u64,
                change: u64,
            ) = ::std::mem::transmute(Self::SetupZ_ADDRESS);
            f(self as *const Self as _, render_context, sort_id, change)
        }
    }
}
impl std::convert::AsRef<RenderBlockFoliage> for RenderBlockFoliage {
    fn as_ref(&self) -> &RenderBlockFoliage {
        self
    }
}
impl std::convert::AsMut<RenderBlockFoliage> for RenderBlockFoliage {
    fn as_mut(&mut self) -> &mut RenderBlockFoliage {
        self
    }
}
#[repr(C, align(8))]
/// The foliage render block *type* (`NGraphicsEngine::CRenderBlockFoliage::CRenderBlockFoliageType`).
/// IDA labels its `Setup` as `CRenderBlockTypeWindow::Setup`; the vtable
/// and body (the wind and interaction parameter upload) identify it.
///
/// `CRenderBlockFactory::PostInitializeFixup3D` allocates it, stores it in the singleton, calls its
/// [`Create`](crate::graphics_engine::render_block::RenderBlockFoliageType::Create), and registers it with the factory.
pub struct RenderBlockFoliageType {
    _field_0: [u8; 544],
    /// The type's vertex declarations: the per-vertex colour, shadow, and reflective-shadow
    /// declarations, then the hardware-instanced counterpart of each in the same order.
    pub m_VertexDeclarations: [*mut crate::graphics_engine::graphics_engine::HVertexDeclaration_t; 6],
    _field_250: [u8; 144],
}
fn _RenderBlockFoliageType_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0x2E0], RenderBlockFoliageType>([0u8; 0x2E0]);
    }
    unreachable!()
}
impl RenderBlockFoliageType {
    pub unsafe fn get() -> Option<&'static mut Self> {
        unsafe {
            let ptr: *mut Self = *(5417825416usize as *mut *mut Self);
            ptr.as_mut()
        }
    }
}
impl RenderBlockFoliageType {
    pub const Create_ADDRESS: usize = 0x140154630;
    /// Creates the type's GPU resources ([`RenderBlockTypeBase::Create`](crate::graphics_engine::render_engine::RenderBlockTypeBase::Create)):
    /// registers an environment-parameter callback that captures the type
    /// ([`EnvironmentGfxManager::RegisterCallbackForParameter`](crate::environment::EnvironmentGfxManager::RegisterCallbackForParameter)),
    /// binds the wind noise texture
    /// ([`TextureCacheGetTexture`](crate::graphics_engine::render_engine::TextureCacheGetTexture)) and
    /// every shader holder through the `ShaderCacheGet*Program` family, creates the six
    /// [`m_VertexDeclarations`](crate::graphics_engine::render_block::RenderBlockFoliageType::m_VertexDeclarations) from element arrays it assembles on its
    /// stack (the three hardware-instanced ones share one per-instance array), creates the sampler
    /// states through [`SetupSamplerState`](crate::graphics_engine::render_block::RenderBlockFoliageType::SetupSamplerState), and latches whether the video
    /// card is one vendor's.
    pub unsafe fn Create(
        &mut self,
        resource_context: *const crate::graphics_engine::render_engine::ResourceContext,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *mut Self,
                resource_context: *const crate::graphics_engine::render_engine::ResourceContext,
            ) = ::std::mem::transmute(Self::Create_ADDRESS);
            f(self as *mut Self as _, resource_context)
        }
    }
    pub const SetupSamplerState_ADDRESS: usize = 0x14010CE90;
    /// Creates the type's sampler states.
    pub unsafe fn SetupSamplerState(
        &mut self,
        resource_context: *const crate::graphics_engine::render_engine::ResourceContext,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *mut Self,
                resource_context: *const crate::graphics_engine::render_engine::ResourceContext,
            ) = ::std::mem::transmute(Self::SetupSamplerState_ADDRESS);
            f(self as *mut Self as _, resource_context)
        }
    }
    pub const SetupConstantBuffers_ADDRESS: usize = 0x14010CB00;
    /// Binds the per-pass constant buffers (the `IRenderBlockType::SetupConstantBuffers` override): `m_VPGlobals` at vertex
    /// `cb0`, a vertex `cb2`, and `m_FPGlobals` at fragment `cb0`.
    pub unsafe fn SetupConstantBuffers(
        &self,
        render_context: *mut crate::graphics_engine::graphics_engine::RenderContext,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *const Self,
                render_context: *mut crate::graphics_engine::graphics_engine::RenderContext,
            ) = ::std::mem::transmute(Self::SetupConstantBuffers_ADDRESS);
            f(self as *const Self as _, render_context)
        }
    }
    pub const Setup_ADDRESS: usize = 0x14012D7A0;
    /// The type-level per-pass setup (the `IRenderBlockType::Setup` override): uploads the vertex wind and
    /// interaction parameters, selects the depth/shadow, reflective-shadow, or colour program
    /// permutations from `m_RenderStatus`, and for the forward-lit colour passes binds the forward
    /// lighting resources ([`LightManager::SetupForwardLightingResources`](crate::graphics_engine::light_manager::LightManager::SetupForwardLightingResources)).
    pub unsafe fn Setup(
        &self,
        render_context: *mut crate::graphics_engine::graphics_engine::RenderContext,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *const Self,
                render_context: *mut crate::graphics_engine::graphics_engine::RenderContext,
            ) = ::std::mem::transmute(Self::Setup_ADDRESS);
            f(self as *const Self as _, render_context)
        }
    }
}
impl std::convert::AsRef<RenderBlockFoliageType> for RenderBlockFoliageType {
    fn as_ref(&self) -> &RenderBlockFoliageType {
        self
    }
}
impl std::convert::AsMut<RenderBlockFoliageType> for RenderBlockFoliageType {
    fn as_mut(&mut self) -> &mut RenderBlockFoliageType {
        self
    }
}
#[repr(C, align(8))]
/// The general model render block (`NGraphicsEngine::CRenderBlockGeneralMkIII`), of the
/// [`RenderBlockTypeGeneralMkIII`](crate::graphics_engine::render_block::RenderBlockTypeGeneralMkIII) type: the block of most buildings and props, of the hand weapons'
/// models, and of the skeletal animated objects' models, whose general blocks the object marks
/// skinned when it initializes (`CSkeletalAnimatedObject::Init`) so that they draw through a bone
/// palette. Neither draw binds the pixel shader: the pass's call to the block's setup does, through
/// [`SetFragmentProgram`](crate::graphics_engine::draw::SetFragmentProgram), so a draw runs with whichever
/// program the setup last bound.
pub struct RenderBlockGeneralMkIII {}
impl RenderBlockGeneralMkIII {
    pub const Draw_ADDRESS: usize = 0x14014DE60;
    /// Draws the block for the colour passes: uploads the instance's constants and, for a skinned
    /// block, each batch's bone palette, and issues the block's draws.
    pub unsafe fn Draw(
        &self,
        rc: *mut crate::graphics_engine::graphics_engine::RenderContext,
        info: *const crate::graphics_engine::render_block::RBIInfo,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *const Self,
                rc: *mut crate::graphics_engine::graphics_engine::RenderContext,
                info: *const crate::graphics_engine::render_block::RBIInfo,
            ) = ::std::mem::transmute(Self::Draw_ADDRESS);
            f(self as *const Self as _, rc, info)
        }
    }
    pub const DrawZ_ADDRESS: usize = 0x1401442C0;
    /// Draws the block for the depth-only and depth-and-velocity passes, with the same constants and
    /// palettes as [`Draw`](crate::graphics_engine::render_block::RenderBlockGeneralMkIII::Draw).
    pub unsafe fn DrawZ(
        &self,
        rc: *mut crate::graphics_engine::graphics_engine::RenderContext,
        info: *const crate::graphics_engine::render_block::RBIInfo,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *const Self,
                rc: *mut crate::graphics_engine::graphics_engine::RenderContext,
                info: *const crate::graphics_engine::render_block::RBIInfo,
            ) = ::std::mem::transmute(Self::DrawZ_ADDRESS);
            f(self as *const Self as _, rc, info)
        }
    }
}
impl std::convert::AsRef<RenderBlockGeneralMkIII> for RenderBlockGeneralMkIII {
    fn as_ref(&self) -> &RenderBlockGeneralMkIII {
        self
    }
}
impl std::convert::AsMut<RenderBlockGeneralMkIII> for RenderBlockGeneralMkIII {
    fn as_mut(&mut self) -> &mut RenderBlockGeneralMkIII {
        self
    }
}
#[repr(C, align(8))]
/// The low-resolution particle compose block: blends the low-resolution particle buffer
/// ([`m_SceneTexture`](crate::graphics_engine::render_block::RenderBlockLRParticleCompose::m_SceneTexture)) over the full-resolution scene with a premultiplied
/// (`ONE`, `INV_SRC_ALPHA`) fullscreen draw, using the paired depth textures for the bilateral
/// edge test. Drawn in
/// [`RP_PARTICLE_LOWRES_OVERLAY`](crate::graphics_engine::render_engine::RenderPassId::RP_PARTICLE_LOWRES_OVERLAY),
/// whose pass the post-effects manager creates beside the one of
/// [`RP_PARTICLE_LOWRES`](crate::graphics_engine::render_engine::RenderPassId::RP_PARTICLE_LOWRES), which draws
/// into the buffer.
pub struct RenderBlockLRParticleCompose {
    _field_0: [u8; 24],
    /// The low-resolution buffer composited over the scene (fragment slot 0). Despite the name, it
    /// holds the low-resolution particle rendering, not the scene.
    pub m_SceneTexture: *mut crate::graphics_engine::texture::Texture,
    /// The low-resolution depth texture (fragment slot 2).
    pub m_LowResDepthTexture: *mut crate::graphics_engine::texture::Texture,
    /// The full-resolution depth texture (fragment slot 1).
    pub m_HighResDepthTexture: *mut crate::graphics_engine::texture::Texture,
}
fn _RenderBlockLRParticleCompose_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0x30], RenderBlockLRParticleCompose>([0u8; 0x30]);
    }
    unreachable!()
}
impl RenderBlockLRParticleCompose {
    pub const Draw_ADDRESS: usize = 0x140112750;
    /// Draws the compose: binds the low-resolution colour and the two depths, enables
    /// premultiplied blending, and issues the fullscreen geometry.
    pub unsafe fn Draw(
        &mut self,
        rc: *mut crate::graphics_engine::graphics_engine::RenderContext,
        info: *const crate::graphics_engine::render_block::RBIInfo,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *mut Self,
                rc: *mut crate::graphics_engine::graphics_engine::RenderContext,
                info: *const crate::graphics_engine::render_block::RBIInfo,
            ) = ::std::mem::transmute(Self::Draw_ADDRESS);
            f(self as *mut Self as _, rc, info)
        }
    }
}
impl std::convert::AsRef<RenderBlockLRParticleCompose> for RenderBlockLRParticleCompose {
    fn as_ref(&self) -> &RenderBlockLRParticleCompose {
        self
    }
}
impl std::convert::AsMut<RenderBlockLRParticleCompose> for RenderBlockLRParticleCompose {
    fn as_mut(&mut self) -> &mut RenderBlockLRParticleCompose {
        self
    }
}
#[repr(C, align(8))]
/// The light-glow render block (`NGraphicsEngine::CRenderBlockLightGlow`, registered name
/// `"LightGlow"`): a screen-space sprite for a point/spot light corona, drawn in
/// `CModelInstanceManager::HaloTransparentPass` (`RP_MODEL_HALO_POST`). The shape is a fixed
/// billboard quad (`SLightGlowVertex`); placement is driven entirely on the CPU. The draw reads the
/// light world position and colour/scale from [`CRBIInfo`](crate::graphics_engine::render_block::RBIInfo), projects it through the render
/// context's translation-bearing view-projection, converts the result to pixel coordinates, and
/// uploads the screen-space sprite corners and scale to vertex constant buffer `cb1` registers 0..4
/// and 5 before issuing a non-instanced [`DrawIndexed`](crate::graphics_engine::draw::DrawIndexed). The sprite's height is a share of the screen's,
/// and its width follows from the render context's display size. Fragment constant `cb1[1]` holds the
/// light's texture coordinate over the whole viewport in `xy` and its depth in `z`: the pixel shader
/// compares the depth buffer about that coordinate with it, and dims the glow by how much is hidden.
pub struct RenderBlockLightGlow {}
impl RenderBlockLightGlow {
    pub const Draw_ADDRESS: usize = 0x14018F220;
    /// Issues the screen-space light-glow sprite. The block's own vertex shader applies the
    /// CPU-staged corners in `cb1` with no further transform, so the sprite position is fixed by the
    /// render context's camera at the moment of this draw.
    pub unsafe fn Draw(
        &self,
        render_context: *mut crate::graphics_engine::graphics_engine::RenderContext,
        info: *const crate::graphics_engine::render_block::RBIInfo,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *const Self,
                render_context: *mut crate::graphics_engine::graphics_engine::RenderContext,
                info: *const crate::graphics_engine::render_block::RBIInfo,
            ) = ::std::mem::transmute(Self::Draw_ADDRESS);
            f(self as *const Self as _, render_context, info)
        }
    }
}
impl std::convert::AsRef<RenderBlockLightGlow> for RenderBlockLightGlow {
    fn as_ref(&self) -> &RenderBlockLightGlow {
        self
    }
}
impl std::convert::AsMut<RenderBlockLightGlow> for RenderBlockLightGlow {
    fn as_mut(&mut self) -> &mut RenderBlockLightGlow {
        self
    }
}
#[repr(C, align(8))]
/// The occluder render block (`NGraphicsEngine::CRenderBlockOccluder`, registered name `"Occluder"`): a
/// unit-cube depth proxy scaled per scene occluder, injected once per frame into
/// [`RP_Z_OCCLUDERS`](crate::graphics_engine::render_engine::RenderPassId::RP_Z_OCCLUDERS) to prime the main camera depth buffer so later Z and G-buffer passes early-Z reject
/// occluded geometry. Depth-only (null fragment program), and write-only: nothing reads the primed
/// depth back on the CPU. The CPU software-occlusion system consumes the same occluder source data
/// through its own path and is not fed by this GPU depth pass.
pub struct RenderBlockOccluder {}
impl RenderBlockOccluder {
    pub const DrawZ_ADDRESS: usize = 0x14017DFA0;
    /// Issues the occluder-box depth geometry. The non-instanced path bakes
    /// `WVP = (world - camera_offset) · m_OffsetViewProjection` (via
    /// [`CalculateOffsetWorldViewProjectionMatrix`](crate::graphics_engine::render_pass::CalculateOffsetWorldViewProjectionMatrix))
    /// into vertex `cb1`
    /// registers 0..3, register 4 a depth bias, then [`DrawIndexed`](crate::graphics_engine::draw::DrawIndexed) per box. The instanced path
    /// (`gfx.occluders.use_instancing`) instead reads the global `m_VPGlobals` view-projection at `cb0`
    /// with per-instance world rows from a vertex stream and issues one [`DrawIndexedInstanced`](crate::graphics_engine::draw::DrawIndexedInstanced).
    /// `Draw`/`Setup` tail-call this and its `SetupZ`.
    pub unsafe fn DrawZ(
        &self,
        render_context: *mut crate::graphics_engine::graphics_engine::RenderContext,
        info: *const crate::graphics_engine::render_block::RBIInfo,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *const Self,
                render_context: *mut crate::graphics_engine::graphics_engine::RenderContext,
                info: *const crate::graphics_engine::render_block::RBIInfo,
            ) = ::std::mem::transmute(Self::DrawZ_ADDRESS);
            f(self as *const Self as _, render_context, info)
        }
    }
}
impl std::convert::AsRef<RenderBlockOccluder> for RenderBlockOccluder {
    fn as_ref(&self) -> &RenderBlockOccluder {
        self
    }
}
impl std::convert::AsMut<RenderBlockOccluder> for RenderBlockOccluder {
    fn as_mut(&mut self) -> &mut RenderBlockOccluder {
        self
    }
}
#[repr(C, align(8))]
/// A particle render block (`CRenderBlockParticle`): the billboards of one emitter.
pub struct RenderBlockParticle {
    _field_0: [u8; 456],
    /// What the block draws, which also decides its pass.
    pub m_Flags: crate::graphics_engine::render_block::ParticleBlockFlags,
    _field_1cc: [u8; 4],
}
fn _RenderBlockParticle_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0x1D0], RenderBlockParticle>([0u8; 0x1D0]);
    }
    unreachable!()
}
impl RenderBlockParticle {
    pub const Draw_ADDRESS: usize = 0x140491720;
    /// Draws the billboards. For a [`FLARE`](crate::graphics_engine::render_block::ParticleBlockFlags::FLARE) it first projects the source
    /// through the render context's view-projection, draws nothing when that lies behind the camera, and
    /// uploads the place as fragment constant `cb1[0]`: the texture coordinate over the whole viewport in
    /// `xy`, and the depth in `z`. The pixel shader compares the depth buffer about that coordinate with
    /// it, and dims the whole flare by how much of its source is hidden.
    pub unsafe fn Draw(
        &self,
        render_context: *mut crate::graphics_engine::graphics_engine::RenderContext,
        info: *const crate::graphics_engine::render_block::RBIInfo,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *const Self,
                render_context: *mut crate::graphics_engine::graphics_engine::RenderContext,
                info: *const crate::graphics_engine::render_block::RBIInfo,
            ) = ::std::mem::transmute(Self::Draw_ADDRESS);
            f(self as *const Self as _, render_context, info)
        }
    }
}
impl std::convert::AsRef<RenderBlockParticle> for RenderBlockParticle {
    fn as_ref(&self) -> &RenderBlockParticle {
        self
    }
}
impl std::convert::AsMut<RenderBlockParticle> for RenderBlockParticle {
    fn as_mut(&mut self) -> &mut RenderBlockParticle {
        self
    }
}
#[repr(C, align(8))]
/// A prop's render block (`CRenderBlockProp`, type name `"Prop"`, a
/// [`RenderBlock`](crate::graphics_engine::render_pass::RenderBlock)), such as the red fuel barrel's and those
/// of the large cargo boxes. Its type has no outline program, so in the two outline-effect passes it is
/// drawn as in any other, neither grown nor in the outline's colour.
pub struct RenderBlockProp {
    _field_0: [u8; 8],
    pub m_Vertices: *mut ::std::ffi::c_void,
    /// Null for a block drawn without indices.
    pub m_Indices: *mut ::std::ffi::c_void,
    _field_18: [u8; 508],
    /// The scale of the packed vertex positions, which every draw multiplies the instance's transform by.
    pub m_Scale: f32,
    _field_218: [u8; 40],
    /// The most triangles a draw issues.
    pub m_DrawPrimitiveRange: u32,
    _field_244: [u8; 4],
}
fn _RenderBlockProp_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0x248], RenderBlockProp>([0u8; 0x248]);
    }
    unreachable!()
}
impl RenderBlockProp {
    pub const Draw_ADDRESS: usize = 0x1401909C0;
    /// Draws the block with what its `Setup` bound: sets the constants of the pass, the world matrix among
    /// them, and issues one draw.
    pub unsafe fn Draw(
        &self,
        rc: *mut crate::graphics_engine::graphics_engine::RenderContext,
        info: *const crate::graphics_engine::render_block::RBIInfo,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *const Self,
                rc: *mut crate::graphics_engine::graphics_engine::RenderContext,
                info: *const crate::graphics_engine::render_block::RBIInfo,
            ) = ::std::mem::transmute(Self::Draw_ADDRESS);
            f(self as *const Self as _, rc, info)
        }
    }
}
impl std::convert::AsRef<RenderBlockProp> for RenderBlockProp {
    fn as_ref(&self) -> &RenderBlockProp {
        self
    }
}
impl std::convert::AsMut<RenderBlockProp> for RenderBlockProp {
    fn as_mut(&mut self) -> &mut RenderBlockProp {
        self
    }
}
#[repr(C, align(8))]
/// The road-junction render block (`NGraphicsEngine::CRenderBlockRoadJunction`).
pub struct RenderBlockRoadJunction {}
impl RenderBlockRoadJunction {
    pub const Setup_ADDRESS: usize = 0x14016C420;
    /// The per-block setup (`IRenderBlock::Setup`). Binds the forward lighting resources through
    /// [`LightManager::SetupForwardLightingResources`](crate::graphics_engine::light_manager::LightManager::SetupForwardLightingResources).
    pub unsafe fn Setup(
        &self,
        render_context: *mut crate::graphics_engine::graphics_engine::RenderContext,
        sort_id: u64,
        change: u64,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *const Self,
                render_context: *mut crate::graphics_engine::graphics_engine::RenderContext,
                sort_id: u64,
                change: u64,
            ) = ::std::mem::transmute(Self::Setup_ADDRESS);
            f(self as *const Self as _, render_context, sort_id, change)
        }
    }
}
impl std::convert::AsRef<RenderBlockRoadJunction> for RenderBlockRoadJunction {
    fn as_ref(&self) -> &RenderBlockRoadJunction {
        self
    }
}
impl std::convert::AsMut<RenderBlockRoadJunction> for RenderBlockRoadJunction {
    fn as_mut(&mut self) -> &mut RenderBlockRoadJunction {
        self
    }
}
#[repr(C, align(8))]
/// The screen-space ambient-occlusion render block. Its `Draw` reconstructs view-space position from
/// depth via [`Matrix4::PerspectiveFovInverse`](crate::types::math::Matrix4) and carries a temporal history
/// across frames, indexed by a counter the block advances per invocation.
pub struct RenderBlockSSAO {}
impl RenderBlockSSAO {
    pub const Draw_ADDRESS: usize = 0x140190E80;
    /// Draws the ambient-occlusion pass, reconstructing from depth and accumulating into the
    /// temporal history.
    ///
    /// One call runs five phases, each binding its own render setup, and they do not share a
    /// resolution: the [`SSAOPass`](crate::graphics_engine::ssao::SSAOPass) sizes its depth targets at the
    /// render resolution scaled by `m_Resolution` and its occlusion and history targets at half that
    /// again, while the final composite goes to the full-resolution scene target.
    ///
    /// 1. A linear-depth pack into the current slot of the depth targets, followed by a whole-texture
    ///    mip generation over it (the targets carry five mip levels).
    /// 2. The occlusion generation into the first of the two occlusion targets, reconstructing
    ///    view-space position from the packed depth using the render context's own projection terms
    ///    and an inverse-transpose of its camera transform -- not through
    ///    [`Matrix4::PerspectiveFovInverse`](types::math::Matrix4).
    /// 3. A separable bilateral blur, when the pass's blur flag is set: two draws ping-ponging between
    ///    the two occlusion targets, so the blurred result ends up back in the first. Neither draw is
    ///    idempotent -- each reads and writes the same pair of textures.
    /// 4. The temporal resolve, when [`m_EnableTemporalFilter`](crate::graphics_engine::ssao::SSAOPass) is
    ///    set, into the current slot of the history targets, sampling the previous slot. This is the
    ///    only phase that calls [`Matrix4::PerspectiveFovInverse`](types::math::Matrix4), uploading the
    ///    composed clip-to-world basis as vertex constants 1..4 of constant buffer 2. Unless the pass
    ///    is on its first frame it is preceded by a second separable blur pair, over the previous
    ///    history slot.
    /// 5. The composite into the alpha channel of the scene target (colour mask 8, depth test on),
    ///    outside the temporal branch: with the temporal filter on it samples the history slot the
    ///    resolve just wrote and is followed by the inlined history advance, and with it off it
    ///    samples the blurred occlusion target and nothing advances.
    pub unsafe fn Draw(
        &self,
        rc: *mut crate::graphics_engine::graphics_engine::RenderContext,
        info: *const crate::graphics_engine::render_block::RBIInfo,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *const Self,
                rc: *mut crate::graphics_engine::graphics_engine::RenderContext,
                info: *const crate::graphics_engine::render_block::RBIInfo,
            ) = ::std::mem::transmute(Self::Draw_ADDRESS);
            f(self as *const Self as _, rc, info)
        }
    }
}
impl std::convert::AsRef<RenderBlockSSAO> for RenderBlockSSAO {
    fn as_ref(&self) -> &RenderBlockSSAO {
        self
    }
}
impl std::convert::AsMut<RenderBlockSSAO> for RenderBlockSSAO {
    fn as_mut(&mut self) -> &mut RenderBlockSSAO {
        self
    }
}
#[repr(C, align(8))]
/// The screen-space decal render block (`NGraphicsEngine::CRenderBlockSSDecal`): one projected decal
/// box, drawn with the permutations set up by [`RenderBlockTypeSSDecal`](crate::graphics_engine::render_block::RenderBlockTypeSSDecal).
pub struct RenderBlockSSDecal {}
impl RenderBlockSSDecal {
    pub const Draw_ADDRESS: usize = 0x14017FD40;
    /// Stages the decal's own constants and issues its box geometry as a single [`DrawIndexed`](crate::graphics_engine::draw::DrawIndexed).
    ///
    /// On the vertex side it bakes the instance's offset world-view-projection at slot 1 registers
    /// 0..3 and the decal's orthonormal box basis at registers 4..7. On the fragment side it stages
    /// the decal's colour, fade, and masking tuning at slot 1 registers 4..11, and at **register 12**
    /// the screen-space UV scale the render context carries — the factor that maps a `[0, 1]` viewport
    /// UV onto the used region of the shared scene depth texture, which the permutations multiply
    /// their reconstruction UV by before sampling it. It also sets the colour mask from the decal's
    /// own channel flags.
    ///
    /// The depth→view-space basis this consumes is whatever
    /// [`RenderBlockTypeSSDecal::Setup`](crate::graphics_engine::render_block::RenderBlockTypeSSDecal::Setup) staged for the pass; nothing
    /// here restages it.
    pub unsafe fn Draw(
        &self,
        rc: *mut crate::graphics_engine::graphics_engine::RenderContext,
        info: *const crate::graphics_engine::render_block::RBIInfo,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *const Self,
                rc: *mut crate::graphics_engine::graphics_engine::RenderContext,
                info: *const crate::graphics_engine::render_block::RBIInfo,
            ) = ::std::mem::transmute(Self::Draw_ADDRESS);
            f(self as *const Self as _, rc, info)
        }
    }
}
impl std::convert::AsRef<RenderBlockSSDecal> for RenderBlockSSDecal {
    fn as_ref(&self) -> &RenderBlockSSDecal {
        self
    }
}
impl std::convert::AsMut<RenderBlockSSDecal> for RenderBlockSSDecal {
    fn as_mut(&mut self) -> &mut RenderBlockSSDecal {
        self
    }
}
#[repr(C, align(8))]
/// The screen-space reflection render block. Its `Draw` reconstructs world position from depth via
/// [`Matrix4::PerspectiveFovInverse`](crate::types::math::Matrix4) and ray-marches a scene colour capture
/// taken earlier in the frame. Its settings and targets are its pass's
/// ([`ScreenSpaceReflectionPass`](crate::graphics_engine::render_pass::ScreenSpaceReflectionPass)), which the
/// list entry it is drawn from points at.
pub struct RenderBlockScreenSpaceReflection {}
impl RenderBlockScreenSpaceReflection {
    pub const Draw_ADDRESS: usize = 0x140191E10;
    /// Draws the screen-space reflection pass.
    ///
    /// One call runs, in order: a scene-colour capture draw; the ray-march draw, which is the only
    /// phase that calls [`Matrix4::PerspectiveFovInverse`](crate::types::math::Matrix4) (uploaded as vertex
    /// constants 1..4) and which writes the block's reflection-colour and reflection-alpha targets
    /// through a stencil test; and then a separable blur of those two targets, on one of two mutually
    /// exclusive paths selected by [`m_ComputeBlur`](crate::graphics_engine::render_pass::ScreenSpaceReflectionPass::m_ComputeBlur).
    ///
    /// The pixel-shader path is two fullscreen draws ping-ponging the colour/alpha pair against a
    /// second pair, so the blurred result lands back in the first pair. The compute path is two
    /// [`Dispatch`](crate::graphics_engine::draw::Dispatch) calls over the same two pairs, running the
    /// `screenspacereflectionblur` compute program (thread group 256x1x1):
    ///
    /// - The first blurs horizontally, dispatched `ceil(width / 256)` by `height` groups.
    /// - The second blurs vertically, dispatched `ceil(height / 256)` by `width` groups, with the
    ///   source and destination pairs exchanged so the result again ends up in the first pair.
    ///
    /// [`m_WorkingWidth`](crate::graphics_engine::render_pass::ScreenSpaceReflectionPass::m_WorkingWidth) and [`m_WorkingHeight`](crate::graphics_engine::render_pass::ScreenSpaceReflectionPass::m_WorkingHeight) are the
    /// block's own working resolution. They are
    /// also uploaded as `x` and `y` of compute constant 0, whose `w` is the axis flag that tells the
    /// program which way to blur (1.0 horizontal, 0.0 vertical) by transposing its thread-id-to-texel
    /// mapping; there is no origin or offset term in either constant buffer, and the program addresses
    /// its textures directly by `SV_DispatchThreadID`, so the region it covers is always the whole
    /// texture from texel zero. `z` of that constant is the gloss threshold below which a texel is
    /// copied through unblurred.
    ///
    /// The blur kernel is a bilateral one over up to 13 taps, `-6..+6` texels along the blur axis,
    /// weighted down by the linear-depth difference to the centre texel and truncated to as few as 3
    /// taps as gloss rises. Its reach across the texture is therefore 6 texels, and the compute path
    /// stages that halo through group-shared memory (a 256-wide tile plus a 6-texel skirt on each
    /// side, clamped to the texture bounds).
    pub unsafe fn Draw(
        &self,
        rc: *mut crate::graphics_engine::graphics_engine::RenderContext,
        info: *const crate::graphics_engine::render_block::RBIInfo,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *const Self,
                rc: *mut crate::graphics_engine::graphics_engine::RenderContext,
                info: *const crate::graphics_engine::render_block::RBIInfo,
            ) = ::std::mem::transmute(Self::Draw_ADDRESS);
            f(self as *const Self as _, rc, info)
        }
    }
}
impl std::convert::AsRef<RenderBlockScreenSpaceReflection>
for RenderBlockScreenSpaceReflection {
    fn as_ref(&self) -> &RenderBlockScreenSpaceReflection {
        self
    }
}
impl std::convert::AsMut<RenderBlockScreenSpaceReflection>
for RenderBlockScreenSpaceReflection {
    fn as_mut(&mut self) -> &mut RenderBlockScreenSpaceReflection {
        self
    }
}
#[repr(C, align(8))]
/// The screen-space subsurface-scattering render block for skin. Its `Draw` reconstructs from depth
/// via [`Matrix4::PerspectiveFovInverse`](crate::types::math::Matrix4) and blurs the lit skin in screen
/// space.
pub struct RenderBlockScreenSpaceSubSurfaceSkin {
    _field_0: [u8; 24],
    /// Selects the draw path: the single-draw path when set, the full diffusion chain when clear.
    pub m_DrawMode: u8,
    _field_19: [u8; 7],
}
fn _RenderBlockScreenSpaceSubSurfaceSkin_size_check() {
    unsafe {
        ::std::mem::transmute::<
            [u8; 0x20],
            RenderBlockScreenSpaceSubSurfaceSkin,
        >([0u8; 0x20]);
    }
    unreachable!()
}
impl RenderBlockScreenSpaceSubSurfaceSkin {
    pub const Draw_ADDRESS: usize = 0x140192D60;
    /// Draws the subsurface-scattering pass, on one of two mutually exclusive paths selected by
    /// [`m_DrawMode`](crate::graphics_engine::render_block::RenderBlockScreenSpaceSubSurfaceSkin::m_DrawMode): a single-draw path, and the full diffusion chain (a
    /// screen-space gather into the SSS targets, then six separable blur draws ping-ponging between
    /// them). Each path builds the depth-reconstruction basis with exactly one
    /// [`Matrix4::PerspectiveFovInverse`](crate::types::math::Matrix4) call, before its first render-setup
    /// bind, and uploads it as vertex constants 1..4.
    pub unsafe fn Draw(
        &self,
        rc: *mut crate::graphics_engine::graphics_engine::RenderContext,
        info: *const crate::graphics_engine::render_block::RBIInfo,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *const Self,
                rc: *mut crate::graphics_engine::graphics_engine::RenderContext,
                info: *const crate::graphics_engine::render_block::RBIInfo,
            ) = ::std::mem::transmute(Self::Draw_ADDRESS);
            f(self as *const Self as _, rc, info)
        }
    }
}
impl std::convert::AsRef<RenderBlockScreenSpaceSubSurfaceSkin>
for RenderBlockScreenSpaceSubSurfaceSkin {
    fn as_ref(&self) -> &RenderBlockScreenSpaceSubSurfaceSkin {
        self
    }
}
impl std::convert::AsMut<RenderBlockScreenSpaceSubSurfaceSkin>
for RenderBlockScreenSpaceSubSurfaceSkin {
    fn as_mut(&mut self) -> &mut RenderBlockScreenSpaceSubSurfaceSkin {
        self
    }
}
#[repr(C, align(8))]
/// The light-beam render block (`NGraphicsEngine::CRenderBlockSpotLightCone`): the visible cone of a spot
/// light, drawn in
/// [`RP_SPOTLIGHT_VOLUMETRICS`](crate::graphics_engine::render_engine::RenderPassId::RP_SPOTLIGHT_VOLUMETRICS)
/// at half the scene's size while
/// [`enable_low_res_spot_light_volume`](crate::graphics_engine::light_manager::get_enable_low_res_spot_light_volume)
/// is set.
pub struct RenderBlockSpotLightCone {}
impl RenderBlockSpotLightCone {
    pub const Draw_ADDRESS: usize = 0x1401827D0;
    /// Draws the cone, with everything it needs of the camera taken from the render context:
    /// [`m_ViewProjectionF`](crate::graphics_engine::graphics_engine::RenderContext::m_ViewProjectionF) places its
    /// vertices through vertex `cb1` registers 0..3,
    /// [`m_RenderCameraPosition`](crate::graphics_engine::graphics_engine::RenderContext::m_RenderCameraPosition)
    /// in the cone's own space goes to fragment `cb1[4]`, and the cone's transform through
    /// [`m_View`](crate::graphics_engine::graphics_engine::RenderContext::m_View) to fragment `cb1` registers
    /// 6..9. The pixel shader follows the ray from the camera through the cone, and ends it at the depth
    /// buffer. A camera inside the cone draws its far side without a depth test, and one outside its near
    /// side with one.
    pub unsafe fn Draw(
        &self,
        render_context: *mut crate::graphics_engine::graphics_engine::RenderContext,
        info: *const crate::graphics_engine::render_block::RBIInfo,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *const Self,
                render_context: *mut crate::graphics_engine::graphics_engine::RenderContext,
                info: *const crate::graphics_engine::render_block::RBIInfo,
            ) = ::std::mem::transmute(Self::Draw_ADDRESS);
            f(self as *const Self as _, render_context, info)
        }
    }
}
impl std::convert::AsRef<RenderBlockSpotLightCone> for RenderBlockSpotLightCone {
    fn as_ref(&self) -> &RenderBlockSpotLightCone {
        self
    }
}
impl std::convert::AsMut<RenderBlockSpotLightCone> for RenderBlockSpotLightCone {
    fn as_mut(&mut self) -> &mut RenderBlockSpotLightCone {
        self
    }
}
#[repr(C, align(8))]
/// A base VolumetricTerrain render block instance (`CRenderBlockTerrain`): one per terrain tile/sector.
pub struct RenderBlockTerrain {}
impl RenderBlockTerrain {
    pub const Setup_ADDRESS: usize = 0x14032B6D0;
    /// The per-block colour-pass setup (`IRenderBlock::Setup`): binds the tessellation programs,
    /// including the hull program [`HullClipType`](crate::graphics_engine::render_block::RenderBlockTerrain::HullClipType) selects.
    pub unsafe fn Setup(
        &self,
        render_context: *mut crate::graphics_engine::graphics_engine::RenderContext,
        sort_id: u64,
        change: u64,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *const Self,
                render_context: *mut crate::graphics_engine::graphics_engine::RenderContext,
                sort_id: u64,
                change: u64,
            ) = ::std::mem::transmute(Self::Setup_ADDRESS);
            f(self as *const Self as _, render_context, sort_id, change)
        }
    }
    pub const SetupZ_ADDRESS: usize = 0x14032B4D0;
    /// The per-block depth-pass setup (`IRenderBlock::SetupZ`), selecting the hull program the same
    /// way as [`Setup`](crate::graphics_engine::render_block::RenderBlockTerrain::Setup).
    pub unsafe fn SetupZ(
        &self,
        render_context: *mut crate::graphics_engine::graphics_engine::RenderContext,
        sort_id: u64,
        change: u64,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *const Self,
                render_context: *mut crate::graphics_engine::graphics_engine::RenderContext,
                sort_id: u64,
                change: u64,
            ) = ::std::mem::transmute(Self::SetupZ_ADDRESS);
            f(self as *const Self as _, render_context, sort_id, change)
        }
    }
    pub const Draw_ADDRESS: usize = 0x14032BB80;
    /// Issues the tile's tessellated geometry. The depth prepass and the colour pass both draw through
    /// this entry.
    pub unsafe fn Draw(
        &self,
        render_context: *mut crate::graphics_engine::graphics_engine::RenderContext,
        info: *const crate::graphics_engine::render_block::RBIInfo,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *const Self,
                render_context: *mut crate::graphics_engine::graphics_engine::RenderContext,
                info: *const crate::graphics_engine::render_block::RBIInfo,
            ) = ::std::mem::transmute(Self::Draw_ADDRESS);
            f(self as *const Self as _, render_context, info)
        }
    }
    pub const DrawZ_ADDRESS: usize = 0x14032BB70;
    /// The depth-only draw entry (`IRenderBlock::DrawZ`); compiled to an empty
    /// function.
    pub unsafe fn DrawZ(
        &self,
        render_context: *mut crate::graphics_engine::graphics_engine::RenderContext,
        info: *const crate::graphics_engine::render_block::RBIInfo,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *const Self,
                render_context: *mut crate::graphics_engine::graphics_engine::RenderContext,
                info: *const crate::graphics_engine::render_block::RBIInfo,
            ) = ::std::mem::transmute(Self::DrawZ_ADDRESS);
            f(self as *const Self as _, render_context, info)
        }
    }
    pub const UpdateSortID_ADDRESS: usize = 0x1410C9090;
    /// Rebuilds the block's sort identifier from the camera translation. Called by the base terrain
    /// patch system's per-patch update fragment (`TerrainPatchUpdate`).
    pub unsafe fn UpdateSortID(
        &mut self,
        camera_translation: *const crate::types::math::Vector3,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *mut Self,
                camera_translation: *const crate::types::math::Vector3,
            ) = ::std::mem::transmute(Self::UpdateSortID_ADDRESS);
            f(self as *mut Self as _, camera_translation)
        }
    }
    pub const UpdateAlpha_ADDRESS: usize = 0x14032BED0;
    /// Advances the tile's LOD-blend alpha by `delta` when LOD blending is enabled, then updates the
    /// global terrain mask ([`UpdateGlobalMask`](crate::graphics_engine::render_block::RenderBlockTerrain::UpdateGlobalMask)).
    pub unsafe fn UpdateAlpha(&mut self, delta: f32) {
        unsafe {
            let f: unsafe extern "system" fn(this: *mut Self, delta: f32) = ::std::mem::transmute(
                Self::UpdateAlpha_ADDRESS,
            );
            f(self as *mut Self as _, delta)
        }
    }
    pub const SetAlpha_ADDRESS: usize = 0x14032BF40;
    /// Sets the tile's LOD-blend alpha and fade direction, then updates the global terrain mask.
    pub unsafe fn SetAlpha(&mut self, alpha: f32, dir: f32) {
        unsafe {
            let f: unsafe extern "system" fn(this: *mut Self, alpha: f32, dir: f32) = ::std::mem::transmute(
                Self::SetAlpha_ADDRESS,
            );
            f(self as *mut Self as _, alpha, dir)
        }
    }
    pub const UpdateGlobalMask_ADDRESS: usize = 0x14032BDB0;
    /// Writes the tile's value into the global terrain visibility mask that the LOD-clip hull
    /// programs sample.
    pub unsafe fn UpdateGlobalMask(&self, val: u8) {
        unsafe {
            let f: unsafe extern "system" fn(this: *const Self, val: u8) = ::std::mem::transmute(
                Self::UpdateGlobalMask_ADDRESS,
            );
            f(self as *const Self as _, val)
        }
    }
    pub const HullClipType_ADDRESS: usize = 0x14032B450;
    /// Returns the hull-clip type that selects the hull program `Setup`, `SetupZ`, and `Draw` bind
    /// (`m_HullProgram[clip + 4*scheme]`). The result is always
    /// [`TERRAIN_HULL_CLIP_DISABLED`](crate::graphics_engine::render_block::TerrainHullClipType::TERRAIN_HULL_CLIP_DISABLED),
    /// [`TERRAIN_HULL_CLIP_BETWEEN_LODS`](crate::graphics_engine::render_block::TerrainHullClipType::TERRAIN_HULL_CLIP_BETWEEN_LODS), or
    /// [`TERRAIN_HULL_CLIP_UNDER_WATER`](crate::graphics_engine::render_block::TerrainHullClipType::TERRAIN_HULL_CLIP_UNDER_WATER).
    ///
    /// The LOD clip's hull samples the global terrain mask (the `VisibilityMask` texture bound from
    /// `SGlobalRBTerrainContext`) at the patch's four corners. When every corner reads below 0.05, a
    /// finer-LOD tile has fully faded in over that footprint, and the hull zeroes the tessellation
    /// factors, which discards the patch. The water clip discards patches below the cached water
    /// level when the camera is above water. The disabled clip discards nothing.
    ///
    /// Tiles above the base LOD (`m_PatchLOD > 9`) always resolve to the LOD clip. Base-LOD tiles
    /// resolve to the water clip when the tile is at the context's high-detail LOD and the camera is
    /// above water, or when the render context's
    /// [`m_RenderStatus`](crate::graphics_engine::graphics_engine::RenderContext::m_RenderStatus) carries
    /// [`RENDERSTATUS_REFLECTIONS`](crate::graphics_engine::render_pass::RenderStatus::RENDERSTATUS_REFLECTIONS).
    /// Otherwise they resolve to the disabled clip. The exception is that base-LOD tiles also resolve
    /// to the LOD clip when `CWaterPatchManager::m_EnableWaterRenderPass` is clear. The same
    /// selection runs in every pass (depth prepass and color alike).
    pub unsafe fn HullClipType(
        &self,
        render_context: *mut crate::graphics_engine::graphics_engine::RenderContext,
    ) -> crate::graphics_engine::render_block::TerrainHullClipType {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *const Self,
                render_context: *mut crate::graphics_engine::graphics_engine::RenderContext,
            ) -> crate::graphics_engine::render_block::TerrainHullClipType = ::std::mem::transmute(
                Self::HullClipType_ADDRESS,
            );
            f(self as *const Self as _, render_context)
        }
    }
}
impl std::convert::AsRef<RenderBlockTerrain> for RenderBlockTerrain {
    fn as_ref(&self) -> &RenderBlockTerrain {
        self
    }
}
impl std::convert::AsMut<RenderBlockTerrain> for RenderBlockTerrain {
    fn as_mut(&mut self) -> &mut RenderBlockTerrain {
        self
    }
}
#[repr(C, align(8))]
/// The terrain detail render block (`NGraphicsEngine::CTerrainRenderBlockDetail`, engine name
/// "TerrainDetail"): the procedurally-generated detail rock skin — cliff walls, cave ceilings, and
/// near-field rock detail scattered on the base terrain. Its vertices/indices/texels are produced
/// each frame by the compute pipeline in the sibling terrain-setup block into shared structured
/// buffers, and drawn GPU-indirect via a single [`DrawIndexedInstancedIndirect`](crate::graphics_engine::draw::DrawIndexedInstancedIndirect) (the colour pass runs
/// plain vertex+fragment, no tessellation). The vertex shader reads a patch-local vertex and
/// transforms it by a CPU-baked `cb1` (vertex slot 1) whose rows are `T_patch · m_OffsetViewProjection`,
/// where `T_patch` translates by the patch origin expressed relative to the camera; the resulting
/// clip is the standard `m_OffsetViewProjection · (world - m_CameraPosition)`. `cb1` is staged by the
/// block's per-patch `Setup` (via [`SetVertexProgramConstants`](crate::graphics_engine::draw::SetVertexProgramConstants) on vertex slot 1) immediately before
/// each `Draw`.
pub struct RenderBlockTerrainDetail {
    _field_0: [u8; 48],
    /// The patch origin's world X. The vertices are patch-local in X relative to this; the baked `cb1`
    /// folds `(m_WorldPatchX - m_CameraPosition.x)` into its translation row.
    pub m_WorldPatchX: f32,
    /// The patch origin's world Z (see `m_WorldPatchX`).
    pub m_WorldPatchZ: f32,
    _field_38: [u8; 8],
    /// The patch's index into the terrain setup type's detail draw list.
    pub m_DetailPatchIndex: i32,
    /// The patch's detail LOD (0 or 1), the minor index into the detail draw list.
    pub m_DetailLod: i32,
}
fn _RenderBlockTerrainDetail_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0x48], RenderBlockTerrainDetail>([0u8; 0x48]);
    }
    unreachable!()
}
impl RenderBlockTerrainDetail {
    pub const Draw_ADDRESS: usize = 0x140326050;
    /// Issues the colour-pass draw: a single
    /// [`DrawInstancedIndirect`](crate::graphics_engine::draw::DrawInstancedIndirect) over the
    /// compute-generated detail geometry, reading its arguments from the 16-byte slot
    /// `m_DetailLod + 2 * m_DetailPatchIndex` of
    /// [`RenderBlockTypeTerrainSetup::m_DetailDrawList`](crate::graphics_engine::render_block::RenderBlockTypeTerrainSetup::m_DetailDrawList), using the `cb1` transform staged by `Setup`.
    pub unsafe fn Draw(
        &mut self,
        ctx: *mut crate::graphics_engine::graphics_engine::RenderContext,
        info: *const crate::graphics_engine::render_block::RBIInfo,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *mut Self,
                ctx: *mut crate::graphics_engine::graphics_engine::RenderContext,
                info: *const crate::graphics_engine::render_block::RBIInfo,
            ) = ::std::mem::transmute(Self::Draw_ADDRESS);
            f(self as *mut Self as _, ctx, info)
        }
    }
}
impl std::convert::AsRef<RenderBlockTerrainDetail> for RenderBlockTerrainDetail {
    fn as_ref(&self) -> &RenderBlockTerrainDetail {
        self
    }
}
impl std::convert::AsMut<RenderBlockTerrainDetail> for RenderBlockTerrainDetail {
    fn as_mut(&mut self) -> &mut RenderBlockTerrainDetail {
        self
    }
}
#[repr(C, align(8))]
/// One volumetric-terrain patch instance (`NGraphicsEngine::CRenderBlockTerrainPatch`): the
/// per-patch render block the terrain patch system enqueues onto the terrain basemesh passes, one
/// per quadtree patch. Partial: only the placement and sort fields are mapped.
pub struct RenderBlockTerrainPatch {
    _field_0: [u8; 200],
    /// The patch's world-space placement origin. Together with
    /// [`m_Size`](crate::graphics_engine::render_block::RenderBlockTerrainPatch::m_Size) it spans the patch's footprint; the patch's
    /// 512 m tile indices ([`m_TileX`](crate::graphics_engine::render_block::RenderBlockTerrainPatch::m_TileX)) derive from the same
    /// placement.
    pub m_Position: crate::types::math::Vector3,
    /// The patch's world-space side length (quadtree level dependent).
    pub m_Size: f32,
    /// The patch's quadtree LOD level.
    pub m_PatchLOD: u16,
    _field_da: [u8; 6],
    /// The patch's 512 m world tile X index (offset by half the 32,768 m world).
    pub m_TileX: i16,
    /// The patch's 512 m world tile Z index.
    pub m_TileZ: i16,
    _field_e4: [u8; 12],
    /// The block's sort identifier, rebuilt per frame by
    /// [`UpdateSortID`](crate::graphics_engine::render_block::RenderBlockTerrainPatch::UpdateSortID): bits 32..47 carry the squared
    /// camera tile distance (in 512 m tiles), bits 61+ a tessellation/LOD class, and the low 32
    /// bits the block pointer. The block's `GetSortID` returns it verbatim, so terrain patches
    /// sort by tessellation class, then tile distance.
    pub m_SortID: u64,
}
fn _RenderBlockTerrainPatch_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0xF8], RenderBlockTerrainPatch>([0u8; 0xF8]);
    }
    unreachable!()
}
impl RenderBlockTerrainPatch {
    pub const UpdateSortID_ADDRESS: usize = 0x1410CA030;
    /// Rebuilds [`m_SortID`](crate::graphics_engine::render_block::RenderBlockTerrainPatch::m_SortID) from the camera translation:
    /// recomputes the camera-relative tile deltas and packs the squared tile distance and
    /// tessellation class. Called by the terrain patch system's per-frame update.
    pub unsafe fn UpdateSortID(
        &mut self,
        camera_translation: *const crate::types::math::Vector3,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *mut Self,
                camera_translation: *const crate::types::math::Vector3,
            ) = ::std::mem::transmute(Self::UpdateSortID_ADDRESS);
            f(self as *mut Self as _, camera_translation)
        }
    }
    pub const Draw_ADDRESS: usize = 0x14032E540;
    /// Issues the patch's geometry for the active render pass, keyed on
    /// [`m_ActiveRenderPass`](crate::graphics_engine::graphics_engine::RenderContext::m_ActiveRenderPass):
    ///
    /// - The near tessellating passes,
    ///   [`RP_TERRAINPATCH_BASEMESH_TESSELLATE_NEAR`](crate::graphics_engine::render_engine::RenderPassId::RP_TERRAINPATCH_BASEMESH_TESSELLATE_NEAR)
    ///   and [`RP_TERRAINPATCH_BASEMESH_NEAR`](crate::graphics_engine::render_engine::RenderPassId::RP_TERRAINPATCH_BASEMESH_NEAR),
    ///   draw GPU-indirect via
    ///   [`DrawInstancedIndirect`](crate::graphics_engine::draw::DrawInstancedIndirect). The per-patch
    ///   instance count comes from the terrain patch system's GPU compute output, so no instance count
    ///   is known CPU-side. Each stages a one-`float4` control constant on vertex slot 3
    ///   (`{ m_DetailPatchIndex, mode, 0, 0 }`, with `mode` 2 for the tessellating pass and 3 for the
    ///   other) and binds the shared global detail index/vertex texture buffers before the indirect
    ///   draw.
    /// - [`RP_TERRAINPATCH_BASEMESH_TESSELLATE_FAR`](crate::graphics_engine::render_engine::RenderPassId::RP_TERRAINPATCH_BASEMESH_TESSELLATE_FAR)
    ///   and [`RP_TERRAINPATCH_BASEMESH_TESSELLATE_COLOR`](crate::graphics_engine::render_engine::RenderPassId::RP_TERRAINPATCH_BASEMESH_TESSELLATE_COLOR)
    ///   draw the tail index range (`[m_SplitIndex, m_IndexCount)`) with a plain [`DrawIndexed`](crate::graphics_engine::draw::DrawIndexed).
    ///   [`RP_TERRAINPATCH_BASEMESH_FAR`](crate::graphics_engine::render_engine::RenderPassId::RP_TERRAINPATCH_BASEMESH_FAR)
    ///   and [`RP_TERRAINPATCH_BASEMESH_COLOR`](crate::graphics_engine::render_engine::RenderPassId::RP_TERRAINPATCH_BASEMESH_COLOR)
    ///   draw the head range (`[0, m_SplitIndex)`). The split partitions the patch's index buffer
    ///   between the two families.
    /// - [`PRE_RP_REFLECTION_MESH`](crate::graphics_engine::render_engine::RenderPassId::PRE_RP_REFLECTION_MESH)
    ///   and the reflective-shadow passes
    ///   ([`PRE_RP_SHADOW_REFLECTIVE_SUN_NEAR`](crate::graphics_engine::render_engine::RenderPassId::PRE_RP_SHADOW_REFLECTIVE_SUN_NEAR),
    ///   [`PRE_RP_SHADOW_REFLECTIVE_SUN_FAR`](crate::graphics_engine::render_engine::RenderPassId::PRE_RP_SHADOW_REFLECTIVE_SUN_FAR),
    ///   and [`PRE_RP_SHADOW_REFLECTIVE_CAMERA`](crate::graphics_engine::render_engine::RenderPassId::PRE_RP_SHADOW_REFLECTIVE_CAMERA))
    ///   draw the full index range with a plain [`DrawIndexed`](crate::graphics_engine::draw::DrawIndexed).
    /// - Any other pass returns without drawing.
    ///
    /// The vertex transform for every path is the global view-projection: the type-level
    /// `SetupConstantBuffers` binds `m_VPGlobals` at vertex `cb0` (the rows carrying
    /// [`m_OffsetViewProjection`](crate::graphics_engine::graphics_engine::RenderContext::m_OffsetViewProjection)),
    /// and the per-patch streamed constant buffer at vertex `cb1`; the tessellating passes additionally
    /// carry `m_OffsetViewProjection` in the hull/domain constants baked once per frame.
    pub unsafe fn Draw(
        &self,
        render_context: *mut crate::graphics_engine::graphics_engine::RenderContext,
        info: *const crate::graphics_engine::render_block::RBIInfo,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *const Self,
                render_context: *mut crate::graphics_engine::graphics_engine::RenderContext,
                info: *const crate::graphics_engine::render_block::RBIInfo,
            ) = ::std::mem::transmute(Self::Draw_ADDRESS);
            f(self as *const Self as _, render_context, info)
        }
    }
}
impl std::convert::AsRef<RenderBlockTerrainPatch> for RenderBlockTerrainPatch {
    fn as_ref(&self) -> &RenderBlockTerrainPatch {
        self
    }
}
impl std::convert::AsMut<RenderBlockTerrainPatch> for RenderBlockTerrainPatch {
    fn as_mut(&mut self) -> &mut RenderBlockTerrainPatch {
        self
    }
}
#[repr(C, align(8))]
/// The additive fog-volume render block *type* (the
/// `NGraphicsEngine::CRenderBlockAddFogVolume::CRenderBlockTypeAddFogVolume` singleton, type name
/// `"AddFogVolume"`): the shared vertex/fragment programs, unit vertex buffer, and sampler for the
/// additive fog-volume blocks that `CFogManager` draws through its own render passes.
///
/// This type is never registered. `CRenderBlockAddFogVolume::InitType` constructs it, stores it in
/// this singleton, calls its `Create`, and returns without calling `CRenderBlockFactory::AddType`.
/// Its only caller is the `CFogManager` constructor, which does not register it either. The type
/// therefore never enters the global
/// [`RenderBlockTypeRegistry`](crate::graphics_engine::render_engine::RenderBlockTypeRegistry), and a walk
/// of the registry does not reach it. `CRenderPass::DoDraw` still dispatches its `IsEnabled` through
/// the vtable exactly as it does for a registered type. This singleton is the only way to reach it.
/// See [`RenderBlockTypeParticle`](crate::graphics_engine::render_block::RenderBlockTypeParticle), which is unregistered in the same way.
pub struct RenderBlockTypeAddFogVolume {
    pub base: crate::graphics_engine::render_engine::RenderBlockTypeBase,
    _field_8: [u8; 88],
}
fn _RenderBlockTypeAddFogVolume_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0x60], RenderBlockTypeAddFogVolume>([0u8; 0x60]);
    }
    unreachable!()
}
impl RenderBlockTypeAddFogVolume {
    pub unsafe fn get() -> Option<&'static mut Self> {
        unsafe {
            let ptr: *mut Self = *(5417825232usize as *mut *mut Self);
            ptr.as_mut()
        }
    }
}
impl RenderBlockTypeAddFogVolume {
    pub fn vftable(
        &self,
    ) -> *const crate::graphics_engine::render_engine::RenderBlockTypeBaseVftable {
        self.base.vftable()
            as *const crate::graphics_engine::render_engine::RenderBlockTypeBaseVftable
    }
    /// Creates the type's GPU resources (shaders, buffers) against the given
    /// `SResourceContext`. Each type's `RegisterType` calls this at startup with the render
    /// engine's own resource context.
    pub unsafe fn Create(
        &mut self,
        resource_context: *mut crate::graphics_engine::render_engine::ResourceContext,
    ) {
        unsafe {
            let f = (&raw const (*self.vftable()).Create).read();
            f(self as *mut Self as _, resource_context)
        }
    }
    /// Destroys the type's GPU resources.
    pub unsafe fn Destroy(
        &mut self,
        resource_context: *mut crate::graphics_engine::render_engine::ResourceContext,
    ) {
        unsafe {
            let f = (&raw const (*self.vftable()).Destroy).read();
            f(self as *mut Self as _, resource_context)
        }
    }
    /// Recreates the type's GPU resources against the given `SResourceContext`.
    /// `CRenderEngine::RecreateRenderBlockTypes` calls this on every registered type with the
    /// render engine's own resource context (the settings-change path). Several types,
    /// including the terrain setup types, implement it as a no-op; for those, only
    /// [`Destroy`](crate::graphics_engine::render_block::RenderBlockTypeAddFogVolume::Destroy) followed by [`Create`](crate::graphics_engine::render_block::RenderBlockTypeAddFogVolume::Create) rebuilds the resources.
    pub unsafe fn Recreate(
        &mut self,
        resource_context: *mut crate::graphics_engine::render_engine::ResourceContext,
    ) {
        unsafe {
            let f = (&raw const (*self.vftable()).Recreate).read();
            f(self as *mut Self as _, resource_context)
        }
    }
    /// Returns the type's display name (e.g. `"VolumetricTerrain"`, `"TerrainPatch"`).
    pub unsafe fn GetTypeName(&self) -> *const u8 {
        unsafe {
            let f = (&raw const (*self.vftable()).GetTypeName).read();
            f(self as *const Self as _)
        }
    }
    /// Returns the type's name hash (the registry sort key).
    pub unsafe fn GetHash(&self) -> u32 {
        unsafe {
            let f = (&raw const (*self.vftable()).GetHash).read();
            f(self as *const Self as _)
        }
    }
    /// Whether render passes draw blocks of this type: `CRenderPass::DoDraw` dispatches this
    /// per type run (vtable slot [`IsEnabled`](crate::graphics_engine::render_block::RenderBlockTypeAddFogVolume::IsEnabled)) and skips every block whose
    /// type reports disabled. The base implementation is compiled to a
    /// constant `true`.
    pub unsafe fn IsEnabled(&self) -> bool {
        unsafe {
            let f = (&raw const (*self.vftable()).IsEnabled).read();
            f(self as *const Self as _)
        }
    }
    /// Enables drawing of this type's blocks. The base implementation is
    /// compiled to a no-op (the enabled flag was optimized out).
    pub unsafe fn Enable(&mut self) {
        unsafe {
            let f = (&raw const (*self.vftable()).Enable).read();
            f(self as *mut Self as _)
        }
    }
    /// Disables drawing of this type's blocks. The base implementation is
    /// compiled to a no-op (the enabled flag was optimized out), so a type's
    /// [`IsEnabled`](crate::graphics_engine::render_block::RenderBlockTypeAddFogVolume::IsEnabled) implementation alone decides whether its blocks draw.
    pub unsafe fn Disable(&mut self) {
        unsafe {
            let f = (&raw const (*self.vftable()).Disable).read();
            f(self as *mut Self as _)
        }
    }
}
impl std::convert::AsRef<crate::graphics_engine::render_engine::RenderBlockTypeBase>
for RenderBlockTypeAddFogVolume {
    fn as_ref(&self) -> &crate::graphics_engine::render_engine::RenderBlockTypeBase {
        &self.base
    }
}
impl std::convert::AsMut<crate::graphics_engine::render_engine::RenderBlockTypeBase>
for RenderBlockTypeAddFogVolume {
    fn as_mut(
        &mut self,
    ) -> &mut crate::graphics_engine::render_engine::RenderBlockTypeBase {
        &mut self.base
    }
}
impl std::convert::AsRef<RenderBlockTypeAddFogVolume> for RenderBlockTypeAddFogVolume {
    fn as_ref(&self) -> &RenderBlockTypeAddFogVolume {
        self
    }
}
impl std::convert::AsMut<RenderBlockTypeAddFogVolume> for RenderBlockTypeAddFogVolume {
    fn as_mut(&mut self) -> &mut RenderBlockTypeAddFogVolume {
        self
    }
}
#[repr(C, align(8))]
/// The atmospheric-scattering render block type object: the scattering LUT textures and the
/// sky-lighting SH coefficient targets the block's compute pass writes each frame (in
/// `PRE_RP_SKY_LIGHTING`) and every downstream material shader samples as the sky-light term
/// (fragment slots `0x16`--`0x18`).
pub struct RenderBlockTypeAtmosphericScattering {
    _field_0: [u8; 384],
    /// The atmospheric transmittance LUT (compute slot 0).
    pub m_TransmittanceTexture: *mut crate::graphics_engine::texture::Texture,
    _field_188: [u8; 32],
    /// The atmospheric irradiance LUT (compute slot 1).
    pub m_IrradianceTexture: *mut crate::graphics_engine::texture::Texture,
    _field_1b0: [u8; 32],
    /// The atmospheric in-scattering LUT (compute slot 2).
    pub m_InscatteringTexture: *mut crate::graphics_engine::texture::Texture,
    _field_1d8: [u8; 136],
    /// The sky-lighting SH red-coefficient texture (fragment slot `0x16`).
    pub m_SHLightingRedCoeffs: *mut crate::graphics_engine::texture::Texture,
    /// The sky-lighting SH green-coefficient texture (fragment slot `0x17`).
    pub m_SHLightingGreenCoeffs: *mut crate::graphics_engine::texture::Texture,
    /// The sky-lighting SH blue-coefficient texture (fragment slot `0x18`).
    pub m_SHLightingBlueCoeffs: *mut crate::graphics_engine::texture::Texture,
}
fn _RenderBlockTypeAtmosphericScattering_size_check() {
    unsafe {
        ::std::mem::transmute::<
            [u8; 0x278],
            RenderBlockTypeAtmosphericScattering,
        >([0u8; 0x278]);
    }
    unreachable!()
}
impl RenderBlockTypeAtmosphericScattering {}
impl std::convert::AsRef<RenderBlockTypeAtmosphericScattering>
for RenderBlockTypeAtmosphericScattering {
    fn as_ref(&self) -> &RenderBlockTypeAtmosphericScattering {
        self
    }
}
impl std::convert::AsMut<RenderBlockTypeAtmosphericScattering>
for RenderBlockTypeAtmosphericScattering {
    fn as_mut(&mut self) -> &mut RenderBlockTypeAtmosphericScattering {
        self
    }
}
#[repr(C, align(8))]
/// The `RenderBlockBavariumShield` render block *type* (`NGraphicsEngine::CRenderBlockBavariumShield::CRenderBlockTypeBavariumShield`).
pub struct RenderBlockTypeBavariumShield {}
impl RenderBlockTypeBavariumShield {
    pub const Setup_ADDRESS: usize = 0x140103750;
    /// The type-level per-pass setup (the `IRenderBlockType::Setup` override). Binds the forward lighting
    /// resources through
    /// [`LightManager::SetupForwardLightingResources`](crate::graphics_engine::light_manager::LightManager::SetupForwardLightingResources).
    pub unsafe fn Setup(
        &self,
        render_context: *mut crate::graphics_engine::graphics_engine::RenderContext,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *const Self,
                render_context: *mut crate::graphics_engine::graphics_engine::RenderContext,
            ) = ::std::mem::transmute(Self::Setup_ADDRESS);
            f(self as *const Self as _, render_context)
        }
    }
}
impl std::convert::AsRef<RenderBlockTypeBavariumShield>
for RenderBlockTypeBavariumShield {
    fn as_ref(&self) -> &RenderBlockTypeBavariumShield {
        self
    }
}
impl std::convert::AsMut<RenderBlockTypeBavariumShield>
for RenderBlockTypeBavariumShield {
    fn as_mut(&mut self) -> &mut RenderBlockTypeBavariumShield {
        self
    }
}
#[repr(C, align(8))]
/// The `RenderBlockBuildingJC3` render block *type* (`NGraphicsEngine::CRenderBlockBuildingJC3::CRenderBlockTypeBuildingJC3`).
pub struct RenderBlockTypeBuildingJC3 {}
impl RenderBlockTypeBuildingJC3 {
    pub const Setup_ADDRESS: usize = 0x1401044C0;
    /// The type-level per-pass setup (the `IRenderBlockType::Setup` override). Binds the forward lighting
    /// resources through
    /// [`LightManager::SetupForwardLightingResources`](crate::graphics_engine::light_manager::LightManager::SetupForwardLightingResources).
    pub unsafe fn Setup(
        &self,
        render_context: *mut crate::graphics_engine::graphics_engine::RenderContext,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *const Self,
                render_context: *mut crate::graphics_engine::graphics_engine::RenderContext,
            ) = ::std::mem::transmute(Self::Setup_ADDRESS);
            f(self as *const Self as _, render_context)
        }
    }
}
impl std::convert::AsRef<RenderBlockTypeBuildingJC3> for RenderBlockTypeBuildingJC3 {
    fn as_ref(&self) -> &RenderBlockTypeBuildingJC3 {
        self
    }
}
impl std::convert::AsMut<RenderBlockTypeBuildingJC3> for RenderBlockTypeBuildingJC3 {
    fn as_mut(&mut self) -> &mut RenderBlockTypeBuildingJC3 {
        self
    }
}
#[repr(C, align(8))]
/// The `RenderBlockCarLight` render block *type* (`NGraphicsEngine::CRenderBlockCarLight::CRenderBlockTypeCarLight`).
pub struct RenderBlockTypeCarLight {}
impl RenderBlockTypeCarLight {
    pub const Setup_ADDRESS: usize = 0x140105B90;
    /// The type-level per-pass setup (the `IRenderBlockType::Setup` override). Binds the forward lighting
    /// resources through
    /// [`LightManager::SetupForwardLightingResources`](crate::graphics_engine::light_manager::LightManager::SetupForwardLightingResources).
    pub unsafe fn Setup(
        &self,
        render_context: *mut crate::graphics_engine::graphics_engine::RenderContext,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *const Self,
                render_context: *mut crate::graphics_engine::graphics_engine::RenderContext,
            ) = ::std::mem::transmute(Self::Setup_ADDRESS);
            f(self as *const Self as _, render_context)
        }
    }
}
impl std::convert::AsRef<RenderBlockTypeCarLight> for RenderBlockTypeCarLight {
    fn as_ref(&self) -> &RenderBlockTypeCarLight {
        self
    }
}
impl std::convert::AsMut<RenderBlockTypeCarLight> for RenderBlockTypeCarLight {
    fn as_mut(&mut self) -> &mut RenderBlockTypeCarLight {
        self
    }
}
#[repr(C, align(8))]
/// The `RenderBlockCarPaintMM` render block *type* (`NGraphicsEngine::CRenderBlockCarPaintMM::CRenderBlockTypeCarPaintMM`).
pub struct RenderBlockTypeCarPaintMM {}
impl RenderBlockTypeCarPaintMM {
    pub const Setup_ADDRESS: usize = 0x140106DB0;
    /// The type-level per-pass setup (the `IRenderBlockType::Setup` override). Binds the forward lighting
    /// resources through
    /// [`LightManager::SetupForwardLightingResources`](crate::graphics_engine::light_manager::LightManager::SetupForwardLightingResources).
    pub unsafe fn Setup(
        &self,
        render_context: *mut crate::graphics_engine::graphics_engine::RenderContext,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *const Self,
                render_context: *mut crate::graphics_engine::graphics_engine::RenderContext,
            ) = ::std::mem::transmute(Self::Setup_ADDRESS);
            f(self as *const Self as _, render_context)
        }
    }
}
impl std::convert::AsRef<RenderBlockTypeCarPaintMM> for RenderBlockTypeCarPaintMM {
    fn as_ref(&self) -> &RenderBlockTypeCarPaintMM {
        self
    }
}
impl std::convert::AsMut<RenderBlockTypeCarPaintMM> for RenderBlockTypeCarPaintMM {
    fn as_mut(&mut self) -> &mut RenderBlockTypeCarPaintMM {
        self
    }
}
#[repr(C, align(8))]
/// The fog-volume render block *type* (the
/// `NGraphicsEngine::CRenderBlockFogVolume::CRenderBlockTypeFogVolume` singleton): owns the froxel
/// volumetric-fog textures and recreates them when the scene render resolution changes. It also holds
/// the shaders, render setups, samplers, and tweak attributes that
/// [`RenderBlockFogVolume::Draw`](crate::graphics_engine::render_block::RenderBlockFogVolume::Draw) reads.
pub struct RenderBlockTypeFogVolume {
    _field_0: [u8; 200],
    /// The fog the upsample writes and
    /// [`RP_FOG_VOLUME_APPLY`](crate::graphics_engine::render_engine::RenderPassId::RP_FOG_VOLUME_APPLY) adds to
    /// the scene, at [`m_HiResTextureWidth`](crate::graphics_engine::render_block::RenderBlockTypeFogVolume::m_HiResTextureWidth) by
    /// [`m_HiResTextureHeight`](crate::graphics_engine::render_block::RenderBlockTypeFogVolume::m_HiResTextureHeight).
    pub m_UpsampledTexture: *mut crate::graphics_engine::texture::Texture,
    /// The fog the generation writes, at half that size.
    pub m_GeneratedTexture: *mut crate::graphics_engine::texture::Texture,
    _field_d8: [u8; 80],
    /// The full-resolution fog target width, in pixels, latched from the last
    /// [`ResizeTextures`](crate::graphics_engine::render_block::RenderBlockTypeFogVolume::ResizeTextures) call.
    pub m_HiResTextureWidth: u32,
    /// The full-resolution fog target height, in pixels; see
    /// [`m_HiResTextureWidth`](crate::graphics_engine::render_block::RenderBlockTypeFogVolume::m_HiResTextureWidth).
    pub m_HiResTextureHeight: u32,
    /// How sharply the upsample stops at a step in the depth: a texel of the fog counts for one less this
    /// times how much further or nearer it is than the pixel, as a share of the pixel's distance.
    pub m_EdgeSharpness: f32,
    /// Whether the block draws anything.
    pub m_Enabled: bool,
    _field_135: [u8; 3],
}
fn _RenderBlockTypeFogVolume_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0x138], RenderBlockTypeFogVolume>([0u8; 0x138]);
    }
    unreachable!()
}
impl RenderBlockTypeFogVolume {
    pub unsafe fn get() -> Option<&'static mut Self> {
        unsafe {
            let ptr: *mut Self = *(5417825408usize as *mut *mut Self);
            ptr.as_mut()
        }
    }
}
impl RenderBlockTypeFogVolume {
    pub const ResizeTextures_ADDRESS: usize = 0x14010C5A0;
    /// Recreates the fog-volume textures for a `width` x `height` render target: the full-resolution
    /// `fogvolume_texture_0` colour target and its volume texture, plus a coarse volumetric-depth
    /// buffer that is resized to *half* of `width` x `height`. Invoked from the graphics engine's
    /// registered resolution-change callback, so it re-runs whenever the scene render targets are
    /// recreated (a resolution change), not per frame.
    pub unsafe fn ResizeTextures(&mut self, width: u32, height: u32) -> bool {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *mut Self,
                width: u32,
                height: u32,
            ) -> bool = ::std::mem::transmute(Self::ResizeTextures_ADDRESS);
            f(self as *mut Self as _, width, height)
        }
    }
}
impl std::convert::AsRef<RenderBlockTypeFogVolume> for RenderBlockTypeFogVolume {
    fn as_ref(&self) -> &RenderBlockTypeFogVolume {
        self
    }
}
impl std::convert::AsMut<RenderBlockTypeFogVolume> for RenderBlockTypeFogVolume {
    fn as_mut(&mut self) -> &mut RenderBlockTypeFogVolume {
        self
    }
}
#[repr(C, align(8))]
/// The `RenderBlockGeneral` render block *type* (`NGraphicsEngine::CRenderBlockGeneral::CRenderBlockTypeGeneral`).
///
/// Its outline program draws a model grown along its normals and in one colour, for
/// [`RP_OUTLINE_EFFECT`](crate::graphics_engine::render_engine::RenderPassId::RP_OUTLINE_EFFECT) and
/// [`RP_OUTLINE_EFFECT_NO_DEPTH`](crate::graphics_engine::render_engine::RenderPassId::RP_OUTLINE_EFFECT_NO_DEPTH).
/// Of the vertex it reads the position and the packed normal, which a [`RenderBlockProp`](crate::graphics_engine::render_block::RenderBlockProp) lays out
/// alike. Its constants are, in the second vertex buffer, the world matrix and then a row whose second
/// component is the thickness, as a share of the distance from the centre of the view to its edge, and
/// in the second fragment buffer the colour.
pub struct RenderBlockTypeGeneral {
    pub base: crate::graphics_engine::render_engine::RenderBlockTypeBase,
    _field_8: [u8; 720],
    /// The vertex shader of an outline (`GeneralOutline`).
    pub m_VertexShaderOutline: *mut crate::graphics_engine::graphics_engine::HVertexProgram_t,
    _field_2e0: [u8; 136],
    /// The pixel shader of an outline (`Outline`).
    pub m_FragmentShaderOutline: *mut crate::graphics_engine::draw::HFragmentProgram_t,
    _field_370: [u8; 144],
}
fn _RenderBlockTypeGeneral_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0x400], RenderBlockTypeGeneral>([0u8; 0x400]);
    }
    unreachable!()
}
impl RenderBlockTypeGeneral {
    pub unsafe fn get() -> Option<&'static mut Self> {
        unsafe {
            let ptr: *mut Self = *(5417825456usize as *mut *mut Self);
            ptr.as_mut()
        }
    }
}
impl RenderBlockTypeGeneral {
    pub fn vftable(
        &self,
    ) -> *const crate::graphics_engine::render_engine::RenderBlockTypeBaseVftable {
        self.base.vftable()
            as *const crate::graphics_engine::render_engine::RenderBlockTypeBaseVftable
    }
    pub const Setup_ADDRESS: usize = 0x14010E950;
    /// The type-level per-pass setup (the `IRenderBlockType::Setup` override). Binds the forward lighting
    /// resources through
    /// [`LightManager::SetupForwardLightingResources`](crate::graphics_engine::light_manager::LightManager::SetupForwardLightingResources).
    pub unsafe fn Setup(
        &self,
        render_context: *mut crate::graphics_engine::graphics_engine::RenderContext,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *const Self,
                render_context: *mut crate::graphics_engine::graphics_engine::RenderContext,
            ) = ::std::mem::transmute(Self::Setup_ADDRESS);
            f(self as *const Self as _, render_context)
        }
    }
    /// Creates the type's GPU resources (shaders, buffers) against the given
    /// `SResourceContext`. Each type's `RegisterType` calls this at startup with the render
    /// engine's own resource context.
    pub unsafe fn Create(
        &mut self,
        resource_context: *mut crate::graphics_engine::render_engine::ResourceContext,
    ) {
        unsafe {
            let f = (&raw const (*self.vftable()).Create).read();
            f(self as *mut Self as _, resource_context)
        }
    }
    /// Destroys the type's GPU resources.
    pub unsafe fn Destroy(
        &mut self,
        resource_context: *mut crate::graphics_engine::render_engine::ResourceContext,
    ) {
        unsafe {
            let f = (&raw const (*self.vftable()).Destroy).read();
            f(self as *mut Self as _, resource_context)
        }
    }
    /// Recreates the type's GPU resources against the given `SResourceContext`.
    /// `CRenderEngine::RecreateRenderBlockTypes` calls this on every registered type with the
    /// render engine's own resource context (the settings-change path). Several types,
    /// including the terrain setup types, implement it as a no-op; for those, only
    /// [`Destroy`](crate::graphics_engine::render_block::RenderBlockTypeAddFogVolume::Destroy) followed by [`Create`](crate::graphics_engine::render_block::RenderBlockTypeAddFogVolume::Create) rebuilds the resources.
    pub unsafe fn Recreate(
        &mut self,
        resource_context: *mut crate::graphics_engine::render_engine::ResourceContext,
    ) {
        unsafe {
            let f = (&raw const (*self.vftable()).Recreate).read();
            f(self as *mut Self as _, resource_context)
        }
    }
    /// Returns the type's display name (e.g. `"VolumetricTerrain"`, `"TerrainPatch"`).
    pub unsafe fn GetTypeName(&self) -> *const u8 {
        unsafe {
            let f = (&raw const (*self.vftable()).GetTypeName).read();
            f(self as *const Self as _)
        }
    }
    /// Returns the type's name hash (the registry sort key).
    pub unsafe fn GetHash(&self) -> u32 {
        unsafe {
            let f = (&raw const (*self.vftable()).GetHash).read();
            f(self as *const Self as _)
        }
    }
    /// Whether render passes draw blocks of this type: `CRenderPass::DoDraw` dispatches this
    /// per type run (vtable slot [`IsEnabled`](crate::graphics_engine::render_block::RenderBlockTypeAddFogVolume::IsEnabled)) and skips every block whose
    /// type reports disabled. The base implementation is compiled to a
    /// constant `true`.
    pub unsafe fn IsEnabled(&self) -> bool {
        unsafe {
            let f = (&raw const (*self.vftable()).IsEnabled).read();
            f(self as *const Self as _)
        }
    }
    /// Enables drawing of this type's blocks. The base implementation is
    /// compiled to a no-op (the enabled flag was optimized out).
    pub unsafe fn Enable(&mut self) {
        unsafe {
            let f = (&raw const (*self.vftable()).Enable).read();
            f(self as *mut Self as _)
        }
    }
    /// Disables drawing of this type's blocks. The base implementation is
    /// compiled to a no-op (the enabled flag was optimized out), so a type's
    /// [`IsEnabled`](crate::graphics_engine::render_block::RenderBlockTypeAddFogVolume::IsEnabled) implementation alone decides whether its blocks draw.
    pub unsafe fn Disable(&mut self) {
        unsafe {
            let f = (&raw const (*self.vftable()).Disable).read();
            f(self as *mut Self as _)
        }
    }
}
impl RenderBlockTypeGeneral {
    /// How far an outline reaches at the full
    /// [`OUTLINE_THICKNESS_COLOR`](crate::graphics_engine::render_block::RBIInfo::OUTLINE_THICKNESS_COLOR), by the measure of its program.
    pub const OUTLINE_REACH: f32 = 0.75;
}
impl std::convert::AsRef<crate::graphics_engine::render_engine::RenderBlockTypeBase>
for RenderBlockTypeGeneral {
    fn as_ref(&self) -> &crate::graphics_engine::render_engine::RenderBlockTypeBase {
        &self.base
    }
}
impl std::convert::AsMut<crate::graphics_engine::render_engine::RenderBlockTypeBase>
for RenderBlockTypeGeneral {
    fn as_mut(
        &mut self,
    ) -> &mut crate::graphics_engine::render_engine::RenderBlockTypeBase {
        &mut self.base
    }
}
impl std::convert::AsRef<RenderBlockTypeGeneral> for RenderBlockTypeGeneral {
    fn as_ref(&self) -> &RenderBlockTypeGeneral {
        self
    }
}
impl std::convert::AsMut<RenderBlockTypeGeneral> for RenderBlockTypeGeneral {
    fn as_mut(&mut self) -> &mut RenderBlockTypeGeneral {
        self
    }
}
#[repr(C, align(8))]
/// The `RenderBlockGeneralJC3` render block *type* (`NGraphicsEngine::CRenderBlockGeneralJC3::CRenderBlockTypeGeneralJC3`).
pub struct RenderBlockTypeGeneralJC3 {}
impl RenderBlockTypeGeneralJC3 {
    pub const Setup_ADDRESS: usize = 0x14010F8A0;
    /// The type-level per-pass setup (the `IRenderBlockType::Setup` override). Binds the forward lighting
    /// resources through
    /// [`LightManager::SetupForwardLightingResources`](crate::graphics_engine::light_manager::LightManager::SetupForwardLightingResources).
    pub unsafe fn Setup(
        &self,
        render_context: *mut crate::graphics_engine::graphics_engine::RenderContext,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *const Self,
                render_context: *mut crate::graphics_engine::graphics_engine::RenderContext,
            ) = ::std::mem::transmute(Self::Setup_ADDRESS);
            f(self as *const Self as _, render_context)
        }
    }
}
impl std::convert::AsRef<RenderBlockTypeGeneralJC3> for RenderBlockTypeGeneralJC3 {
    fn as_ref(&self) -> &RenderBlockTypeGeneralJC3 {
        self
    }
}
impl std::convert::AsMut<RenderBlockTypeGeneralJC3> for RenderBlockTypeGeneralJC3 {
    fn as_mut(&mut self) -> &mut RenderBlockTypeGeneralJC3 {
        self
    }
}
#[repr(C, align(8))]
/// The `RenderBlockGeneralMaskedJC3` render block *type* (`NGraphicsEngine::CRenderBlockGeneralMaskedJC3::CRenderBlockTypeGeneralMaskedJC3`).
pub struct RenderBlockTypeGeneralMaskedJC3 {}
impl RenderBlockTypeGeneralMaskedJC3 {
    pub const Setup_ADDRESS: usize = 0x140110160;
    /// The type-level per-pass setup (the `IRenderBlockType::Setup` override). Binds the forward lighting
    /// resources through
    /// [`LightManager::SetupForwardLightingResources`](crate::graphics_engine::light_manager::LightManager::SetupForwardLightingResources).
    pub unsafe fn Setup(
        &self,
        render_context: *mut crate::graphics_engine::graphics_engine::RenderContext,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *const Self,
                render_context: *mut crate::graphics_engine::graphics_engine::RenderContext,
            ) = ::std::mem::transmute(Self::Setup_ADDRESS);
            f(self as *const Self as _, render_context)
        }
    }
}
impl std::convert::AsRef<RenderBlockTypeGeneralMaskedJC3>
for RenderBlockTypeGeneralMaskedJC3 {
    fn as_ref(&self) -> &RenderBlockTypeGeneralMaskedJC3 {
        self
    }
}
impl std::convert::AsMut<RenderBlockTypeGeneralMaskedJC3>
for RenderBlockTypeGeneralMaskedJC3 {
    fn as_mut(&mut self) -> &mut RenderBlockTypeGeneralMaskedJC3 {
        self
    }
}
#[repr(C, align(8))]
/// The `RenderBlockGeneralMkIII` render block *type* (`NGraphicsEngine::CRenderBlockGeneralMkIII::CRenderBlockTypeGeneralMkIII`,
/// type name `GeneralMkIII`): the static and dynamic model block of most buildings and props.
/// `CRenderBlockGeneralMkIII::InitType` allocates it, stores it in the singleton, calls its
/// [`Create`](crate::graphics_engine::render_block::RenderBlockTypeGeneralMkIII::Create), and registers it. It derives from
/// [`RenderBlockTypeBase`](crate::graphics_engine::render_engine::RenderBlockTypeBase), whose vtable slots it
/// overrides with the functions bound here; the base is not mapped as a region so that those can be
/// called directly.
///
/// The vertex declarations are indexed by vertex permutation (the `HW_INSTANCED` permutations among
/// them take theirs from [`CreateVertexDeclarationInstanced`](crate::graphics_engine::graphics_engine::CreateVertexDeclarationInstanced));
/// several entries alias another entry's handle rather than owning one.
pub struct RenderBlockTypeGeneralMkIII {
    _field_0: [u8; 5792],
    /// The colour passes' declarations.
    pub m_VertexDeclaration: [*mut crate::graphics_engine::graphics_engine::HVertexDeclaration_t; 6],
    /// The hardware-instanced declarations of the depth-and-velocity pass.
    pub m_VertexDeclarationHWInstancingVelocity: [[*mut crate::graphics_engine::graphics_engine::HVertexDeclaration_t; 2]; 2],
    /// The depth-only passes' declarations.
    pub m_VertexDeclarationDepth: [*mut crate::graphics_engine::graphics_engine::HVertexDeclaration_t; 6],
    /// The alpha-tested depth-only passes' declarations.
    pub m_VertexDeclarationDepthAlphaTest: [*mut crate::graphics_engine::graphics_engine::HVertexDeclaration_t; 6],
    _field_1750: [u8; 424],
}
fn _RenderBlockTypeGeneralMkIII_size_check() {
    unsafe {
        ::std::mem::transmute::<
            [u8; 0x18F8],
            RenderBlockTypeGeneralMkIII,
        >([0u8; 0x18F8]);
    }
    unreachable!()
}
impl RenderBlockTypeGeneralMkIII {
    pub unsafe fn get() -> Option<&'static mut Self> {
        unsafe {
            let ptr: *mut Self = *(5417825480usize as *mut *mut Self);
            ptr.as_mut()
        }
    }
}
impl RenderBlockTypeGeneralMkIII {
    pub const Create_ADDRESS: usize = 0x140158C40;
    /// Creates the type's GPU resources ([`RenderBlockTypeBase::Create`](crate::graphics_engine::render_engine::RenderBlockTypeBase::Create)),
    /// in this order and with no other side effects: binds the wind noise texture through
    /// [`TextureCacheGetTexture`](crate::graphics_engine::render_engine::TextureCacheGetTexture), resets the
    /// tuning fields, reads the video card info, acquires the shader holders through
    /// [`LoadShaders`](crate::graphics_engine::render_block::RenderBlockTypeGeneralMkIII::LoadShaders), builds every vertex declaration from element arrays it
    /// assembles on its stack (reading each declaration's vertex program from the holders) through
    /// [`CreateVertexDeclaration`](crate::graphics_engine::graphics_engine::CreateVertexDeclaration) and
    /// [`CreateVertexDeclarationInstanced`](crate::graphics_engine::graphics_engine::CreateVertexDeclarationInstanced),
    /// creates the sampler states through [`CreateSamplerStates`](crate::graphics_engine::render_block::RenderBlockTypeGeneralMkIII::CreateSamplerStates), and
    /// creates the identity skinning palette through
    /// [`CreateConstantBuffer`](crate::graphics_engine::graphics_engine::CreateConstantBuffer). Every result is
    /// stored in `self`.
    pub unsafe fn Create(
        &mut self,
        resource_context: *const crate::graphics_engine::render_engine::ResourceContext,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *mut Self,
                resource_context: *const crate::graphics_engine::render_engine::ResourceContext,
            ) = ::std::mem::transmute(Self::Create_ADDRESS);
            f(self as *mut Self as _, resource_context)
        }
    }
    pub const LoadShaders_ADDRESS: usize = 0x140156AD0;
    /// Acquires every vertex and fragment program holder of the type from the resource context's
    /// shader cache.
    pub unsafe fn LoadShaders(
        &mut self,
        resource_context: *const crate::graphics_engine::render_engine::ResourceContext,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *mut Self,
                resource_context: *const crate::graphics_engine::render_engine::ResourceContext,
            ) = ::std::mem::transmute(Self::LoadShaders_ADDRESS);
            f(self as *mut Self as _, resource_context)
        }
    }
    pub const CreateSamplerStates_ADDRESS: usize = 0x1401109B0;
    /// Creates the type's sampler states (the regular and normal-map samplers, with and without the
    /// type's anisotropy, and the wind noise sampler). `Recreate` destroys and re-creates them; it is
    /// the only thing `Recreate` rebuilds.
    pub unsafe fn CreateSamplerStates(
        &mut self,
        device: *mut crate::graphics_engine::graphics_engine::HDevice_t,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *mut Self,
                device: *mut crate::graphics_engine::graphics_engine::HDevice_t,
            ) = ::std::mem::transmute(Self::CreateSamplerStates_ADDRESS);
            f(self as *mut Self as _, device)
        }
    }
    pub const Setup_ADDRESS: usize = 0x14012FE40;
    /// The type-level per-pass setup (the `IRenderBlockType::Setup` override). Binds the forward lighting
    /// resources through
    /// [`LightManager::SetupForwardLightingResources`](crate::graphics_engine::light_manager::LightManager::SetupForwardLightingResources).
    pub unsafe fn Setup(
        &self,
        render_context: *mut crate::graphics_engine::graphics_engine::RenderContext,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *const Self,
                render_context: *mut crate::graphics_engine::graphics_engine::RenderContext,
            ) = ::std::mem::transmute(Self::Setup_ADDRESS);
            f(self as *const Self as _, render_context)
        }
    }
}
impl std::convert::AsRef<RenderBlockTypeGeneralMkIII> for RenderBlockTypeGeneralMkIII {
    fn as_ref(&self) -> &RenderBlockTypeGeneralMkIII {
        self
    }
}
impl std::convert::AsMut<RenderBlockTypeGeneralMkIII> for RenderBlockTypeGeneralMkIII {
    fn as_mut(&mut self) -> &mut RenderBlockTypeGeneralMkIII {
        self
    }
}
#[repr(C, align(8))]
/// The `RenderBlockLayered` render block *type* (`NGraphicsEngine::CRenderBlockLayered::CRenderBlockTypeLayered`).
pub struct RenderBlockTypeLayered {}
impl RenderBlockTypeLayered {
    pub const Setup_ADDRESS: usize = 0x1401133C0;
    /// The type-level per-pass setup (the `IRenderBlockType::Setup` override). Binds the forward lighting
    /// resources through
    /// [`LightManager::SetupForwardLightingResources`](crate::graphics_engine::light_manager::LightManager::SetupForwardLightingResources).
    pub unsafe fn Setup(
        &self,
        render_context: *mut crate::graphics_engine::graphics_engine::RenderContext,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *const Self,
                render_context: *mut crate::graphics_engine::graphics_engine::RenderContext,
            ) = ::std::mem::transmute(Self::Setup_ADDRESS);
            f(self as *const Self as _, render_context)
        }
    }
}
impl std::convert::AsRef<RenderBlockTypeLayered> for RenderBlockTypeLayered {
    fn as_ref(&self) -> &RenderBlockTypeLayered {
        self
    }
}
impl std::convert::AsMut<RenderBlockTypeLayered> for RenderBlockTypeLayered {
    fn as_mut(&mut self) -> &mut RenderBlockTypeLayered {
        self
    }
}
#[repr(C, align(8))]
/// The static light-sprite render block *type* (`NGraphicsEngine::CRenderBlockLights::CRenderBlockTypeLights`,
/// registered name `"StaticLights"`): the point-light sprites `CLightManager` builds for the world's
/// static lights, drawn as additive camera-facing quads. Each block draws its lights with one
/// non-indexed `Draw` over a vertex stream of six vertices per light. The vertex programs
/// (`Lightsource` and `Lightsource_FakeLight`) project each light's world position through the
/// translation-bearing view-projection in the global vertex constants and expand the quad around it
/// in clip space by a pixel size scaled by the clip `w`, so a sprite keeps a screen-space size set by
/// its distance. The block draws in the sky-tail lens-flare pass, in the planar reflection's
/// distant-light pass, and, through the fake-light permutation, in
/// [`RP_DEFERRED_LIGHTS`](crate::graphics_engine::render_engine::RenderPassId::RP_DEFERRED_LIGHTS).
pub struct RenderBlockTypeLights {}
impl RenderBlockTypeLights {
    pub const Setup_ADDRESS: usize = 0x14017CE90;
    /// Binds the state every light-sprite draw in the pass shares and stages the vertex program's
    /// constants in vertex `cb1`. In [`RP_DEFERRED_LIGHTS`](crate::graphics_engine::render_engine::RenderPassId::RP_DEFERRED_LIGHTS)
    /// it selects the fake-light program pair, binds the depth texture its pixel program fades
    /// against, and applies the distant-light size and intensity scales; elsewhere both scales are
    /// one. The sprite size scale is derived from the render context's projection and the height of
    /// [`RenderContext::m_BackBufferTexture`](crate::graphics_engine::graphics_engine::RenderContext::m_BackBufferTexture),
    /// and the inverse screen width and height that convert the pixel size to clip units are one over
    /// that texture's width and height. The constants also carry the intensity, the distance fade, the
    /// size-distance curve, and an animation time from the render context's accumulated frame time.
    pub unsafe fn Setup(
        &self,
        render_context: *mut crate::graphics_engine::graphics_engine::RenderContext,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *const Self,
                render_context: *mut crate::graphics_engine::graphics_engine::RenderContext,
            ) = ::std::mem::transmute(Self::Setup_ADDRESS);
            f(self as *const Self as _, render_context)
        }
    }
}
impl std::convert::AsRef<RenderBlockTypeLights> for RenderBlockTypeLights {
    fn as_ref(&self) -> &RenderBlockTypeLights {
        self
    }
}
impl std::convert::AsMut<RenderBlockTypeLights> for RenderBlockTypeLights {
    fn as_mut(&mut self) -> &mut RenderBlockTypeLights {
        self
    }
}
#[repr(C, align(8))]
/// The `RenderBlockMaterialTune` render block *type* (`NGraphicsEngine::CRenderBlockMaterialTune::CRenderBlockTypeMaterialTune`).
pub struct RenderBlockTypeMaterialTune {}
impl RenderBlockTypeMaterialTune {
    pub const Setup_ADDRESS: usize = 0x140167FB0;
    /// The type-level per-pass setup (the `IRenderBlockType::Setup` override). Binds the forward lighting
    /// resources through
    /// [`LightManager::SetupForwardLightingResources`](crate::graphics_engine::light_manager::LightManager::SetupForwardLightingResources).
    pub unsafe fn Setup(
        &self,
        render_context: *mut crate::graphics_engine::graphics_engine::RenderContext,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *const Self,
                render_context: *mut crate::graphics_engine::graphics_engine::RenderContext,
            ) = ::std::mem::transmute(Self::Setup_ADDRESS);
            f(self as *const Self as _, render_context)
        }
    }
}
impl std::convert::AsRef<RenderBlockTypeMaterialTune> for RenderBlockTypeMaterialTune {
    fn as_ref(&self) -> &RenderBlockTypeMaterialTune {
        self
    }
}
impl std::convert::AsMut<RenderBlockTypeMaterialTune> for RenderBlockTypeMaterialTune {
    fn as_mut(&mut self) -> &mut RenderBlockTypeMaterialTune {
        self
    }
}
#[repr(C, align(8))]
/// The `RenderBlockMeshParticle` render block *type* (`NGraphicsEngine::CRenderBlockMeshParticle::CRenderBlockTypeMeshParticle`).
pub struct RenderBlockTypeMeshParticle {}
impl RenderBlockTypeMeshParticle {
    pub const Setup_ADDRESS: usize = 0x140168A60;
    /// The type-level per-pass setup (the `IRenderBlockType::Setup` override). Binds the forward lighting
    /// resources through
    /// [`LightManager::SetupForwardLightingResources`](crate::graphics_engine::light_manager::LightManager::SetupForwardLightingResources).
    pub unsafe fn Setup(
        &self,
        render_context: *mut crate::graphics_engine::graphics_engine::RenderContext,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *const Self,
                render_context: *mut crate::graphics_engine::graphics_engine::RenderContext,
            ) = ::std::mem::transmute(Self::Setup_ADDRESS);
            f(self as *const Self as _, render_context)
        }
    }
}
impl std::convert::AsRef<RenderBlockTypeMeshParticle> for RenderBlockTypeMeshParticle {
    fn as_ref(&self) -> &RenderBlockTypeMeshParticle {
        self
    }
}
impl std::convert::AsMut<RenderBlockTypeMeshParticle> for RenderBlockTypeMeshParticle {
    fn as_mut(&mut self) -> &mut RenderBlockTypeMeshParticle {
        self
    }
}
#[repr(C, align(8))]
/// The blur of the outlines' render block *type* (the
/// `NGraphicsEngine::CRenderBlockOutlineEffectBlur::CRenderBlockTypeOutlineEffectBlur` singleton, type
/// name `"OutlineEffectBlur"`).
///
/// The outline passes draw the outlined models, grown and in one colour, into a target of half the
/// display's size. This block then blurs that target down and across, back into itself, and adds it to
/// the scene wherever the stencil lacks the bit the outline mask set, so that the models themselves
/// stay uncovered. Every one of its draws looks its source up by the place in the viewport times
/// [`RenderContext::m_UVScale`](crate::graphics_engine::graphics_engine::RenderContext::m_UVScale). It can also
/// blur with a compute shader, which nothing turns on.
pub struct RenderBlockTypeOutlineEffectBlur {
    pub base: crate::graphics_engine::render_engine::RenderBlockTypeBase,
    _field_8: [u8; 136],
    /// The render setup of the blur down, over the second of the two half-size targets.
    pub m_BlurV: *mut crate::graphics_engine::graphics_engine::HRenderSetup_t,
    /// The render setup of the blur across, over the half-size target the outlines were drawn into.
    pub m_BlurH: *mut crate::graphics_engine::graphics_engine::HRenderSetup_t,
    _field_a0: [u8; 8],
    /// Whether the block draws anything.
    pub m_Enabled: bool,
    _field_a9: [u8; 7],
}
fn _RenderBlockTypeOutlineEffectBlur_size_check() {
    unsafe {
        ::std::mem::transmute::<
            [u8; 0xB0],
            RenderBlockTypeOutlineEffectBlur,
        >([0u8; 0xB0]);
    }
    unreachable!()
}
impl RenderBlockTypeOutlineEffectBlur {
    pub unsafe fn get() -> Option<&'static mut Self> {
        unsafe {
            let ptr: *mut Self = *(5417825712usize as *mut *mut Self);
            ptr.as_mut()
        }
    }
}
impl RenderBlockTypeOutlineEffectBlur {
    pub fn vftable(
        &self,
    ) -> *const crate::graphics_engine::render_engine::RenderBlockTypeBaseVftable {
        self.base.vftable()
            as *const crate::graphics_engine::render_engine::RenderBlockTypeBaseVftable
    }
    /// Creates the type's GPU resources (shaders, buffers) against the given
    /// `SResourceContext`. Each type's `RegisterType` calls this at startup with the render
    /// engine's own resource context.
    pub unsafe fn Create(
        &mut self,
        resource_context: *mut crate::graphics_engine::render_engine::ResourceContext,
    ) {
        unsafe {
            let f = (&raw const (*self.vftable()).Create).read();
            f(self as *mut Self as _, resource_context)
        }
    }
    /// Destroys the type's GPU resources.
    pub unsafe fn Destroy(
        &mut self,
        resource_context: *mut crate::graphics_engine::render_engine::ResourceContext,
    ) {
        unsafe {
            let f = (&raw const (*self.vftable()).Destroy).read();
            f(self as *mut Self as _, resource_context)
        }
    }
    /// Recreates the type's GPU resources against the given `SResourceContext`.
    /// `CRenderEngine::RecreateRenderBlockTypes` calls this on every registered type with the
    /// render engine's own resource context (the settings-change path). Several types,
    /// including the terrain setup types, implement it as a no-op; for those, only
    /// [`Destroy`](crate::graphics_engine::render_block::RenderBlockTypeAddFogVolume::Destroy) followed by [`Create`](crate::graphics_engine::render_block::RenderBlockTypeAddFogVolume::Create) rebuilds the resources.
    pub unsafe fn Recreate(
        &mut self,
        resource_context: *mut crate::graphics_engine::render_engine::ResourceContext,
    ) {
        unsafe {
            let f = (&raw const (*self.vftable()).Recreate).read();
            f(self as *mut Self as _, resource_context)
        }
    }
    /// Returns the type's display name (e.g. `"VolumetricTerrain"`, `"TerrainPatch"`).
    pub unsafe fn GetTypeName(&self) -> *const u8 {
        unsafe {
            let f = (&raw const (*self.vftable()).GetTypeName).read();
            f(self as *const Self as _)
        }
    }
    /// Returns the type's name hash (the registry sort key).
    pub unsafe fn GetHash(&self) -> u32 {
        unsafe {
            let f = (&raw const (*self.vftable()).GetHash).read();
            f(self as *const Self as _)
        }
    }
    /// Whether render passes draw blocks of this type: `CRenderPass::DoDraw` dispatches this
    /// per type run (vtable slot [`IsEnabled`](crate::graphics_engine::render_block::RenderBlockTypeAddFogVolume::IsEnabled)) and skips every block whose
    /// type reports disabled. The base implementation is compiled to a
    /// constant `true`.
    pub unsafe fn IsEnabled(&self) -> bool {
        unsafe {
            let f = (&raw const (*self.vftable()).IsEnabled).read();
            f(self as *const Self as _)
        }
    }
    /// Enables drawing of this type's blocks. The base implementation is
    /// compiled to a no-op (the enabled flag was optimized out).
    pub unsafe fn Enable(&mut self) {
        unsafe {
            let f = (&raw const (*self.vftable()).Enable).read();
            f(self as *mut Self as _)
        }
    }
    /// Disables drawing of this type's blocks. The base implementation is
    /// compiled to a no-op (the enabled flag was optimized out), so a type's
    /// [`IsEnabled`](crate::graphics_engine::render_block::RenderBlockTypeAddFogVolume::IsEnabled) implementation alone decides whether its blocks draw.
    pub unsafe fn Disable(&mut self) {
        unsafe {
            let f = (&raw const (*self.vftable()).Disable).read();
            f(self as *mut Self as _)
        }
    }
}
impl std::convert::AsRef<crate::graphics_engine::render_engine::RenderBlockTypeBase>
for RenderBlockTypeOutlineEffectBlur {
    fn as_ref(&self) -> &crate::graphics_engine::render_engine::RenderBlockTypeBase {
        &self.base
    }
}
impl std::convert::AsMut<crate::graphics_engine::render_engine::RenderBlockTypeBase>
for RenderBlockTypeOutlineEffectBlur {
    fn as_mut(
        &mut self,
    ) -> &mut crate::graphics_engine::render_engine::RenderBlockTypeBase {
        &mut self.base
    }
}
impl std::convert::AsRef<RenderBlockTypeOutlineEffectBlur>
for RenderBlockTypeOutlineEffectBlur {
    fn as_ref(&self) -> &RenderBlockTypeOutlineEffectBlur {
        self
    }
}
impl std::convert::AsMut<RenderBlockTypeOutlineEffectBlur>
for RenderBlockTypeOutlineEffectBlur {
    fn as_mut(&mut self) -> &mut RenderBlockTypeOutlineEffectBlur {
        self
    }
}
#[repr(C, align(8))]
/// The particle render block *type* (the `CRenderBlockParticle::CRenderBlockTypeParticle` singleton):
/// the shared state and shaders for every particle render block, including the flags that decide
/// whether a particle draw is routed to the low-resolution particle pass.
///
/// This type is never registered. `CRenderBlockParticle::InitType` constructs it, stores it in this
/// singleton, calls its `Create`, and returns without calling `CRenderBlockFactory::AddType`, which
/// every other render block's `InitType`/`RegisterType` eventually does. The type therefore does not
/// appear in the global
/// [`RenderBlockTypeRegistry`](crate::graphics_engine::render_engine::RenderBlockTypeRegistry), and a walk
/// of the registry does not reach it. `CRenderPass::DoDraw` still dispatches its `IsEnabled` through
/// the vtable exactly as it does for a registered type. This singleton is the only way to reach it.
///
/// Two types skip registration: this one and
/// [`RenderBlockTypeAddFogVolume`](crate::graphics_engine::render_block::RenderBlockTypeAddFogVolume). The evidence is a walk of every
/// construction site of `IRenderBlockType` in the image (the calls to its constructor plus the sites
/// that inline it, which are exactly the writers of
/// [`RenderBlockTypeInstances`](crate::graphics_engine::render_engine::RenderBlockTypeInstances)), with each
/// site checked against `CRenderBlockFactory::AddType`.
pub struct RenderBlockTypeParticle {
    pub base: crate::graphics_engine::render_engine::RenderBlockTypeBase,
    _field_8: [u8; 2544],
    /// The camera the particle cull uses, set each frame by
    /// [`BeginAddToRender`](crate::graphics_engine::render_block::RenderBlockTypeParticle::BeginAddToRender) from
    /// [`CameraManager::m_ActiveCamera`](crate::camera::camera_manager::CameraManager::m_ActiveCamera).
    pub m_Camera: *const crate::camera::camera::Camera,
    _field_a00: [u8; 133],
    /// When set, a particle render block whose effect opts in and that falls below the low-resolution
    /// distance threshold routes its draw to the low-resolution particle pass (later composited back
    /// up by the low-res upsampling pass); when clear, that particle routes to the full-resolution
    /// transparent pass instead. Set from the particle-quality graphics setting. The per-block routing
    /// (`CRenderBlockParticle::GetRenderDetails`) selects the pass index from this flag ORed with
    /// [`m_ForceLowResRendering`](crate::graphics_engine::render_block::RenderBlockTypeParticle::m_ForceLowResRendering).
    pub m_LowResRendering: bool,
    /// Forces every particle render block onto the low-resolution particle pass regardless of the
    /// per-effect opt-in or the distance threshold, ORed with
    /// [`m_LowResRendering`](crate::graphics_engine::render_block::RenderBlockTypeParticle::m_LowResRendering).
    pub m_ForceLowResRendering: bool,
    _field_a87: [u8; 65545],
    /// The cull world of the particle effects.
    pub m_BFBC: *mut crate::graphics_engine::bfbc::BFBCContext,
}
fn _RenderBlockTypeParticle_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0x10A98], RenderBlockTypeParticle>([0u8; 0x10A98]);
    }
    unreachable!()
}
impl RenderBlockTypeParticle {
    pub unsafe fn get() -> Option<&'static mut Self> {
        unsafe {
            let ptr: *mut Self = *(5418086696usize as *mut *mut Self);
            ptr.as_mut()
        }
    }
}
impl RenderBlockTypeParticle {
    pub fn vftable(
        &self,
    ) -> *const crate::graphics_engine::render_engine::RenderBlockTypeBaseVftable {
        self.base.vftable()
            as *const crate::graphics_engine::render_engine::RenderBlockTypeBaseVftable
    }
    pub const Setup_ADDRESS: usize = 0x14047ED00;
    /// The type-level per-pass setup (the `IRenderBlockType::Setup` override). Binds the forward lighting
    /// resources through
    /// [`LightManager::SetupForwardLightingResources`](crate::graphics_engine::light_manager::LightManager::SetupForwardLightingResources).
    pub unsafe fn Setup(
        &self,
        render_context: *mut crate::graphics_engine::graphics_engine::RenderContext,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *const Self,
                render_context: *mut crate::graphics_engine::graphics_engine::RenderContext,
            ) = ::std::mem::transmute(Self::Setup_ADDRESS);
            f(self as *const Self as _, render_context)
        }
    }
    pub const BeginAddToRender_ADDRESS: usize = 0x1404BB8B0;
    /// Starts the frame's particle cull: takes the active camera into [`m_Camera`](crate::graphics_engine::render_block::RenderBlockTypeParticle::m_Camera), with
    /// its view and projection, and dispatches [`AddToRenderTask`](crate::graphics_engine::render_block::RenderBlockTypeParticle::AddToRenderTask) as a CPU
    /// fragment. IDA labels this address `CGameWorldObjectManager::StartCommitAddRemove`.
    pub unsafe fn BeginAddToRender(&mut self) {
        unsafe {
            let f: unsafe extern "system" fn(this: *mut Self) = ::std::mem::transmute(
                Self::BeginAddToRender_ADDRESS,
            );
            f(self as *mut Self as _)
        }
    }
    pub const AddToRenderTask_ADDRESS: usize = 0x1404BB7E0;
    /// The particle cull: runs the frustum test over [`m_BFBC`](crate::graphics_engine::render_block::RenderBlockTypeParticle::m_BFBC) with the cached
    /// parameters of [`m_Camera`](crate::graphics_engine::render_block::RenderBlockTypeParticle::m_Camera)
    /// ([`GetBFBCFrustumParamsForCameraAndTime`](crate::graphics_engine::graphics_engine::OccluderCollectionManager::GetBFBCFrustumParamsForCameraAndTime)),
    /// gathers the render details of the effects that pass, and sorts them. Static; the argument is
    /// unused. IDA labels this address
    /// `CCharacterManager::SCharacterOcclusionHandler::ProcessCharacterOcclusion`.
    pub unsafe fn AddToRenderTask(
        this: *mut crate::graphics_engine::render_block::RenderBlockTypeParticle,
    ) -> u64 {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *mut crate::graphics_engine::render_block::RenderBlockTypeParticle,
            ) -> u64 = ::std::mem::transmute(Self::AddToRenderTask_ADDRESS);
            f(this)
        }
    }
    /// Creates the type's GPU resources (shaders, buffers) against the given
    /// `SResourceContext`. Each type's `RegisterType` calls this at startup with the render
    /// engine's own resource context.
    pub unsafe fn Create(
        &mut self,
        resource_context: *mut crate::graphics_engine::render_engine::ResourceContext,
    ) {
        unsafe {
            let f = (&raw const (*self.vftable()).Create).read();
            f(self as *mut Self as _, resource_context)
        }
    }
    /// Destroys the type's GPU resources.
    pub unsafe fn Destroy(
        &mut self,
        resource_context: *mut crate::graphics_engine::render_engine::ResourceContext,
    ) {
        unsafe {
            let f = (&raw const (*self.vftable()).Destroy).read();
            f(self as *mut Self as _, resource_context)
        }
    }
    /// Recreates the type's GPU resources against the given `SResourceContext`.
    /// `CRenderEngine::RecreateRenderBlockTypes` calls this on every registered type with the
    /// render engine's own resource context (the settings-change path). Several types,
    /// including the terrain setup types, implement it as a no-op; for those, only
    /// [`Destroy`](crate::graphics_engine::render_block::RenderBlockTypeAddFogVolume::Destroy) followed by [`Create`](crate::graphics_engine::render_block::RenderBlockTypeAddFogVolume::Create) rebuilds the resources.
    pub unsafe fn Recreate(
        &mut self,
        resource_context: *mut crate::graphics_engine::render_engine::ResourceContext,
    ) {
        unsafe {
            let f = (&raw const (*self.vftable()).Recreate).read();
            f(self as *mut Self as _, resource_context)
        }
    }
    /// Returns the type's display name (e.g. `"VolumetricTerrain"`, `"TerrainPatch"`).
    pub unsafe fn GetTypeName(&self) -> *const u8 {
        unsafe {
            let f = (&raw const (*self.vftable()).GetTypeName).read();
            f(self as *const Self as _)
        }
    }
    /// Returns the type's name hash (the registry sort key).
    pub unsafe fn GetHash(&self) -> u32 {
        unsafe {
            let f = (&raw const (*self.vftable()).GetHash).read();
            f(self as *const Self as _)
        }
    }
    /// Whether render passes draw blocks of this type: `CRenderPass::DoDraw` dispatches this
    /// per type run (vtable slot [`IsEnabled`](crate::graphics_engine::render_block::RenderBlockTypeAddFogVolume::IsEnabled)) and skips every block whose
    /// type reports disabled. The base implementation is compiled to a
    /// constant `true`.
    pub unsafe fn IsEnabled(&self) -> bool {
        unsafe {
            let f = (&raw const (*self.vftable()).IsEnabled).read();
            f(self as *const Self as _)
        }
    }
    /// Enables drawing of this type's blocks. The base implementation is
    /// compiled to a no-op (the enabled flag was optimized out).
    pub unsafe fn Enable(&mut self) {
        unsafe {
            let f = (&raw const (*self.vftable()).Enable).read();
            f(self as *mut Self as _)
        }
    }
    /// Disables drawing of this type's blocks. The base implementation is
    /// compiled to a no-op (the enabled flag was optimized out), so a type's
    /// [`IsEnabled`](crate::graphics_engine::render_block::RenderBlockTypeAddFogVolume::IsEnabled) implementation alone decides whether its blocks draw.
    pub unsafe fn Disable(&mut self) {
        unsafe {
            let f = (&raw const (*self.vftable()).Disable).read();
            f(self as *mut Self as _)
        }
    }
}
impl std::convert::AsRef<crate::graphics_engine::render_engine::RenderBlockTypeBase>
for RenderBlockTypeParticle {
    fn as_ref(&self) -> &crate::graphics_engine::render_engine::RenderBlockTypeBase {
        &self.base
    }
}
impl std::convert::AsMut<crate::graphics_engine::render_engine::RenderBlockTypeBase>
for RenderBlockTypeParticle {
    fn as_mut(
        &mut self,
    ) -> &mut crate::graphics_engine::render_engine::RenderBlockTypeBase {
        &mut self.base
    }
}
impl std::convert::AsRef<RenderBlockTypeParticle> for RenderBlockTypeParticle {
    fn as_ref(&self) -> &RenderBlockTypeParticle {
        self
    }
}
impl std::convert::AsMut<RenderBlockTypeParticle> for RenderBlockTypeParticle {
    fn as_mut(&mut self) -> &mut RenderBlockTypeParticle {
        self
    }
}
#[repr(C, align(8))]
/// The `RenderBlockProp` render block *type* (`NGraphicsEngine::CRenderBlockProp::CRenderBlockTypeProp`).
pub struct RenderBlockTypeProp {}
impl RenderBlockTypeProp {
    pub const Setup_ADDRESS: usize = 0x14016ACC0;
    /// The type-level per-pass setup (the `IRenderBlockType::Setup` override). Binds the forward lighting
    /// resources through
    /// [`LightManager::SetupForwardLightingResources`](crate::graphics_engine::light_manager::LightManager::SetupForwardLightingResources).
    pub unsafe fn Setup(
        &self,
        render_context: *mut crate::graphics_engine::graphics_engine::RenderContext,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *const Self,
                render_context: *mut crate::graphics_engine::graphics_engine::RenderContext,
            ) = ::std::mem::transmute(Self::Setup_ADDRESS);
            f(self as *const Self as _, render_context)
        }
    }
}
impl std::convert::AsRef<RenderBlockTypeProp> for RenderBlockTypeProp {
    fn as_ref(&self) -> &RenderBlockTypeProp {
        self
    }
}
impl std::convert::AsMut<RenderBlockTypeProp> for RenderBlockTypeProp {
    fn as_mut(&mut self) -> &mut RenderBlockTypeProp {
        self
    }
}
#[repr(C, align(8))]
/// The ambient-occlusion render block *type*, with what its blocks share.
pub struct RenderBlockTypeSSAO {
    pub base: crate::graphics_engine::render_engine::RenderBlockTypeBase,
    _field_8: [u8; 48],
    /// The setup the composite draws with. The occlusion is the alpha of its colour target.
    pub m_FinalRenderSetup: *mut crate::graphics_engine::graphics_engine::HRenderSetup_t,
}
fn _RenderBlockTypeSSAO_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0x40], RenderBlockTypeSSAO>([0u8; 0x40]);
    }
    unreachable!()
}
impl RenderBlockTypeSSAO {
    pub unsafe fn get() -> Option<&'static mut Self> {
        unsafe {
            let ptr: *mut Self = *(5417825768usize as *mut *mut Self);
            ptr.as_mut()
        }
    }
}
impl RenderBlockTypeSSAO {
    pub fn vftable(
        &self,
    ) -> *const crate::graphics_engine::render_engine::RenderBlockTypeBaseVftable {
        self.base.vftable()
            as *const crate::graphics_engine::render_engine::RenderBlockTypeBaseVftable
    }
    /// Creates the type's GPU resources (shaders, buffers) against the given
    /// `SResourceContext`. Each type's `RegisterType` calls this at startup with the render
    /// engine's own resource context.
    pub unsafe fn Create(
        &mut self,
        resource_context: *mut crate::graphics_engine::render_engine::ResourceContext,
    ) {
        unsafe {
            let f = (&raw const (*self.vftable()).Create).read();
            f(self as *mut Self as _, resource_context)
        }
    }
    /// Destroys the type's GPU resources.
    pub unsafe fn Destroy(
        &mut self,
        resource_context: *mut crate::graphics_engine::render_engine::ResourceContext,
    ) {
        unsafe {
            let f = (&raw const (*self.vftable()).Destroy).read();
            f(self as *mut Self as _, resource_context)
        }
    }
    /// Recreates the type's GPU resources against the given `SResourceContext`.
    /// `CRenderEngine::RecreateRenderBlockTypes` calls this on every registered type with the
    /// render engine's own resource context (the settings-change path). Several types,
    /// including the terrain setup types, implement it as a no-op; for those, only
    /// [`Destroy`](crate::graphics_engine::render_block::RenderBlockTypeAddFogVolume::Destroy) followed by [`Create`](crate::graphics_engine::render_block::RenderBlockTypeAddFogVolume::Create) rebuilds the resources.
    pub unsafe fn Recreate(
        &mut self,
        resource_context: *mut crate::graphics_engine::render_engine::ResourceContext,
    ) {
        unsafe {
            let f = (&raw const (*self.vftable()).Recreate).read();
            f(self as *mut Self as _, resource_context)
        }
    }
    /// Returns the type's display name (e.g. `"VolumetricTerrain"`, `"TerrainPatch"`).
    pub unsafe fn GetTypeName(&self) -> *const u8 {
        unsafe {
            let f = (&raw const (*self.vftable()).GetTypeName).read();
            f(self as *const Self as _)
        }
    }
    /// Returns the type's name hash (the registry sort key).
    pub unsafe fn GetHash(&self) -> u32 {
        unsafe {
            let f = (&raw const (*self.vftable()).GetHash).read();
            f(self as *const Self as _)
        }
    }
    /// Whether render passes draw blocks of this type: `CRenderPass::DoDraw` dispatches this
    /// per type run (vtable slot [`IsEnabled`](crate::graphics_engine::render_block::RenderBlockTypeAddFogVolume::IsEnabled)) and skips every block whose
    /// type reports disabled. The base implementation is compiled to a
    /// constant `true`.
    pub unsafe fn IsEnabled(&self) -> bool {
        unsafe {
            let f = (&raw const (*self.vftable()).IsEnabled).read();
            f(self as *const Self as _)
        }
    }
    /// Enables drawing of this type's blocks. The base implementation is
    /// compiled to a no-op (the enabled flag was optimized out).
    pub unsafe fn Enable(&mut self) {
        unsafe {
            let f = (&raw const (*self.vftable()).Enable).read();
            f(self as *mut Self as _)
        }
    }
    /// Disables drawing of this type's blocks. The base implementation is
    /// compiled to a no-op (the enabled flag was optimized out), so a type's
    /// [`IsEnabled`](crate::graphics_engine::render_block::RenderBlockTypeAddFogVolume::IsEnabled) implementation alone decides whether its blocks draw.
    pub unsafe fn Disable(&mut self) {
        unsafe {
            let f = (&raw const (*self.vftable()).Disable).read();
            f(self as *mut Self as _)
        }
    }
}
impl std::convert::AsRef<crate::graphics_engine::render_engine::RenderBlockTypeBase>
for RenderBlockTypeSSAO {
    fn as_ref(&self) -> &crate::graphics_engine::render_engine::RenderBlockTypeBase {
        &self.base
    }
}
impl std::convert::AsMut<crate::graphics_engine::render_engine::RenderBlockTypeBase>
for RenderBlockTypeSSAO {
    fn as_mut(
        &mut self,
    ) -> &mut crate::graphics_engine::render_engine::RenderBlockTypeBase {
        &mut self.base
    }
}
impl std::convert::AsRef<RenderBlockTypeSSAO> for RenderBlockTypeSSAO {
    fn as_ref(&self) -> &RenderBlockTypeSSAO {
        self
    }
}
impl std::convert::AsMut<RenderBlockTypeSSAO> for RenderBlockTypeSSAO {
    fn as_mut(&mut self) -> &mut RenderBlockTypeSSAO {
        self
    }
}
#[repr(C, align(8))]
/// The screen-space decal render block *type*
/// (`NGraphicsEngine::CRenderBlockSSDecal::CRenderBlockTypeSSDecal`): the per-pass setup shared by
/// the twelve `ssdecal*` fragment permutations, which project a decal's textures onto whatever the
/// scene depth buffer says is behind the decal's box volume.
pub struct RenderBlockTypeSSDecal {}
impl RenderBlockTypeSSDecal {
    pub const Setup_ADDRESS: usize = 0x140191C20;
    /// Binds the decal render state (alpha blend, depth test with depth writes off, back-face cull),
    /// the shared vertex program and vertex declaration, and stages the pass's **depth→view-space
    /// reconstruction basis on fragment slot 1, registers 0..3**.
    ///
    /// The basis is `Scaling(2, -2, 1)` with the translation row `(-1, 1, 0, 1)` — the viewport-UV to
    /// NDC map — post-multiplied (row-vector convention) by the inverse of
    /// [`RenderContext::m_View`](crate::graphics_engine::graphics_engine::RenderContext::m_View) with its
    /// translation row replaced by `(0, 0, 0, 1)`, times
    /// [`RenderContext::m_ProjectionF`](crate::graphics_engine::graphics_engine::RenderContext::m_ProjectionF).
    /// The fragment shaders feed it the interpolated projective screen coordinate divided by its `w`
    /// (a UV normalized over the *viewport*) together with the sampled scene depth, and divide the
    /// result by `w` to recover the camera-relative world position the decal box is tested against.
    ///
    /// It is staged once per pass, not per draw: [`RenderBlockSSDecal::Draw`](crate::graphics_engine::render_block::RenderBlockSSDecal::Draw) restages every other
    /// fragment constant the permutations read but never this one.
    ///
    /// The whole body is conditional on the render context's pass flags, so the depth-only and
    /// velocity passes stage nothing.
    pub unsafe fn Setup(
        &self,
        rc: *mut crate::graphics_engine::graphics_engine::RenderContext,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *const Self,
                rc: *mut crate::graphics_engine::graphics_engine::RenderContext,
            ) = ::std::mem::transmute(Self::Setup_ADDRESS);
            f(self as *const Self as _, rc)
        }
    }
    pub const SetupConstantBuffers_ADDRESS: usize = 0x14016D420;
    /// Binds the render context's global constant buffers to vertex and fragment slot 0 and declares
    /// the pass's instance-constant slots: vertex slot 1 at **8** `float4` rows (base row 0), fragment
    /// slot 1 at **13** rows (base row 0), and slots 2 and 3 unused on both stages.
    ///
    /// Those are exactly the rows the permutations declare: the shared `ssdecal` vertex program
    /// declares `cb1[7]` and the twelve fragment permutations declare `cb1[13]`. Because
    /// [`SetFragmentProgramConstantBufferSize`](crate::graphics_engine::draw::SetFragmentProgramConstantBufferSize) rounds a declared row count up to the next pool size
    /// class, the buffer actually bound to fragment slot 1 for this pass holds **16** rows and
    /// [`SetupRenderStates`](crate::graphics_engine::draw::SetupRenderStates) uploads all sixteen — the three rows past the declared thirteen carry
    /// whatever the shared staging array holds.
    pub unsafe fn SetupConstantBuffers(
        &self,
        rc: *mut crate::graphics_engine::graphics_engine::RenderContext,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *const Self,
                rc: *mut crate::graphics_engine::graphics_engine::RenderContext,
            ) = ::std::mem::transmute(Self::SetupConstantBuffers_ADDRESS);
            f(self as *const Self as _, rc)
        }
    }
}
impl std::convert::AsRef<RenderBlockTypeSSDecal> for RenderBlockTypeSSDecal {
    fn as_ref(&self) -> &RenderBlockTypeSSDecal {
        self
    }
}
impl std::convert::AsMut<RenderBlockTypeSSDecal> for RenderBlockTypeSSDecal {
    fn as_mut(&mut self) -> &mut RenderBlockTypeSSDecal {
        self
    }
}
#[repr(C, align(8))]
/// The `RenderBlockSkidmarks` render block *type* (`NGraphicsEngine::CRenderBlockSkidmarks::CRenderBlockTypeSkidmarks`).
pub struct RenderBlockTypeSkidmarks {}
impl RenderBlockTypeSkidmarks {
    pub const Setup_ADDRESS: usize = 0x14016E4E0;
    /// The type-level per-pass setup (the `IRenderBlockType::Setup` override). Binds the forward lighting
    /// resources through
    /// [`LightManager::SetupForwardLightingResources`](crate::graphics_engine::light_manager::LightManager::SetupForwardLightingResources).
    pub unsafe fn Setup(
        &self,
        render_context: *mut crate::graphics_engine::graphics_engine::RenderContext,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *const Self,
                render_context: *mut crate::graphics_engine::graphics_engine::RenderContext,
            ) = ::std::mem::transmute(Self::Setup_ADDRESS);
            f(self as *const Self as _, render_context)
        }
    }
}
impl std::convert::AsRef<RenderBlockTypeSkidmarks> for RenderBlockTypeSkidmarks {
    fn as_ref(&self) -> &RenderBlockTypeSkidmarks {
        self
    }
}
impl std::convert::AsMut<RenderBlockTypeSkidmarks> for RenderBlockTypeSkidmarks {
    fn as_mut(&mut self) -> &mut RenderBlockTypeSkidmarks {
        self
    }
}
#[repr(C, align(8))]
/// The terrain render block *type* (the `CRenderBlockTerrain::CRenderBlockTypeTerrain` singleton).
/// Its `SetupConstantBuffers` uploads the per-LOD-slot hull/domain tessellation constant buffer —
/// which bakes the dispatch's
/// [`RenderContext::m_OffsetViewProjection`](crate::graphics_engine::graphics_engine::RenderContext::m_OffsetViewProjection),
/// camera position, and tessellation factors — into
/// [`m_HDTypeConstants`](crate::graphics_engine::render_block::RenderBlockTypeTerrain::m_HDTypeConstants), caching it per slot
/// keyed on the frame the upload was made for.
pub struct RenderBlockTypeTerrain {
    _field_0: [u8; 76],
    /// The debug visualization mode. When `<= 0`, `Setup` selects the normal shading fragment
    /// programs; when `> 0`, it selects the debug fragment program at index `m_DebugMode + 13`
    /// instead (LOD colours, tessellation, and similar overlays; the program array holds 21
    /// entries, so 1..=7 are valid).
    pub m_DebugMode: i32,
    _field_50: [u8; 16],
    /// The constant-buffer handle array, per-LOD-slot, whose entries the type's
    /// `SetupConstantBuffers` bakes the tessellation constants into.
    pub m_HDTypeConstants: [u64; 22],
    /// Per-LOD-slot cache stamp: the
    /// [`RenderContext::m_RenderFrameNo`](crate::graphics_engine::graphics_engine::RenderContext::m_RenderFrameNo)
    /// of the frame whose tessellation constants were last uploaded into that slot's constant buffer.
    /// `SetupConstantBuffers` re-uploads a slot only when the current frame's stamp differs, so the
    /// baked view-projection is written once per frame and reused for every draw of that slot within
    /// the frame.
    pub m_WasCBApplied: [u32; 22],
    _field_168: [u8; 803],
    /// When set, `Draw` returns before issuing any draw call, suppressing every base-terrain block.
    pub m_NoDraw: bool,
    _field_48c: [u8; 8],
    /// Enables back-patch culling in the reflection passes. When set, `SetupConstantBuffers` bakes a
    /// cull flag (gated on [`RENDERSTATUS_REFLECTIONS`](crate::graphics_engine::render_pass::RenderStatus::RENDERSTATUS_REFLECTIONS)) into the hull/domain constant buffer alongside the
    /// normalized forward vector of the camera manager's render camera and the
    /// [`m_BackPatchCullThreshold`](crate::graphics_engine::render_block::RenderBlockTypeTerrain::m_BackPatchCullThreshold), so the hull
    /// shader discards patches whose facing is beyond the threshold relative to that view direction.
    pub m_EnableBackPatchCulling: bool,
    /// Enables frustum patch culling in the color pass. When set (and the active pass is not a shadow
    /// cascade,
    /// [`RP_TERRAIN_APPLY_NEAR`](crate::graphics_engine::render_engine::RenderPassId::RP_TERRAIN_APPLY_NEAR),
    /// or [`RP_TERRAIN_APPLY_FAR`](crate::graphics_engine::render_engine::RenderPassId::RP_TERRAIN_APPLY_FAR)),
    /// `SetupConstantBuffers` bakes a cull flag into the
    /// hull/domain constant buffer so the hull shader discards patches outside the baked
    /// [`m_OffsetViewProjection`](crate::graphics_engine::graphics_engine::RenderContext::m_OffsetViewProjection)
    /// frustum.
    pub m_EnableFrustumPatchCulling: bool,
    /// Debug flag: when set, `Setup` leaves the cull face at `NONE` in the color pass (rather than
    /// `BACK`), so patches the hull shader would otherwise cull are still rasterized — a visualization
    /// of what patch culling removes.
    pub m_ShowDebugCulling: bool,
    /// Enables the per-detail cull term baked into the hull/domain constant buffer by
    /// `SetupConstantBuffers`.
    pub m_EnableCullByDetail: bool,
    /// The inner tessellation factor baked into the hull/domain constant buffer.
    pub m_TessellationFactorInner: f32,
    /// The edge tessellation factor baked into the hull/domain constant buffer. The hull shader scales
    /// each patch's edge tessellation from this by the patch's projected screen-space size; when the
    /// resulting factor falls to zero or below, the tessellator discards the patch.
    pub m_TessellationFactorEdge: f32,
    /// The minimum screen-space spacing target for tessellation, baked as its reciprocal into the
    /// hull/domain constant buffer. Smaller values raise the tessellation factor a given projected
    /// patch size resolves to.
    pub m_TessellationFactorMinSpacing: f32,
    /// The sphere (curvature) tessellation factor baked into the hull/domain constant buffer.
    pub m_TessellationFactorSphere: f32,
    /// The normal-difference tessellation factor baked into the hull/domain constant buffer.
    pub m_TessellationFactorNormalDiff: f32,
    _field_4ac: [u8; 16],
    /// The facing threshold for
    /// [`m_EnableBackPatchCulling`](crate::graphics_engine::render_block::RenderBlockTypeTerrain::m_EnableBackPatchCulling), baked into the
    /// hull/domain constant buffer. A patch is culled when its facing relative to the render camera's
    /// forward vector falls beyond this value.
    pub m_BackPatchCullThreshold: f32,
}
fn _RenderBlockTypeTerrain_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0x4C0], RenderBlockTypeTerrain>([0u8; 0x4C0]);
    }
    unreachable!()
}
impl RenderBlockTypeTerrain {
    pub unsafe fn get() -> Option<&'static mut Self> {
        unsafe {
            let ptr: *mut Self = *(5417914920usize as *mut *mut Self);
            ptr.as_mut()
        }
    }
}
impl RenderBlockTypeTerrain {
    pub const SetupConstantBuffers_ADDRESS: usize = 0x14032A4C0;
    /// Binds the type-level constant buffers for a tessellating base-terrain pass and, once per frame
    /// per constant-buffer slot (the slot comes from the render status and active pass; the stamp is
    /// [`m_WasCBApplied`](crate::graphics_engine::render_block::RenderBlockTypeTerrain::m_WasCBApplied)), bakes the hull/domain constants the base-terrain
    /// hull and domain programs read at `cb1` into that slot's
    /// [`m_HDTypeConstants`](crate::graphics_engine::render_block::RenderBlockTypeTerrain::m_HDTypeConstants) buffer:
    ///
    /// - `float4` 0: `xyz` = the normalized forward vector of the camera manager's *render* camera,
    ///   `w` = `1.0` when the pass carries
    ///   [`RENDERSTATUS_REFLECTIONS`](crate::graphics_engine::render_pass::RenderStatus::RENDERSTATUS_REFLECTIONS)
    ///   and [`m_EnableBackPatchCulling`](crate::graphics_engine::render_block::RenderBlockTypeTerrain::m_EnableBackPatchCulling) is set, else `0.0`.
    /// - `float4` 1..4: the dispatch's
    ///   [`RenderContext::m_OffsetViewProjection`](crate::graphics_engine::graphics_engine::RenderContext::m_OffsetViewProjection),
    ///   which the domain program projects through and the hull program's frustum test projects
    ///   each patch through.
    /// - `float4` 5..8: the camera position, the shadow manager's tessellation origin, the
    ///   tessellation factors, and the frustum-cull flag: `1.0` when
    ///   [`m_EnableFrustumPatchCulling`](crate::graphics_engine::render_block::RenderBlockTypeTerrain::m_EnableFrustumPatchCulling) is set and the active
    ///   pass is neither a shadow cascade nor
    ///   [`RP_TERRAIN_APPLY_NEAR`](crate::graphics_engine::render_engine::RenderPassId::RP_TERRAIN_APPLY_NEAR)
    ///   or
    ///   [`RP_TERRAIN_APPLY_FAR`](crate::graphics_engine::render_engine::RenderPassId::RP_TERRAIN_APPLY_FAR),
    ///   else `0.0`.
    ///
    /// The buffer is then bound at hull and domain `cb1`, and the global constants at vertex and
    /// fragment `cb0`.
    pub unsafe fn SetupConstantBuffers(
        &mut self,
        render_context: *mut crate::graphics_engine::graphics_engine::RenderContext,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *mut Self,
                render_context: *mut crate::graphics_engine::graphics_engine::RenderContext,
            ) = ::std::mem::transmute(Self::SetupConstantBuffers_ADDRESS);
            f(self as *mut Self as _, render_context)
        }
    }
}
impl std::convert::AsRef<RenderBlockTypeTerrain> for RenderBlockTypeTerrain {
    fn as_ref(&self) -> &RenderBlockTypeTerrain {
        self
    }
}
impl std::convert::AsMut<RenderBlockTypeTerrain> for RenderBlockTypeTerrain {
    fn as_mut(&mut self) -> &mut RenderBlockTypeTerrain {
        self
    }
}
#[repr(C, align(8))]
/// The volumetric-patch terrain render block *type* (the
/// `NGraphicsEngine::CRenderBlockTerrainPatch::CRenderBlockTypeTerrainPatch` singleton): the tessellated
/// cliff/overhang variant of [`RenderBlockTypeTerrain`](crate::graphics_engine::render_block::RenderBlockTypeTerrain), with the same per-slot constant-buffer caching.
pub struct RenderBlockTypeTerrainPatch {
    _field_0: [u8; 76],
    /// The debug visualization mode. When `<= 0`, `Setup` selects the normal shading fragment
    /// programs; when `> 0`, it selects the debug fragment program at index `m_DebugMode + 60` instead
    /// (LOD colours, tessellation, and similar overlays).
    pub m_DebugMode: i32,
    _field_50: [u8; 32],
    /// The constant-buffer handle array, per-LOD-slot.
    pub m_HDTypeConstants: [u64; 22],
    /// Per-LOD-slot cache stamp; see [`RenderBlockTypeTerrain::m_WasCBApplied`](crate::graphics_engine::render_block::RenderBlockTypeTerrain::m_WasCBApplied). Sits after
    /// [`m_HDTypeConstants`](crate::graphics_engine::render_block::RenderBlockTypeTerrainPatch::m_HDTypeConstants).
    pub m_WasCBApplied: [u32; 22],
    _field_178: [u8; 264],
    /// The hull-program holders, indexed by clip type (each holder is two pointers; the first is
    /// what `Setup` passes to `SetHullProgram`). The type's `Setup` inlines the clip selection. The
    /// near passes
    /// ([`RP_TERRAINPATCH_BASEMESH_TESSELLATE_NEAR`](crate::graphics_engine::render_engine::RenderPassId::RP_TERRAINPATCH_BASEMESH_TESSELLATE_NEAR)
    /// and [`RP_TERRAINPATCH_BASEMESH_NEAR`](crate::graphics_engine::render_engine::RenderPassId::RP_TERRAINPATCH_BASEMESH_NEAR))
    /// bind index 0 (no clipping). Every other tessellating pass
    /// ([`RP_TERRAINPATCH_BASEMESH_TESSELLATE_FAR`](crate::graphics_engine::render_engine::RenderPassId::RP_TERRAINPATCH_BASEMESH_TESSELLATE_FAR)
    /// and [`RP_TERRAINPATCH_BASEMESH_TESSELLATE_COLOR`](crate::graphics_engine::render_engine::RenderPassId::RP_TERRAINPATCH_BASEMESH_TESSELLATE_COLOR))
    /// binds index 2 — the LOD clip, whose hull discards patches that a finer-LOD tile's global
    /// mask footprint covers. Index 1 is the disabled-clip variant the (compiled-out) debug flag
    /// would select, and index 3 the detail-clip variant.
    pub m_HullProgramHolders: [u64; 8],
    _field_2c0: [u8; 393],
    /// When set, `Setup` binds the material-inspection fragment program instead of the shading one,
    /// overriding the debug-mode and tint selection.
    pub m_ShowMaterial: bool,
    _field_44a: [u8; 1],
    /// When set, the render block's draw is suppressed.
    pub m_NoDraw: bool,
    _field_44c: [u8; 1],
    /// Enables back-patch culling in the reflection passes. When set, `SetupConstantBuffers` bakes a
    /// cull flag (gated on [`RENDERSTATUS_REFLECTIONS`](crate::graphics_engine::render_pass::RenderStatus::RENDERSTATUS_REFLECTIONS)) into the hull/domain constant buffer alongside the
    /// normalized forward vector of the camera manager's render camera and the
    /// [`m_BackPatchCullThreshold`](crate::graphics_engine::render_block::RenderBlockTypeTerrainPatch::m_BackPatchCullThreshold), so the hull
    /// shader discards patches whose facing is beyond the threshold relative to that view direction.
    pub m_EnableBackPatchCulling: bool,
    /// Enables frustum patch culling in the color pass. When set (and the active pass is neither a
    /// shadow cascade nor one of the passes from
    /// [`RP_TERRAINPATCH_BASEMESH_NEAR`](crate::graphics_engine::render_engine::RenderPassId::RP_TERRAINPATCH_BASEMESH_NEAR)
    /// through
    /// [`RP_TERRAINPATCH_BASEMESH_TESSELLATE_COLOR`](crate::graphics_engine::render_engine::RenderPassId::RP_TERRAINPATCH_BASEMESH_TESSELLATE_COLOR)),
    /// `SetupConstantBuffers` bakes a cull flag into the
    /// hull/domain constant buffer so the hull shader discards patches outside the baked
    /// [`m_OffsetViewProjection`](crate::graphics_engine::graphics_engine::RenderContext::m_OffsetViewProjection)
    /// frustum.
    pub m_EnableFrustumPatchCulling: bool,
    /// Debug flag: when set, `Setup` leaves the cull face at `NONE` in the color pass (rather than
    /// `BACK`), so patches the hull shader would otherwise cull are still rasterized — a visualization
    /// of what patch culling removes.
    pub m_ShowDebugCulling: bool,
    /// Enables the per-detail cull term baked into the hull/domain constant buffer by
    /// `SetupConstantBuffers`.
    pub m_EnableCullByDetail: bool,
    _field_451: [u8; 39],
    /// The facing threshold for
    /// [`m_EnableBackPatchCulling`](crate::graphics_engine::render_block::RenderBlockTypeTerrainPatch::m_EnableBackPatchCulling), baked into
    /// the hull/domain constant buffer. A patch is culled when its facing relative to the render
    /// camera's forward vector falls beyond this value.
    pub m_BackPatchCullThreshold: f32,
    _field_47c: [u8; 4],
}
fn _RenderBlockTypeTerrainPatch_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0x480], RenderBlockTypeTerrainPatch>([0u8; 0x480]);
    }
    unreachable!()
}
impl RenderBlockTypeTerrainPatch {
    pub unsafe fn get() -> Option<&'static mut Self> {
        unsafe {
            let ptr: *mut Self = *(5417914936usize as *mut *mut Self);
            ptr.as_mut()
        }
    }
}
impl RenderBlockTypeTerrainPatch {
    pub const Setup_ADDRESS: usize = 0x14034BB30;
    /// The type-level per-pass setup for the color-family passes: binds the pass's vertex, hull,
    /// domain, and fragment programs (the depth-family passes route to `SetupZ` via the render
    /// status). The hull-clip selection is inlined here: the near passes
    /// ([`RP_TERRAINPATCH_BASEMESH_TESSELLATE_NEAR`](crate::graphics_engine::render_engine::RenderPassId::RP_TERRAINPATCH_BASEMESH_TESSELLATE_NEAR)
    /// and [`RP_TERRAINPATCH_BASEMESH_NEAR`](crate::graphics_engine::render_engine::RenderPassId::RP_TERRAINPATCH_BASEMESH_NEAR))
    /// bind [`m_HullProgramHolders`](crate::graphics_engine::render_block::RenderBlockTypeTerrainPatch::m_HullProgramHolders) index 0, and the other
    /// tessellating passes bind index 2.
    pub unsafe fn Setup(
        &mut self,
        render_context: *mut crate::graphics_engine::graphics_engine::RenderContext,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *mut Self,
                render_context: *mut crate::graphics_engine::graphics_engine::RenderContext,
            ) = ::std::mem::transmute(Self::Setup_ADDRESS);
            f(self as *mut Self as _, render_context)
        }
    }
    pub const SetupConstantBuffers_ADDRESS: usize = 0x14032D010;
    /// Binds the type-level constant buffers for a tessellating pass and, once per frame per
    /// constant-buffer slot (the slot comes from the render status and active pass; the stamp is
    /// [`m_WasCBApplied`](crate::graphics_engine::render_block::RenderBlockTypeTerrainPatch::m_WasCBApplied)), bakes the hull/domain constants that the terrain
    /// hull and domain programs read at `cb1`:
    ///
    /// - `float4` 0: `xyz` = the normalized forward vector of the camera manager's *render* camera
    ///   (its `m_TransformF` third basis vector), `w` = `1.0` when the pass carries
    ///   [`RENDERSTATUS_REFLECTIONS`](crate::graphics_engine::render_pass::RenderStatus::RENDERSTATUS_REFLECTIONS) and [`m_EnableBackPatchCulling`](crate::graphics_engine::render_block::RenderBlockTypeTerrainPatch::m_EnableBackPatchCulling) is set,
    ///   else `0.0`. The hull program discards a patch when all three of its control-point normals
    ///   are beyond [`m_BackPatchCullThreshold`](crate::graphics_engine::render_block::RenderBlockTypeTerrainPatch::m_BackPatchCullThreshold) relative to that one
    ///   direction, so the test approximates the view vector for the whole patch by the camera axis.
    /// - `float4` 1..4: `rc->m_OffsetViewProjection`, the camera-relative view-projection the hull
    ///   program's frustum test projects each control point (expanded by the patch radius along its
    ///   normal) through; a patch whose expanded bounds fall entirely outside one clip plane is
    ///   discarded.
    /// - `float4` 5: `rc->CameraPosition` in `xyz`, with
    ///   [`m_EnableCullByDetail`](crate::graphics_engine::render_block::RenderBlockTypeTerrainPatch::m_EnableCullByDetail) converted to a float in `w`.
    /// - `float4` 6: the camera position again, with the type's tessellation distance in `w`.
    /// - `float4` 7..8: the tessellation factors (inner, edge, `1 / min-spacing`, sphere, normal
    ///   difference), then `m_BackPatchCullThreshold`, then the frustum-cull flag — `1.0` unless the
    ///   active pass is a shadow cascade or one of the passes named under
    ///   [`m_EnableFrustumPatchCulling`](crate::graphics_engine::render_block::RenderBlockTypeTerrainPatch::m_EnableFrustumPatchCulling), and `0.0` whenever
    ///   [`m_EnableFrustumPatchCulling`](crate::graphics_engine::render_block::RenderBlockTypeTerrainPatch::m_EnableFrustumPatchCulling) is clear — and a
    ///   half-resolution flag fixed at `1.0`.
    ///
    /// The buffer is then bound at hull and domain `cb1`, and the global view-projection constants at
    /// vertex `cb0`.
    pub unsafe fn SetupConstantBuffers(
        &mut self,
        render_context: *mut crate::graphics_engine::graphics_engine::RenderContext,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *mut Self,
                render_context: *mut crate::graphics_engine::graphics_engine::RenderContext,
            ) = ::std::mem::transmute(Self::SetupConstantBuffers_ADDRESS);
            f(self as *mut Self as _, render_context)
        }
    }
}
impl std::convert::AsRef<RenderBlockTypeTerrainPatch> for RenderBlockTypeTerrainPatch {
    fn as_ref(&self) -> &RenderBlockTypeTerrainPatch {
        self
    }
}
impl std::convert::AsMut<RenderBlockTypeTerrainPatch> for RenderBlockTypeTerrainPatch {
    fn as_mut(&mut self) -> &mut RenderBlockTypeTerrainPatch {
        self
    }
}
#[repr(C, align(8))]
/// The terrain setup render block *type* (`CRenderBlockTerrainSetup::CRenderBlockTypeTerrainSetup`):
/// owns the structured buffers the terrain compute passes fill (patch, triangle, quad, and detail
/// draw lists) and the compute programs that fill them.
pub struct RenderBlockTypeTerrainSetup {
    _field_0: [u8; 104],
    /// The detail draw list: the per-patch, per-detail-LOD 16-byte indirect draw-argument slots the
    /// terrain compute passes write and [`RenderBlockTerrainDetail::Draw`](crate::graphics_engine::render_block::RenderBlockTerrainDetail::Draw) draws from.
    pub m_DetailDrawList: *mut ::std::ffi::c_void,
}
fn _RenderBlockTypeTerrainSetup_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0x70], RenderBlockTypeTerrainSetup>([0u8; 0x70]);
    }
    unreachable!()
}
impl RenderBlockTypeTerrainSetup {
    pub unsafe fn get() -> Option<&'static mut Self> {
        unsafe {
            let ptr: *mut Self = *(5417914944usize as *mut *mut Self);
            ptr.as_mut()
        }
    }
}
impl RenderBlockTypeTerrainSetup {}
impl std::convert::AsRef<RenderBlockTypeTerrainSetup> for RenderBlockTypeTerrainSetup {
    fn as_ref(&self) -> &RenderBlockTypeTerrainSetup {
        self
    }
}
impl std::convert::AsMut<RenderBlockTypeTerrainSetup> for RenderBlockTypeTerrainSetup {
    fn as_mut(&mut self) -> &mut RenderBlockTypeTerrainSetup {
        self
    }
}
#[repr(C, align(8))]
/// The render block type that picks the plants a frame draws on the GPU
/// (`NGraphicsEngine::CRenderBlockVegUpdate::CRenderBlockVegUpdateType`). Its one block draws in
/// [`PRE_RP_VEGETATION_UPDATE`](crate::graphics_engine::render_engine::RenderPassId::PRE_RP_VEGETATION_UPDATE): from the
/// patches the vegetation system added for the frame, it tests every plant against the frusta of the camera, the
/// sun-shadow passes, and the reflective-shadow passes, and writes the ones that pass, with their draw
/// arguments, to buffers that the vegetation passes draw from. Only what the frusta come from is mapped.
pub struct RenderBlockTypeVegUpdate {
    _field_0: [u8; 352],
    /// The planes of the frusta, uploaded each frame: [`VegCullPlane`](crate::graphics_engine::render_block::VegCullPlane)s, the camera's six first.
    pub m_CullPlanes: *mut crate::graphics_engine::graphics_engine::HTextureBuffer_t,
    _field_168: [u8; 224],
    /// The constants of the update, uploaded each frame: they start as [`VegUpdateConstants`](crate::graphics_engine::render_block::VegUpdateConstants) does.
    pub m_Constants: *mut crate::graphics_engine::graphics_engine::HConstantBuffer_t,
    _field_250: [u8; 48],
}
fn _RenderBlockTypeVegUpdate_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0x280], RenderBlockTypeVegUpdate>([0u8; 0x280]);
    }
    unreachable!()
}
impl RenderBlockTypeVegUpdate {
    pub unsafe fn get() -> Option<&'static mut Self> {
        unsafe {
            let ptr: *mut Self = *(5417947752usize as *mut *mut Self);
            ptr.as_mut()
        }
    }
}
impl RenderBlockTypeVegUpdate {
    pub const SetupPerFrameData_ADDRESS: usize = 0x14034D960;
    /// Uploads the frame's constants and planes, just before the update is dispatched: the camera's from the
    /// camera manager's active camera, the shadow passes' from the shadow managers. `instances` is how many
    /// plants the patches hold.
    pub unsafe fn SetupPerFrameData(
        &self,
        ctx: *mut crate::graphics_engine::graphics_engine::HContext_t,
        instances: u32,
        frame: u32,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *const Self,
                ctx: *mut crate::graphics_engine::graphics_engine::HContext_t,
                instances: u32,
                frame: u32,
            ) = ::std::mem::transmute(Self::SetupPerFrameData_ADDRESS);
            f(self as *const Self as _, ctx, instances, frame)
        }
    }
}
impl std::convert::AsRef<RenderBlockTypeVegUpdate> for RenderBlockTypeVegUpdate {
    fn as_ref(&self) -> &RenderBlockTypeVegUpdate {
        self
    }
}
impl std::convert::AsMut<RenderBlockTypeVegUpdate> for RenderBlockTypeVegUpdate {
    fn as_mut(&mut self) -> &mut RenderBlockTypeVegUpdate {
        self
    }
}
#[repr(C, align(8))]
/// The `RenderBlockWeather` render block *type* (`NGraphicsEngine::CRenderBlockWeather::CRenderBlockTypeWeather`).
pub struct RenderBlockTypeWeather {}
impl RenderBlockTypeWeather {
    pub const Setup_ADDRESS: usize = 0x14039FBA0;
    /// The type-level per-pass setup (the `IRenderBlockType::Setup` override). Binds the forward lighting
    /// resources through
    /// [`LightManager::SetupForwardLightingResources`](crate::graphics_engine::light_manager::LightManager::SetupForwardLightingResources).
    pub unsafe fn Setup(
        &self,
        render_context: *mut crate::graphics_engine::graphics_engine::RenderContext,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *const Self,
                render_context: *mut crate::graphics_engine::graphics_engine::RenderContext,
            ) = ::std::mem::transmute(Self::Setup_ADDRESS);
            f(self as *const Self as _, render_context)
        }
    }
}
impl std::convert::AsRef<RenderBlockTypeWeather> for RenderBlockTypeWeather {
    fn as_ref(&self) -> &RenderBlockTypeWeather {
        self
    }
}
impl std::convert::AsMut<RenderBlockTypeWeather> for RenderBlockTypeWeather {
    fn as_mut(&mut self) -> &mut RenderBlockTypeWeather {
        self
    }
}
#[repr(C, align(8))]
/// The window render block *type* (`NGraphicsEngine::CRenderBlockWindow::CRenderBlockTypeWindow`). IDA
/// labels its `Setup` as `CRenderBlockFoliageType::Setup`; the vtable and
/// body identify it.
pub struct RenderBlockTypeWindow {}
impl RenderBlockTypeWindow {
    pub const SetupConstantBuffers_ADDRESS: usize = 0x140172AC0;
    /// Binds the per-pass constant buffers (the `IRenderBlockType::SetupConstantBuffers` override).
    pub unsafe fn SetupConstantBuffers(
        &self,
        render_context: *mut crate::graphics_engine::graphics_engine::RenderContext,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *const Self,
                render_context: *mut crate::graphics_engine::graphics_engine::RenderContext,
            ) = ::std::mem::transmute(Self::SetupConstantBuffers_ADDRESS);
            f(self as *const Self as _, render_context)
        }
    }
    pub const Setup_ADDRESS: usize = 0x1401847F0;
    /// The type-level per-pass setup (the `IRenderBlockType::Setup` override): binds the reflection
    /// textures, the forward lighting resources
    /// ([`LightManager::SetupForwardLightingResources`](crate::graphics_engine::light_manager::LightManager::SetupForwardLightingResources)),
    /// and the alpha-blended, depth-tested, depth-write-off state.
    pub unsafe fn Setup(
        &self,
        render_context: *mut crate::graphics_engine::graphics_engine::RenderContext,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *const Self,
                render_context: *mut crate::graphics_engine::graphics_engine::RenderContext,
            ) = ::std::mem::transmute(Self::Setup_ADDRESS);
            f(self as *const Self as _, render_context)
        }
    }
}
impl std::convert::AsRef<RenderBlockTypeWindow> for RenderBlockTypeWindow {
    fn as_ref(&self) -> &RenderBlockTypeWindow {
        self
    }
}
impl std::convert::AsMut<RenderBlockTypeWindow> for RenderBlockTypeWindow {
    fn as_mut(&mut self) -> &mut RenderBlockTypeWindow {
        self
    }
}
#[repr(C, align(8))]
/// The water-plane proxy that supplies depth to the screen-space reflection pass.
pub struct RenderBlockWaterReflectionPlane {
    _field_0: [u8; 24],
    /// The world transform of the proxy quad.
    pub m_WorldTransform: crate::types::math::Matrix4,
}
fn _RenderBlockWaterReflectionPlane_size_check() {
    unsafe {
        ::std::mem::transmute::<
            [u8; 0x58],
            RenderBlockWaterReflectionPlane,
        >([0u8; 0x58]);
    }
    unreachable!()
}
impl RenderBlockWaterReflectionPlane {
    pub const Draw_ADDRESS: usize = 0x140184540;
    /// Uploads the offset world-view-projection matrix to the WaterMask vertex program and draws the quad against the downsampled scene depth.
    pub unsafe fn Draw(
        &self,
        rc: *mut crate::graphics_engine::graphics_engine::RenderContext,
        info: *const crate::graphics_engine::render_block::RBIInfo,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *const Self,
                rc: *mut crate::graphics_engine::graphics_engine::RenderContext,
                info: *const crate::graphics_engine::render_block::RBIInfo,
            ) = ::std::mem::transmute(Self::Draw_ADDRESS);
            f(self as *const Self as _, rc, info)
        }
    }
}
impl std::convert::AsRef<RenderBlockWaterReflectionPlane>
for RenderBlockWaterReflectionPlane {
    fn as_ref(&self) -> &RenderBlockWaterReflectionPlane {
        self
    }
}
impl std::convert::AsMut<RenderBlockWaterReflectionPlane>
for RenderBlockWaterReflectionPlane {
    fn as_mut(&mut self) -> &mut RenderBlockWaterReflectionPlane {
        self
    }
}
#[repr(C, align(8))]
/// The window render block (`NGraphicsEngine::CRenderBlockWindow`): alpha-blended glass, the
/// vehicles' windows and the world's panes, drawn with the window shader, and with its damage when
/// the instance carries window metadata
/// ([`MetaWindow`](crate::graphics_engine::window_damage::MetaWindow)).
pub struct RenderBlockWindow {}
impl RenderBlockWindow {
    pub const Draw_ADDRESS: usize = 0x1401A2C70;
    /// Draws the block for the current pass. Nothing is drawn while the instance's colour alpha
    /// (the byte [`RBIInfo::m_aColor`](crate::graphics_engine::render_block::RBIInfo::m_aColor)
    /// holds) is zero, nor in the two outline-effect passes. Otherwise it sets the world and
    /// world-view-projection constants and the damage weights and the alpha for the window shader,
    /// binds the damage points of the instance's window metadata, when it has some, through the
    /// list's constant buffer, and draws the glass: back faces then front faces, or front faces only
    /// for a single-sided block.
    pub unsafe fn Draw(
        &self,
        render_context: *mut crate::graphics_engine::graphics_engine::RenderContext,
        info: *const crate::graphics_engine::render_block::RBIInfo,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *const Self,
                render_context: *mut crate::graphics_engine::graphics_engine::RenderContext,
                info: *const crate::graphics_engine::render_block::RBIInfo,
            ) = ::std::mem::transmute(Self::Draw_ADDRESS);
            f(self as *const Self as _, render_context, info)
        }
    }
}
impl RenderBlockWindow {
    /// The address of the `CRenderBlockWindow` virtual table, by which a render block is told to be
    /// a window.
    pub const VFTABLE: u64 = 5405627096;
}
impl std::convert::AsRef<RenderBlockWindow> for RenderBlockWindow {
    fn as_ref(&self) -> &RenderBlockWindow {
        self
    }
}
impl std::convert::AsMut<RenderBlockWindow> for RenderBlockWindow {
    fn as_mut(&mut self) -> &mut RenderBlockWindow {
        self
    }
}
#[repr(C, align(8))]
/// The [`RenderPass`](crate::graphics_engine::render_pass::RenderPass) that lights the characters' skin (`CScreenSpaceSubSurfaceSkinPass`), in
/// [`RP_SCREEN_SPACE_SUBSURFACE_SKIN`](crate::graphics_engine::render_engine::RenderPassId::RP_SCREEN_SPACE_SUBSURFACE_SKIN).
/// Its `Draw` appends its one [`RenderBlockScreenSpaceSubSurfaceSkin`](crate::graphics_engine::render_block::RenderBlockScreenSpaceSubSurfaceSkin) to
/// [`m_CurrentAddList`](crate::graphics_engine::render_pass::RenderPass::m_CurrentAddList), to be drawn the next frame, and then draws the
/// list. Its targets are of the display's size.
pub struct ScreenSpaceSubSurfaceSkinPass {
    _field_0: [u8; 2336],
    /// The light on the skin (`"ScreenSpaceSkinDiffuse"`), which the block's first draw writes from the
    /// G-buffer. The blur's later steps add onto it.
    pub m_SkinDiffuseTexture: *mut crate::graphics_engine::texture::Texture,
    _field_928: [u8; 40],
    /// The blurred light (`"ScreenSpaceSubSurfaceSkin"`), which the deferred lighting reads on fragment
    /// texture slot 25 unless [`m_ClearTargets`](crate::graphics_engine::render_block::ScreenSpaceSubSurfaceSkinPass::m_ClearTargets) is set.
    pub m_OutputTexture: *mut crate::graphics_engine::texture::Texture,
    _field_958: [u8; 8],
    /// The render setups the block's draws bind, each with the main depth buffer: the first for the
    /// light, and the rest for the blur's steps, the sixth writing
    /// [`m_OutputTexture`](crate::graphics_engine::render_block::ScreenSpaceSubSurfaceSkinPass::m_OutputTexture).
    pub m_RenderSetups: [*mut crate::graphics_engine::graphics_engine::HRenderSetup_t; 6],
    _field_990: [u8; 72],
    /// Set while the targets have not been cleared since they were made. The block's draw then clears
    /// them whole; otherwise it relies on
    /// [`RP_CLEAR_SCREEN_SPACE_SUBSURFACE_SKIN`](crate::graphics_engine::render_engine::RenderPassId::RP_CLEAR_SCREEN_SPACE_SUBSURFACE_SKIN),
    /// later in the frame, which wipes the skin it drew and clears this.
    pub m_ClearTargets: bool,
    _field_9d9: [u8; 7],
}
fn _ScreenSpaceSubSurfaceSkinPass_size_check() {
    unsafe {
        ::std::mem::transmute::<
            [u8; 0x9E0],
            ScreenSpaceSubSurfaceSkinPass,
        >([0u8; 0x9E0]);
    }
    unreachable!()
}
impl ScreenSpaceSubSurfaceSkinPass {}
impl std::convert::AsRef<ScreenSpaceSubSurfaceSkinPass>
for ScreenSpaceSubSurfaceSkinPass {
    fn as_ref(&self) -> &ScreenSpaceSubSurfaceSkinPass {
        self
    }
}
impl std::convert::AsMut<ScreenSpaceSubSurfaceSkinPass>
for ScreenSpaceSubSurfaceSkinPass {
    fn as_mut(&mut self) -> &mut ScreenSpaceSubSurfaceSkinPass {
        self
    }
}
#[derive(Copy, Clone)]
#[repr(C, align(8))]
/// A skinned draw batch within a character render block. The vertex data references palette slots;
/// `BatchToSkeletonLookup` maps each slot to its skeleton bone index when the palette is built
/// (`SetMatrixPalette`), so the batch's lookup table enumerates exactly the bones its geometry is
/// weighted to.
pub struct SkinBatch {
    pub BatchToSkeletonLookup: *mut i16,
    pub BatchSize: i32,
    /// The batch's index count (indices, not triangles; `DrawBatches` divides by 3).
    pub Size: i32,
    /// The batch's start offset in the block's index buffer.
    pub Offset: i32,
    _field_14: [u8; 4],
}
fn _SkinBatch_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0x18], SkinBatch>([0u8; 0x18]);
    }
    unreachable!()
}
impl SkinBatch {}
impl std::convert::AsRef<SkinBatch> for SkinBatch {
    fn as_ref(&self) -> &SkinBatch {
        self
    }
}
impl std::convert::AsMut<SkinBatch> for SkinBatch {
    fn as_mut(&mut self) -> &mut SkinBatch {
        self
    }
}
#[repr(C, align(8))]
/// The stars' render block *type* (`NGraphicsEngine::CStarsRenderBlock::CStarsRenderBlockType`): the
/// night sky's stars, drawn in
/// [`RP_STARS`](crate::graphics_engine::render_engine::RenderPassId::RP_STARS) as one non-indexed draw of a quad
/// per star at the far plane.
pub struct StarsRenderBlockType {}
impl StarsRenderBlockType {
    pub const Setup_ADDRESS: usize = 0x1403A16C0;
    /// Binds the state and the programs the stars draw with, and stages the extent of a star's quad in
    /// clip units in vertex `cb1[4]` and their brightness and alpha in fragment `cb1[0]`. The vertical extent
    /// is one over 720 whatever the display, and the horizontal one is that times the display's height
    /// over its width, from [`GetDeviceInfo`](crate::graphics_engine::device::GetDeviceInfo). The vertex program
    /// scales both by the star's own size.
    pub unsafe fn Setup(
        &self,
        render_context: *mut crate::graphics_engine::graphics_engine::RenderContext,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *const Self,
                render_context: *mut crate::graphics_engine::graphics_engine::RenderContext,
            ) = ::std::mem::transmute(Self::Setup_ADDRESS);
            f(self as *const Self as _, render_context)
        }
    }
}
impl std::convert::AsRef<StarsRenderBlockType> for StarsRenderBlockType {
    fn as_ref(&self) -> &StarsRenderBlockType {
        self
    }
}
impl std::convert::AsMut<StarsRenderBlockType> for StarsRenderBlockType {
    fn as_mut(&mut self) -> &mut StarsRenderBlockType {
        self
    }
}
#[repr(i32)]
#[derive(PartialEq, Eq, PartialOrd, Ord, Debug, Copy, Clone)]
/// The hull-clip variant a [`RenderBlockTerrain`](crate::graphics_engine::render_block::RenderBlockTerrain) draws with
/// (`NRenderBlockTerrain::ETerrainHullClipType`), returned by
/// [`HullClipType`](crate::graphics_engine::render_block::RenderBlockTerrain::HullClipType). It indexes the type's hull-program table.
pub enum TerrainHullClipType {
    TERRAIN_HULL_CLIP_DISABLED = 0isize as _,
    TERRAIN_HULL_CLIP_BETWEEN_LODS = 1isize as _,
    TERRAIN_HULL_CLIP_UNDER_WATER = 2isize as _,
    TERRAIN_HULL_CLIP_DETAIL = 3isize as _,
    TERRAIN_HULL_CLIP_TYPE_COUNT = 4isize as _,
}
fn _TerrainHullClipType_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0x4], TerrainHullClipType>([0u8; 0x4]);
    }
    unreachable!()
}
#[repr(i32)]
#[derive(PartialEq, Eq, PartialOrd, Ord, Debug, Copy, Clone)]
/// Whether the WaveWorks water draws with the tessellated shader permutations
/// (`CNvWaterHighEndRenderBlockType::ETessellationOptions`), read from
/// [`NvWaterHighEndRenderBlockType::m_TessellationOptions`](crate::graphics_engine::render_block::NvWaterHighEndRenderBlockType::m_TessellationOptions).
pub enum TessellationOptions {
    E_TESSELLATION_OPTIONS_OFF = 0isize as _,
    E_TESSELLATION_OPTIONS_ON = 1isize as _,
    E_TESSELLATION_OPTIONS_COUNT = 2isize as _,
}
fn _TessellationOptions_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0x4], TessellationOptions>([0u8; 0x4]);
    }
    unreachable!()
}
#[repr(C, align(8))]
/// The tree-impostor render block (`CTreeImpostorRB`): far-distance flat billboard cards that replace
/// full tree meshes at range.
pub struct TreeImpostorRB {}
impl TreeImpostorRB {
    pub const Draw_ADDRESS: usize = 0x14034F520;
    /// Issues the impostor cards as a single non-instanced [`DrawIndexed`](crate::graphics_engine::draw::DrawIndexed) over a static quad index
    /// buffer (`6 * min(card_count, 0x1400)` indices); the vertex shader keys off
    /// `SV_VertexID` (`card = id >> 2`, `corner = id & 3`), pulling each card's world position, size, and
    /// atlas data from a texture buffer bound at vertex slot 0. The card orientation (facing) is computed
    /// in the vertex shader from the render camera carried in the engine's global per-view billboard
    /// constant buffer (the translation-bearing `m_ViewProjectionF`); the block stages only per-draw
    /// scalars on `cb1`. The [`RENDERSTATUS_SHADOWMAP`](crate::graphics_engine::render_pass::RenderStatus::RENDERSTATUS_SHADOWMAP)
    /// bits of
    /// [`RenderContext::m_RenderStatus`](crate::graphics_engine::graphics_engine::RenderContext::m_RenderStatus)
    /// select the depth/shadow vertex- and fragment-program permutations. The vertex shader writes `SV_Position` directly; the index and instance counts are
    /// CPU-supplied, so no part of this block's submission is GPU-driven.
    pub unsafe fn Draw(
        &self,
        render_context: *mut crate::graphics_engine::graphics_engine::RenderContext,
        info: *const crate::graphics_engine::render_block::RBIInfo,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *const Self,
                render_context: *mut crate::graphics_engine::graphics_engine::RenderContext,
                info: *const crate::graphics_engine::render_block::RBIInfo,
            ) = ::std::mem::transmute(Self::Draw_ADDRESS);
            f(self as *const Self as _, render_context, info)
        }
    }
}
impl std::convert::AsRef<TreeImpostorRB> for TreeImpostorRB {
    fn as_ref(&self) -> &TreeImpostorRB {
        self
    }
}
impl std::convert::AsMut<TreeImpostorRB> for TreeImpostorRB {
    fn as_mut(&mut self) -> &mut TreeImpostorRB {
        self
    }
}
#[repr(C, align(8))]
/// The tree-impostor render block *type* (`CTreeImpostorRB::CTreeImpostorRBType`).
pub struct TreeImpostorRBType {}
impl TreeImpostorRBType {
    pub const Create_ADDRESS: usize = 0x14034EBD0;
    /// Creates the type's GPU resources ([`RenderBlockTypeBase::Create`](crate::graphics_engine::render_engine::RenderBlockTypeBase::Create)): builds the static quad
    /// index buffer the impostor cards draw from and loads the program permutations.
    pub unsafe fn Create(
        &mut self,
        resource_context: *const crate::graphics_engine::render_engine::ResourceContext,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *mut Self,
                resource_context: *const crate::graphics_engine::render_engine::ResourceContext,
            ) = ::std::mem::transmute(Self::Create_ADDRESS);
            f(self as *mut Self as _, resource_context)
        }
    }
    pub const Setup_ADDRESS: usize = 0x14034EEF0;
    /// Binds the state every impostor draw in the pass shares: blend, alpha test, cull, the atlas
    /// textures and sampler, the quad index buffer, and the per-pass vertex `cb1` scalars. Outside
    /// the shadow passes (the
    /// [`RENDERSTATUS_SHADOWMAP`](crate::graphics_engine::render_pass::RenderStatus::RENDERSTATUS_SHADOWMAP)
    /// bits of [`RenderContext::m_RenderStatus`](crate::graphics_engine::graphics_engine::RenderContext::m_RenderStatus))
    /// it stages the vertex shader's `PixelSize` in `cb1` register 3 as one over
    /// [`RenderContext::m_DisplayWidth`](crate::graphics_engine::graphics_engine::RenderContext::m_DisplayWidth)
    /// and [`m_DisplayHeight`](crate::graphics_engine::graphics_engine::RenderContext::m_DisplayHeight). The
    /// vertex shader divides the clip-space extent of each card by it to get the card's footprint in
    /// pixels, which the pixel shader scales its atlas-coordinate derivatives by. In the shadow passes
    /// the same register carries a light-space axis instead.
    pub unsafe fn Setup(
        &mut self,
        render_context: *mut crate::graphics_engine::graphics_engine::RenderContext,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *mut Self,
                render_context: *mut crate::graphics_engine::graphics_engine::RenderContext,
            ) = ::std::mem::transmute(Self::Setup_ADDRESS);
            f(self as *mut Self as _, render_context)
        }
    }
}
impl std::convert::AsRef<TreeImpostorRBType> for TreeImpostorRBType {
    fn as_ref(&self) -> &TreeImpostorRBType {
        self
    }
}
impl std::convert::AsMut<TreeImpostorRBType> for TreeImpostorRBType {
    fn as_mut(&mut self) -> &mut TreeImpostorRBType {
        self
    }
}
#[derive(Copy, Clone)]
#[repr(C, align(4))]
/// A plane of a frustum as the plants are tested against it: a box is outside when the dot products of its
/// lowest and highest corners with the two normals add up to more than the distance.
/// [`Camera::m_AABNormal`](crate::camera::camera::Camera::m_AABNormal) holds the two of plane `i` at `2 * i`, and
/// [`Camera::m_Distance`](crate::camera::camera::Camera::m_Distance) its distance.
pub struct VegCullPlane {
    pub m_Distance: f32,
    pub m_NormalMin: crate::types::math::Vector3,
    pub m_NormalMax: crate::types::math::Vector3,
}
fn _VegCullPlane_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0x1C], VegCullPlane>([0u8; 0x1C]);
    }
    unreachable!()
}
impl VegCullPlane {}
impl std::convert::AsRef<VegCullPlane> for VegCullPlane {
    fn as_ref(&self) -> &VegCullPlane {
        self
    }
}
impl std::convert::AsMut<VegCullPlane> for VegCullPlane {
    fn as_mut(&mut self) -> &mut VegCullPlane {
        self
    }
}
#[derive(Copy, Clone)]
#[repr(C, align(4))]
/// The start of the constants of [`RenderBlockTypeVegUpdate`](crate::graphics_engine::render_block::RenderBlockTypeVegUpdate).
pub struct VegUpdateConstants {
    /// Where the camera is.
    pub m_CameraPosition: crate::types::math::Vector3,
    _field_c: [u8; 36],
    /// The camera's [`m_AABNormal`](crate::camera::camera::Camera::m_AABNormal), with its
    /// [`m_Distance`](crate::camera::camera::Camera::m_Distance) in the fourth components of the first six and zero in the
    /// rest.
    pub m_AABNormal: [crate::types::math::Vector4; 12],
}
fn _VegUpdateConstants_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0xF0], VegUpdateConstants>([0u8; 0xF0]);
    }
    unreachable!()
}
impl VegUpdateConstants {}
impl std::convert::AsRef<VegUpdateConstants> for VegUpdateConstants {
    fn as_ref(&self) -> &VegUpdateConstants {
        self
    }
}
impl std::convert::AsMut<VegUpdateConstants> for VegUpdateConstants {
    fn as_mut(&mut self) -> &mut VegUpdateConstants {
        self
    }
}
#[repr(C, align(8))]
/// The water-box render block (`NGraphicsEngine::CWaterBoxRenderBlock`): one bounded water volume.
pub struct WaterBoxRenderBlock {}
impl WaterBoxRenderBlock {
    pub const Draw_ADDRESS: usize = 0x14033B090;
    /// Draws the box volume: the ten-triangle interior hull when the volume-rendering flag is set, and
    /// then — unless the surface-rendering flag is set — the two-triangle top face with the near or
    /// far surface permutation chosen by the camera's distance to the box. Both are plain
    /// [`DrawIndexed`](crate::graphics_engine::draw::DrawIndexed) calls over the type's shared geometry, and both consume the screen-lookup
    /// matrix [`WaterBoxRenderBlockType::Setup`](crate::graphics_engine::render_block::WaterBoxRenderBlockType::Setup) staged for the pass.
    pub unsafe fn Draw(
        &self,
        rc: *mut crate::graphics_engine::graphics_engine::RenderContext,
        info: *const crate::graphics_engine::render_block::RBIInfo,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *const Self,
                rc: *mut crate::graphics_engine::graphics_engine::RenderContext,
                info: *const crate::graphics_engine::render_block::RBIInfo,
            ) = ::std::mem::transmute(Self::Draw_ADDRESS);
            f(self as *const Self as _, rc, info)
        }
    }
    pub const DrawSurface_ADDRESS: usize = 0x140355800;
    /// Draws the box's tessellated surface grid (162 triangles) in the surface-rendering mode, staging
    /// the box's own world transform — a scale by the box half-extents plus a camera-relative
    /// translation — on **vertex slot 2, registers 0..3** first. It stages no view-projection; the
    /// screen-lookup matrix is whatever
    /// [`WaterBoxRenderBlockType::Setup`](crate::graphics_engine::render_block::WaterBoxRenderBlockType::Setup) last left on vertex slot 1.
    /// [`DrawWaterBoxSurface`](crate::graphics_engine::render_block::DrawWaterBoxSurface) runs the same body inline over every visible
    /// registered water box.
    ///
    /// The `waterboxsurface` vertex shader consumes those two stagings as `cb1[0..3]` (the box
    /// transform) and `cb1[4..7]` (the screen lookup), and takes its clip position from the *global*
    /// vertex constant buffer instead: it adds the camera world position at `cb0[4]` to the
    /// camera-relative transformed vertex, recovering an absolute world position, and multiplies that
    /// by the full, translation-bearing view-projection at `cb0[0..3]` — not the translation-free
    /// [`RenderContext::m_OffsetViewProjection`](crate::graphics_engine::graphics_engine::RenderContext::m_OffsetViewProjection)
    /// at `cb0[29..32]` that the camera-relative model families use. It is the only member of the
    /// water-box family that builds clip that way; the volume permutations drawn by
    /// [`Draw`](crate::graphics_engine::render_block::WaterBoxRenderBlock::Draw) go through the block type's own staging.
    pub unsafe fn DrawSurface(
        &self,
        rc: *mut crate::graphics_engine::graphics_engine::RenderContext,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *const Self,
                rc: *mut crate::graphics_engine::graphics_engine::RenderContext,
            ) = ::std::mem::transmute(Self::DrawSurface_ADDRESS);
            f(self as *const Self as _, rc)
        }
    }
}
impl std::convert::AsRef<WaterBoxRenderBlock> for WaterBoxRenderBlock {
    fn as_ref(&self) -> &WaterBoxRenderBlock {
        self
    }
}
impl std::convert::AsMut<WaterBoxRenderBlock> for WaterBoxRenderBlock {
    fn as_mut(&mut self) -> &mut WaterBoxRenderBlock {
        self
    }
}
#[repr(C, align(8))]
/// The water-box render block *type*
/// (`NGraphicsEngine::CWaterBoxRenderBlock::CWaterBoxRenderBlockType`): the per-pass setup for the
/// `waterbox`, `waterboxbelow`, `waterboxsurface`, and `waterboxclear` permutations that render the
/// bounded water volumes (pools, tanks, interiors) placed in the world as `NWater::SWaterBox`.
pub struct WaterBoxRenderBlockType {}
impl WaterBoxRenderBlockType {
    pub const Setup_ADDRESS: usize = 0x140369020;
    /// Binds the water-box render state, textures, and samplers, stages `cbWaterConsts.WaterConsts` on
    /// **vertex slot 1, registers 4..7**, and hands the fragment stage the inverse view-projection and
    /// the water tuning.
    ///
    /// The vertex constant is
    /// [`RenderContext::m_OffsetViewProjection`](crate::graphics_engine::graphics_engine::RenderContext::m_OffsetViewProjection)
    /// post-multiplied by the same NDC→texture bias
    /// [`WaterHighEndRenderBlockType::Setup`](crate::graphics_engine::render_block::WaterHighEndRenderBlockType::Setup) applies, and it feeds
    /// the same projective-`TEXCOORD1` screen-lookup idiom in the `waterbox*` shaders.
    ///
    /// The whole body is conditional on the water-box manager's mode flags: it runs only when the
    /// volume-rendering flag is set or the surface-rendering flag is clear, so in surface-only mode it
    /// stages nothing and the surface path relies on
    /// [`SetupSurface`](crate::graphics_engine::render_block::WaterBoxRenderBlockType::SetupSurface) instead.
    pub unsafe fn Setup(
        &self,
        rc: *mut crate::graphics_engine::graphics_engine::RenderContext,
        vertex_declaration: *mut crate::graphics_engine::graphics_engine::HVertexDeclaration_t,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *const Self,
                rc: *mut crate::graphics_engine::graphics_engine::RenderContext,
                vertex_declaration: *mut crate::graphics_engine::graphics_engine::HVertexDeclaration_t,
            ) = ::std::mem::transmute(Self::Setup_ADDRESS);
            f(self as *const Self as _, rc, vertex_declaration)
        }
    }
    pub const SetupSurface_ADDRESS: usize = 0x14033B210;
    /// The alternative setup for the surface-rendering mode: binds the tessellated surface grid's
    /// vertex declaration, stream, and index buffer, sets the stencil test that keeps the surface
    /// inside the box, and sizes the vertex constant buffer at slot 2. Stages no view-projection of
    /// its own.
    pub unsafe fn SetupSurface(
        &self,
        rc: *mut crate::graphics_engine::graphics_engine::RenderContext,
        vertex_declaration: *mut crate::graphics_engine::graphics_engine::HVertexDeclaration_t,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *const Self,
                rc: *mut crate::graphics_engine::graphics_engine::RenderContext,
                vertex_declaration: *mut crate::graphics_engine::graphics_engine::HVertexDeclaration_t,
            ) = ::std::mem::transmute(Self::SetupSurface_ADDRESS);
            f(self as *const Self as _, rc, vertex_declaration)
        }
    }
}
impl std::convert::AsRef<WaterBoxRenderBlockType> for WaterBoxRenderBlockType {
    fn as_ref(&self) -> &WaterBoxRenderBlockType {
        self
    }
}
impl std::convert::AsMut<WaterBoxRenderBlockType> for WaterBoxRenderBlockType {
    fn as_mut(&mut self) -> &mut WaterBoxRenderBlockType {
        self
    }
}
#[repr(C, align(8))]
/// The legacy high-end water render block (`NGraphicsEngine::CWaterHighEndRenderBlock`): one water
/// patch of the ocean/lake surface grid, drawn with the shader permutations set up by
/// [`WaterHighEndRenderBlockType`](crate::graphics_engine::render_block::WaterHighEndRenderBlockType).
pub struct WaterHighEndRenderBlock {}
impl WaterHighEndRenderBlock {
    pub const Draw_ADDRESS: usize = 0x140356CC0;
    /// Selects the vertex/fragment program permutation from the patch's distance to the camera (a far
    /// pair beyond 1024 m, otherwise one of three LOD pairs), stages the patch's own position and
    /// scale on vertex slot 2 register 0, binds the shared water vertex stream, and issues the patch's
    /// quads through the block's internal `DrawQuads` ([`DrawIndexed`](crate::graphics_engine::draw::DrawIndexed) per admitted quad). The
    /// screen-space lookup matrix it draws with is the one
    /// [`WaterHighEndRenderBlockType::Setup`](crate::graphics_engine::render_block::WaterHighEndRenderBlockType::Setup) staged for the pass;
    /// nothing here restages it.
    pub unsafe fn Draw(
        &self,
        rc: *mut crate::graphics_engine::graphics_engine::RenderContext,
        info: *const crate::graphics_engine::render_block::RBIInfo,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *const Self,
                rc: *mut crate::graphics_engine::graphics_engine::RenderContext,
                info: *const crate::graphics_engine::render_block::RBIInfo,
            ) = ::std::mem::transmute(Self::Draw_ADDRESS);
            f(self as *const Self as _, rc, info)
        }
    }
}
impl std::convert::AsRef<WaterHighEndRenderBlock> for WaterHighEndRenderBlock {
    fn as_ref(&self) -> &WaterHighEndRenderBlock {
        self
    }
}
impl std::convert::AsMut<WaterHighEndRenderBlock> for WaterHighEndRenderBlock {
    fn as_mut(&mut self) -> &mut WaterHighEndRenderBlock {
        self
    }
}
#[repr(C, align(8))]
/// The legacy (non-NVIDIA WaveWorks) high-end water render block *type*
/// (`NGraphicsEngine::CWaterHighEndRenderBlock::CWaterHighEndRenderBlockType`): the shared per-pass
/// setup for the `waterhighend`, `waterbelow`, and `watershader_lod0/1/2` shader permutations, which
/// the engine selects at the lower water-quality settings in place of the WaveWorks path.
pub struct WaterHighEndRenderBlockType {}
impl WaterHighEndRenderBlockType {
    pub const Setup_ADDRESS: usize = 0x1403692E0;
    /// Binds the water render state (alpha blend, depth test and write, back-face cull), the five
    /// water textures and samplers, the wave-table vertex constants, and the fragment constants for
    /// the water tuning — then stages the block type's `TypeConstants.ReflectionViewProj` on **vertex
    /// slot 1, registers 1..4**.
    ///
    /// That matrix is
    /// [`RenderContext::m_ViewProjectionF`](crate::graphics_engine::graphics_engine::RenderContext::m_ViewProjectionF)
    /// post-multiplied (row-vector convention, so the bias applies to the projected result) by the
    /// constant NDC→texture bias
    /// `{0.5,0,0,0 / 0,0.5,0,0 / 0,0,1,0 / 0.5,0.5,0,1}`. The vertex shaders transform the water
    /// vertex by it with a multiply-add chain over those four registers and pass the `(u·w, v·w, w)`
    /// components on as a projective `TEXCOORD1`; the pixel shaders divide by `w` to get the
    /// screen-space UV they sample `ReflectionMap`, `RefractionMap`, and `DepthMap` with. The NDC→UV
    /// half-scale is therefore already folded into the CPU-side matrix rather than done in the shader,
    /// and the UV it produces is normalized over the *viewport* the matrix was built for.
    ///
    /// The fragment stage separately receives the inverse of
    /// [`RenderContext::m_ViewProjectionF`](crate::graphics_engine::graphics_engine::RenderContext::m_ViewProjectionF)
    /// at fragment slot 1 registers 3..6 for its own depth reconstruction.
    pub unsafe fn Setup(
        &self,
        rc: *mut crate::graphics_engine::graphics_engine::RenderContext,
        vertex_declaration: *mut crate::graphics_engine::graphics_engine::HVertexDeclaration_t,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *const Self,
                rc: *mut crate::graphics_engine::graphics_engine::RenderContext,
                vertex_declaration: *mut crate::graphics_engine::graphics_engine::HVertexDeclaration_t,
            ) = ::std::mem::transmute(Self::Setup_ADDRESS);
            f(self as *const Self as _, rc, vertex_declaration)
        }
    }
}
impl std::convert::AsRef<WaterHighEndRenderBlockType> for WaterHighEndRenderBlockType {
    fn as_ref(&self) -> &WaterHighEndRenderBlockType {
        self
    }
}
impl std::convert::AsMut<WaterHighEndRenderBlockType> for WaterHighEndRenderBlockType {
    fn as_mut(&mut self) -> &mut WaterHighEndRenderBlockType {
        self
    }
}
/// The pointer holding the atmospheric-scattering block type singleton.
pub unsafe fn get_g_RenderBlockTypeAtmosphericScattering() -> &'static mut *mut crate::graphics_engine::render_block::RenderBlockTypeAtmosphericScattering {
    unsafe {
        &mut *(0x142EF52F0
            as *mut *mut crate::graphics_engine::render_block::RenderBlockTypeAtmosphericScattering)
    }
}
pub const DrawWaterBoxSurface_ADDRESS: usize = 0x140368C70;
/// Draws every registered water box's surface grid, under the water-box manager's critical section:
/// for each box, frustum-culls it against `CCameraManager::GetRenderCamera()`, stages the box
/// transform — `CMatrix4f::Scaling` by the box half-extents, with the translation set to the box
/// centre minus the render context's camera world position — on **vertex constant-buffer bank 2,
/// registers 0..3**, and issues the grid as a plain [`DrawIndexed`](crate::graphics_engine::draw::DrawIndexed) (162 primitives, or 6 in the
/// manager's simplified mode). Inlined from
/// [`WaterBoxRenderBlock::DrawSurface`](crate::graphics_engine::render_block::WaterBoxRenderBlock::DrawSurface), whose doc records the
/// clip path the `waterboxsurface` shader builds from it. Called by
/// [`NvWaterHighEndRenderBlock::Draw`](crate::graphics_engine::render_block::NvWaterHighEndRenderBlock::Draw) once the ocean quadtree is
/// down.
pub unsafe fn DrawWaterBoxSurface(
    rc: *mut crate::graphics_engine::graphics_engine::RenderContext,
) {
    unsafe {
        let f: unsafe extern "system" fn(
            rc: *mut crate::graphics_engine::graphics_engine::RenderContext,
        ) = ::std::mem::transmute(DrawWaterBoxSurface_ADDRESS);
        f(rc)
    }
}
pub const SetupWaterBoxSurface_ADDRESS: usize = 0x140355120;
/// Binds the water-box surface state ahead of [`DrawWaterBoxSurface`](crate::graphics_engine::render_block::DrawWaterBoxSurface): under the
/// same critical section, and only when at least one box is registered, it fetches the shared
/// [`WaterBoxRenderBlockType`](crate::graphics_engine::render_block::WaterBoxRenderBlockType) off the first box's render block and forwards
/// to [`SetupSurface`](crate::graphics_engine::render_block::WaterBoxRenderBlockType::SetupSurface).
pub unsafe fn SetupWaterBoxSurface(
    rc: *mut crate::graphics_engine::graphics_engine::RenderContext,
) {
    unsafe {
        let f: unsafe extern "system" fn(
            rc: *mut crate::graphics_engine::graphics_engine::RenderContext,
        ) = ::std::mem::transmute(SetupWaterBoxSurface_ADDRESS);
        f(rc)
    }
}
pub const WaveWorksSimulationStep_ADDRESS: usize = 0x140336CE0;
/// Advances the WaveWorks ocean simulation one step and blocks until its displacement readback is
/// available (`GFSDK_WaveWorks_Simulation_Simulation` — a helper in the game's own image, named by
/// its telemetry zone, not an export of `gfsdk_waveworks.win64.dll`).
///
/// Sets the simulation time, then loops `WaitStagingCursor` + `KickD3D11` until the staging cursor
/// reports the readback is no longer in flight, and archives the resulting displacement snapshot —
/// which is what the CPU-side wave-height and buoyancy queries
/// (`GFSDK_WaveWorks_Simulation_GetArchivedDisplacements`) read. Finally restores the D3D state the
/// kick changed from the shared savestate.
///
/// Called once per frame from [`NvWaterHighEndRenderBlock::Draw`](crate::graphics_engine::render_block::NvWaterHighEndRenderBlock::Draw).
/// It is not idempotent: each call archives another displacement snapshot and can block on the
/// staging cursor.
pub unsafe fn WaveWorksSimulationStep(
    render_time: f64,
    gfx_context: *mut ::std::ffi::c_void,
    kick_id: *mut u64,
    simulation: *mut ::std::ffi::c_void,
    savestate: *mut ::std::ffi::c_void,
) {
    unsafe {
        let f: unsafe extern "system" fn(
            render_time: f64,
            gfx_context: *mut ::std::ffi::c_void,
            kick_id: *mut u64,
            simulation: *mut ::std::ffi::c_void,
            savestate: *mut ::std::ffi::c_void,
        ) = ::std::mem::transmute(WaveWorksSimulationStep_ADDRESS);
        f(render_time, gfx_context, kick_id, simulation, savestate)
    }
}
