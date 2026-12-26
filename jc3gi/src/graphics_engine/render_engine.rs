#![cfg_attr(any(), rustfmt::skip)]
#[repr(C, align(8))]
/// The abstract render-block type interface (`NGraphicsEngine::IRenderBlockType`): the per-type
/// singleton every render block's `GetType` returns, holding the type's shaders and per-pass setup.
/// Mapped by vtable only.
pub struct RenderBlockTypeBase {
    vftable: *const crate::graphics_engine::render_engine::RenderBlockTypeBaseVftable,
}
fn _RenderBlockTypeBase_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0x8], RenderBlockTypeBase>([0u8; 0x8]);
    }
    unreachable!()
}
impl RenderBlockTypeBase {
    pub fn vftable(
        &self,
    ) -> *const crate::graphics_engine::render_engine::RenderBlockTypeBaseVftable {
        self.vftable
            as *const crate::graphics_engine::render_engine::RenderBlockTypeBaseVftable
    }
    pub const SetupLightingTextures_ADDRESS: usize = 0x140101160;
    /// Binds the per-frame lighting textures and samplers every lit render block type shares
    /// (`CRenderBlockType::SetupLightingTextures`, static): the lighting samplers on fragment sampler
    /// slots 10 and 11, the environment cube map on fragment texture slot 11 (cleared when null), the
    /// light falloff texture on slot 12, [`RenderContext::m_LightLookup`](crate::graphics_engine::graphics_engine::RenderContext::m_LightLookup) on slot 31, and the terrain
    /// horizon maps [`RenderContext::m_HorizonMap0`](crate::graphics_engine::graphics_engine::RenderContext::m_HorizonMap0) and [`RenderContext::m_HorizonMap1`](crate::graphics_engine::graphics_engine::RenderContext::m_HorizonMap1) on slots 44
    /// and 45 (each replaced by
    /// [`ShadowManager::m_HorizonMapFallback`](crate::graphics_engine::shadow_manager::ShadowManager::m_HorizonMapFallback)
    /// when null).
    pub unsafe fn SetupLightingTextures(
        ctx: *const crate::graphics_engine::graphics_engine::RenderContext,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                ctx: *const crate::graphics_engine::graphics_engine::RenderContext,
            ) = ::std::mem::transmute(Self::SetupLightingTextures_ADDRESS);
            f(ctx)
        }
    }
    pub const SetupForwardLightingResources_ADDRESS: usize = 0x140101250;
    /// Binds the forward-lighting resources (`CRenderBlockType::SetupForwardLightingResources`,
    /// static): [`RenderContext::m_LightBuffer`](crate::graphics_engine::graphics_engine::RenderContext::m_LightBuffer) as fragment constant buffer 3, the first GBuffer
    /// texture ([`GraphicsEngine::m_GBufferTexture`](crate::graphics_engine::graphics_engine::GraphicsEngine::m_GBufferTexture)`[0]`)
    /// on fragment texture slot 15, then [`SetupLightingTextures`](crate::graphics_engine::render_engine::RenderBlockTypeBase::SetupLightingTextures).
    pub unsafe fn SetupForwardLightingResources(
        ctx: *const crate::graphics_engine::graphics_engine::RenderContext,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                ctx: *const crate::graphics_engine::graphics_engine::RenderContext,
            ) = ::std::mem::transmute(Self::SetupForwardLightingResources_ADDRESS);
            f(ctx)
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
    /// [`Destroy`](crate::graphics_engine::render_engine::RenderBlockTypeBase::Destroy) followed by [`Create`](crate::graphics_engine::render_engine::RenderBlockTypeBase::Create) rebuilds the resources.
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
    /// per type run (vtable slot [`IsEnabled`](crate::graphics_engine::render_engine::RenderBlockTypeBase::IsEnabled)) and skips every block whose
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
    /// [`IsEnabled`](crate::graphics_engine::render_engine::RenderBlockTypeBase::IsEnabled) implementation alone decides whether its blocks draw.
    pub unsafe fn Disable(&mut self) {
        unsafe {
            let f = (&raw const (*self.vftable()).Disable).read();
            f(self as *mut Self as _)
        }
    }
}
impl std::convert::AsRef<RenderBlockTypeBase> for RenderBlockTypeBase {
    fn as_ref(&self) -> &RenderBlockTypeBase {
        self
    }
}
impl std::convert::AsMut<RenderBlockTypeBase> for RenderBlockTypeBase {
    fn as_mut(&mut self) -> &mut RenderBlockTypeBase {
        self
    }
}
#[repr(C, align(8))]
pub struct RenderBlockTypeBaseVftable {
    _vfunc_0: unsafe extern "system" fn(
        this: *mut crate::graphics_engine::render_engine::RenderBlockTypeBase,
    ),
    /// Creates the type's GPU resources (shaders, buffers) against the given
    /// `SResourceContext`. Each type's `RegisterType` calls this at startup with the render
    /// engine's own resource context.
    pub Create: unsafe extern "system" fn(
        this: *mut crate::graphics_engine::render_engine::RenderBlockTypeBase,
        resource_context: *mut crate::graphics_engine::render_engine::ResourceContext,
    ),
    /// Destroys the type's GPU resources.
    pub Destroy: unsafe extern "system" fn(
        this: *mut crate::graphics_engine::render_engine::RenderBlockTypeBase,
        resource_context: *mut crate::graphics_engine::render_engine::ResourceContext,
    ),
    /// Recreates the type's GPU resources against the given `SResourceContext`.
    /// `CRenderEngine::RecreateRenderBlockTypes` calls this on every registered type with the
    /// render engine's own resource context (the settings-change path). Several types,
    /// including the terrain setup types, implement it as a no-op; for those, only
    /// [`Destroy`](crate::graphics_engine::render_engine::RenderBlockTypeBase::Destroy) followed by [`Create`](crate::graphics_engine::render_engine::RenderBlockTypeBase::Create) rebuilds the resources.
    pub Recreate: unsafe extern "system" fn(
        this: *mut crate::graphics_engine::render_engine::RenderBlockTypeBase,
        resource_context: *mut crate::graphics_engine::render_engine::ResourceContext,
    ),
    /// Returns the type's display name (e.g. `"VolumetricTerrain"`, `"TerrainPatch"`).
    pub GetTypeName: unsafe extern "system" fn(
        this: *const crate::graphics_engine::render_engine::RenderBlockTypeBase,
    ) -> *const u8,
    /// Returns the type's name hash (the registry sort key).
    pub GetHash: unsafe extern "system" fn(
        this: *const crate::graphics_engine::render_engine::RenderBlockTypeBase,
    ) -> u32,
    _vfunc_6: unsafe extern "system" fn(
        this: *mut crate::graphics_engine::render_engine::RenderBlockTypeBase,
    ),
    _vfunc_7: unsafe extern "system" fn(
        this: *mut crate::graphics_engine::render_engine::RenderBlockTypeBase,
    ),
    _vfunc_8: unsafe extern "system" fn(
        this: *mut crate::graphics_engine::render_engine::RenderBlockTypeBase,
    ),
    _vfunc_9: unsafe extern "system" fn(
        this: *mut crate::graphics_engine::render_engine::RenderBlockTypeBase,
    ),
    _vfunc_10: unsafe extern "system" fn(
        this: *mut crate::graphics_engine::render_engine::RenderBlockTypeBase,
    ),
    _vfunc_11: unsafe extern "system" fn(
        this: *mut crate::graphics_engine::render_engine::RenderBlockTypeBase,
    ),
    _vfunc_12: unsafe extern "system" fn(
        this: *mut crate::graphics_engine::render_engine::RenderBlockTypeBase,
    ),
    _vfunc_13: unsafe extern "system" fn(
        this: *mut crate::graphics_engine::render_engine::RenderBlockTypeBase,
    ),
    _vfunc_14: unsafe extern "system" fn(
        this: *mut crate::graphics_engine::render_engine::RenderBlockTypeBase,
    ),
    _vfunc_15: unsafe extern "system" fn(
        this: *mut crate::graphics_engine::render_engine::RenderBlockTypeBase,
    ),
    _vfunc_16: unsafe extern "system" fn(
        this: *mut crate::graphics_engine::render_engine::RenderBlockTypeBase,
    ),
    _vfunc_17: unsafe extern "system" fn(
        this: *mut crate::graphics_engine::render_engine::RenderBlockTypeBase,
    ),
    /// Whether render passes draw blocks of this type: `CRenderPass::DoDraw` dispatches this
    /// per type run (vtable slot [`IsEnabled`](crate::graphics_engine::render_engine::RenderBlockTypeBase::IsEnabled)) and skips every block whose
    /// type reports disabled. The base implementation is compiled to a
    /// constant `true`.
    pub IsEnabled: unsafe extern "system" fn(
        this: *const crate::graphics_engine::render_engine::RenderBlockTypeBase,
    ) -> bool,
    /// Enables drawing of this type's blocks. The base implementation is
    /// compiled to a no-op (the enabled flag was optimized out).
    pub Enable: unsafe extern "system" fn(
        this: *mut crate::graphics_engine::render_engine::RenderBlockTypeBase,
    ),
    /// Disables drawing of this type's blocks. The base implementation is
    /// compiled to a no-op (the enabled flag was optimized out), so a type's
    /// [`IsEnabled`](crate::graphics_engine::render_engine::RenderBlockTypeBase::IsEnabled) implementation alone decides whether its blocks draw.
    pub Disable: unsafe extern "system" fn(
        this: *mut crate::graphics_engine::render_engine::RenderBlockTypeBase,
    ),
}
fn _RenderBlockTypeBaseVftable_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0xA8], RenderBlockTypeBaseVftable>([0u8; 0xA8]);
    }
    unreachable!()
}
impl RenderBlockTypeBaseVftable {}
impl std::convert::AsRef<RenderBlockTypeBaseVftable> for RenderBlockTypeBaseVftable {
    fn as_ref(&self) -> &RenderBlockTypeBaseVftable {
        self
    }
}
impl std::convert::AsMut<RenderBlockTypeBaseVftable> for RenderBlockTypeBaseVftable {
    fn as_mut(&mut self) -> &mut RenderBlockTypeBaseVftable {
        self
    }
}
#[derive(Copy, Clone)]
#[repr(C, align(8))]
/// One entry in the global render-block-type registry: the type's hash (its `GetHash`) and the
/// type object.
pub struct RenderBlockTypeEntry {
    pub m_Hash: u32,
    _field_4: [u8; 4],
    pub m_Type: *mut crate::graphics_engine::render_engine::RenderBlockTypeBase,
}
fn _RenderBlockTypeEntry_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0x10], RenderBlockTypeEntry>([0u8; 0x10]);
    }
    unreachable!()
}
impl RenderBlockTypeEntry {}
impl std::convert::AsRef<RenderBlockTypeEntry> for RenderBlockTypeEntry {
    fn as_ref(&self) -> &RenderBlockTypeEntry {
        self
    }
}
impl std::convert::AsMut<RenderBlockTypeEntry> for RenderBlockTypeEntry {
    fn as_mut(&mut self) -> &mut RenderBlockTypeEntry {
        self
    }
}
#[repr(C, align(8))]
/// The engine's fixed-size table of *every* live [`RenderBlockTypeBase`](crate::graphics_engine::render_engine::RenderBlockTypeBase) instance, distinct from the
/// [`RenderBlockTypeRegistry`](crate::graphics_engine::render_engine::RenderBlockTypeRegistry) below. `IRenderBlockType`'s constructor (also inlined at many
/// construction sites) scans this table for the first null slot, stores the instance there,
/// and records the slot index in the object; the destructor clears the slot again. Every render-block
/// type therefore appears here the moment it is constructed, whether or not it is later handed to
/// `CRenderBlockFactory::AddType` — so this table, minus the registry, is the set of types that draw
/// but cannot be reached through the registry.
///
/// The slots are raw `IRenderBlockType*` with no hash alongside; a type's name comes from its own
/// [`GetTypeName`](crate::graphics_engine::render_engine::RenderBlockTypeBase::GetTypeName). The constructor breaks into the debugger if the
/// table is full.
///
/// The table is **not** compacted: the destructor nulls only the slot its own object claimed, so a
/// type destroyed out of construction order leaves a hole with occupied slots after it, and the next
/// construction refills that hole rather than appending. Occupied slots can therefore sit anywhere
/// among the [`CAPACITY`](crate::graphics_engine::render_engine::RenderBlockTypeInstances::CAPACITY) slots, with nulls between them. The engine's own reader,
/// `CGPUProfiler::DrawDrawCallPanel`, indexes every slot and skips nulls to label its per-type
/// draw-call rows.
pub struct RenderBlockTypeInstances {}
impl RenderBlockTypeInstances {}
impl RenderBlockTypeInstances {
    /// The first slot of the table.
    pub const ADDRESS: u64 = 5417824192;
    /// The number of slots; the constructor's scan bound is the address one past the last slot
    /// ([`ADDRESS`](crate::graphics_engine::render_engine::RenderBlockTypeInstances::ADDRESS) + [`CAPACITY`](crate::graphics_engine::render_engine::RenderBlockTypeInstances::CAPACITY) slots).
    pub const CAPACITY: u64 = 128;
}
impl std::convert::AsRef<RenderBlockTypeInstances> for RenderBlockTypeInstances {
    fn as_ref(&self) -> &RenderBlockTypeInstances {
        self
    }
}
impl std::convert::AsMut<RenderBlockTypeInstances> for RenderBlockTypeInstances {
    fn as_mut(&mut self) -> &mut RenderBlockTypeInstances {
        self
    }
}
#[repr(C, align(8))]
/// The global render-block-type registry that `CRenderEngine::AddType` and `RemoveType` maintain
/// (the leading fields of the `CRenderBlockFactory` object): a vector of
/// [`RenderBlockTypeEntry`](crate::graphics_engine::render_engine::RenderBlockTypeEntry), kept sorted by type hash for binary search. The factory itself sits
/// behind a pointer in static storage.
pub struct RenderBlockTypeRegistry {
    pub m_Types: crate::types::std_vector::Vector<
        crate::graphics_engine::render_engine::RenderBlockTypeEntry,
    >,
}
fn _RenderBlockTypeRegistry_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0x20], RenderBlockTypeRegistry>([0u8; 0x20]);
    }
    unreachable!()
}
impl RenderBlockTypeRegistry {}
impl std::convert::AsRef<RenderBlockTypeRegistry> for RenderBlockTypeRegistry {
    fn as_ref(&self) -> &RenderBlockTypeRegistry {
        self
    }
}
impl std::convert::AsMut<RenderBlockTypeRegistry> for RenderBlockTypeRegistry {
    fn as_mut(&mut self) -> &mut RenderBlockTypeRegistry {
        self
    }
}
#[repr(C, align(8))]
pub struct RenderEngine {
    _field_0: [u8; 8],
    /// The coarse depth pre-pass, [`RP_Z_COARSE_PASS`](crate::graphics_engine::render_engine::RenderPassId::RP_Z_COARSE_PASS).
    pub m_CoarseZPass: *mut crate::graphics_engine::render_pass::RenderPass,
    /// The depth pre-pass, [`RP_Z_PASS`](crate::graphics_engine::render_engine::RenderPassId::RP_Z_PASS).
    pub m_ZPass: *mut crate::graphics_engine::render_pass::RenderPass,
    /// The depth and velocity pass, [`RP_Z_AND_VELOCITY_PASS`](crate::graphics_engine::render_engine::RenderPassId::RP_Z_AND_VELOCITY_PASS).
    pub m_ZAndVelocityPass: *mut crate::graphics_engine::render_pass::RenderPass,
    /// The road junctions' pass, [`RP_ROAD_JUNCTION`](crate::graphics_engine::render_engine::RenderPassId::RP_ROAD_JUNCTION).
    pub m_RoadJunctionPass: *mut crate::graphics_engine::render_pass::RenderPass,
    /// The opaque road junctions' pass,
    /// [`RP_ROAD_JUNCTION_OPAQUE`](crate::graphics_engine::render_engine::RenderPassId::RP_ROAD_JUNCTION_OPAQUE).
    pub m_RoadJunctionOpaquePass: *mut crate::graphics_engine::render_pass::RenderPass,
    _field_30: [u8; 16],
    /// The particle tessellation factor scale, adapted each frame by
    /// [`BeginParticlePassGpuTimingQuery`](crate::graphics_engine::render_engine::RenderEngine::BeginParticlePassGpuTimingQuery): lowered by 0.1 while
    /// the particle pass's average GPU time exceeds 5 ms, raised by 0.1 below 4 ms, and clamped to at
    /// most 1.
    pub m_TessFactorScale: f32,
    /// Set while the particle pass's average GPU time is above the heavy-load threshold, cleared once
    /// it falls below 5 ms.
    pub m_ParticlePassGpuIntense: bool,
    _field_45: [u8; 3],
    /// The GPU timing query bracketing the particle pass.
    pub m_ParticlePassGpuTimingQuery: crate::graphics_engine::gpu_profiler::RenderPassGpuTimingQuery,
    /// The per-pass render-block-item lists: one vector of [`RenderPass`](crate::graphics_engine::render_pass::RenderPass) pointers per pass id.
    /// [`DrawRenderPassRange`](crate::graphics_engine::render_engine::RenderEngine::DrawRenderPassRange) and the per-frame list rotation walk
    /// this.
    pub m_RenderPasses: [crate::types::std_vector::Vector<
        *mut crate::graphics_engine::render_pass::RenderPass,
    >; 157],
    _field_1420: [u8; 80],
    /// The time of day in hours, copied per pass into
    /// [`RenderContext::m_TimeOfDay`](crate::graphics_engine::graphics_engine::RenderContext::m_TimeOfDay).
    pub m_TimeOfDay: f32,
    /// The frame delta time in seconds, copied per pass into
    /// [`RenderContext::m_Dt`](crate::graphics_engine::graphics_engine::RenderContext::m_Dt).
    pub m_Dt: f32,
    /// The wind animation phase, copied per pass into
    /// [`RenderContext::m_WindAnimation`](crate::graphics_engine::graphics_engine::RenderContext::m_WindAnimation).
    pub m_WindAnimation: f32,
    /// The accumulated frame time, copied per pass into the render context and staged as the
    /// GlobalConstants frame-time term.
    pub m_AccFrameTime: u32,
    _field_1480: [u8; 184],
    /// The height of the water the shaders fog what lies under. While the active camera is above the
    /// water it is
    /// [`water_level_at_camera`](crate::water_patch_manager::get_water_level_at_camera), waves and all, and once
    /// the camera is under a wave it is
    /// [`average_water_level_at_camera`](crate::water_patch_manager::get_average_water_level_at_camera), without
    /// them. The full lighting program fogs nothing for a camera above this height, and the volumetric fog
    /// ends its march at it on the way to what lies below
    /// ([`RenderBlockFogVolume::Draw`](crate::graphics_engine::render_block::RenderBlockFogVolume::Draw)). So a
    /// camera between the calm level and a crest over it gets neither the fog nor the glow of the water.
    /// The water patch manager writes it once a frame.
    pub m_ActiveWaterPlaneLevel: f32,
    _field_153c: [u8; 28],
    /// The precipitation density, copied per pass into
    /// [`RenderContext::m_PrecipitationDensity`](crate::graphics_engine::graphics_engine::RenderContext::m_PrecipitationDensity).
    pub m_PrecipitationDensity: f32,
    /// The sun direction, copied per pass into
    /// [`RenderContext::m_SunVector`](crate::graphics_engine::graphics_engine::RenderContext::m_SunVector).
    pub m_SunVector: crate::types::math::Vector3,
    /// The wind strength, copied per pass into
    /// [`RenderContext::m_WindStrength`](crate::graphics_engine::graphics_engine::RenderContext::m_WindStrength).
    pub m_WindStrength: f32,
    _field_156c: [u8; 132],
    /// The sun backlight colour. [`SetGlobalShaderConstants`](crate::graphics_engine::render_engine::RenderEngine::SetGlobalShaderConstants) stages
    /// it scaled by [`m_SunBacklightDiffuseMultiplier`](crate::graphics_engine::render_engine::RenderEngine::m_SunBacklightDiffuseMultiplier) and
    /// [`m_SunBacklightSpecularMultiplier`](crate::graphics_engine::render_engine::RenderEngine::m_SunBacklightSpecularMultiplier) into the fragment
    /// GlobalConstants.
    pub m_SunBacklightColor: crate::types::math::Vector3,
    /// The diffuse multiplier of [`m_SunBacklightColor`](crate::graphics_engine::render_engine::RenderEngine::m_SunBacklightColor).
    pub m_SunBacklightDiffuseMultiplier: f32,
    /// The specular multiplier of [`m_SunBacklightColor`](crate::graphics_engine::render_engine::RenderEngine::m_SunBacklightColor).
    pub m_SunBacklightSpecularMultiplier: f32,
    /// The minimum sun elevation angle in radians. [`SetGlobalShaderConstants`](crate::graphics_engine::render_engine::RenderEngine::SetGlobalShaderConstants)
    /// rotates the staged sun direction up toward [`vector3_up`](crate::types::math::get_vector3_up) whenever its elevation is below
    /// this angle.
    pub m_SunBacklightHeightClamp: f32,
    /// The sun shadow colour, staged scaled by
    /// [`m_SunShadowDiffuseMultiplier`](crate::graphics_engine::render_engine::RenderEngine::m_SunShadowDiffuseMultiplier) and
    /// [`m_SunShadowSpecularMultiplier`](crate::graphics_engine::render_engine::RenderEngine::m_SunShadowSpecularMultiplier).
    pub m_SunShadowColor: crate::types::math::Vector3,
    /// The diffuse multiplier of [`m_SunShadowColor`](crate::graphics_engine::render_engine::RenderEngine::m_SunShadowColor).
    pub m_SunShadowDiffuseMultiplier: f32,
    /// The specular multiplier of [`m_SunShadowColor`](crate::graphics_engine::render_engine::RenderEngine::m_SunShadowColor).
    pub m_SunShadowSpecularMultiplier: f32,
    _field_161c: [u8; 132],
    /// The ring of scene-colour copies (the screen-space refraction source).
    /// `CRenderEngine::UpdateRenderContextGlobals` hands the current one to
    /// [`RenderContext::m_BackBufferTexture`](crate::graphics_engine::graphics_engine::RenderContext::m_BackBufferTexture).
    pub m_BackBufferCopy: [*mut crate::graphics_engine::graphics_engine::HTexture_t; 4],
    /// The current slot of [`m_BackBufferCopy`](crate::graphics_engine::render_engine::RenderEngine::m_BackBufferCopy). The
    /// [`GraphicsEngine::Draw`](crate::graphics_engine::graphics_engine::GraphicsEngine::Draw) prologue
    /// advances it once per frame, wrapping at [`m_BackBufferCopyCount`](crate::graphics_engine::render_engine::RenderEngine::m_BackBufferCopyCount).
    pub m_CurrBackBufferCopy: u32,
    /// The number of slots in use in [`m_BackBufferCopy`](crate::graphics_engine::render_engine::RenderEngine::m_BackBufferCopy).
    pub m_BackBufferCopyCount: u32,
    /// The scene depth copy, handed to
    /// [`RenderContext::m_DepthBufferTexture`](crate::graphics_engine::graphics_engine::RenderContext::m_DepthBufferTexture).
    pub m_DepthBufferCopy: *mut crate::graphics_engine::graphics_engine::HTexture_t,
    /// The vertex GlobalConstants constant buffer
    /// ([`RenderContext::m_VPGlobals`](crate::graphics_engine::graphics_engine::RenderContext::m_VPGlobals)).
    pub m_VPGlobals: *mut ::std::ffi::c_void,
    /// The fragment GlobalConstants constant buffer
    /// ([`RenderContext::m_FPGlobals`](crate::graphics_engine::graphics_engine::RenderContext::m_FPGlobals)).
    pub m_FPGlobals: *mut ::std::ffi::c_void,
    _field_16e0: [u8; 496],
    /// The render engine's embedded [`ResourceContext`](crate::graphics_engine::render_engine::ResourceContext). `RecreateRenderBlockTypes` passes a
    /// pointer to this field to every type's [`Recreate`](crate::graphics_engine::render_engine::RenderBlockTypeBase::Recreate), and each
    /// type's `RegisterType` passes it to [`Create`](crate::graphics_engine::render_engine::RenderBlockTypeBase::Create) at startup.
    pub m_ResourceContext: crate::graphics_engine::render_engine::ResourceContext,
    _field_18f0: [u8; 8],
    /// Set while the planar/environment reflection passes draw; `CRenderPass::SetupRenderContext`
    /// maps it to
    /// [`RENDERSTATUS_REFLECTIONS`](crate::graphics_engine::render_pass::RenderStatus::RENDERSTATUS_REFLECTIONS).
    pub m_IsRenderingReflections: bool,
    /// Set while the dynamic shadow passes draw
    /// ([`RENDERSTATUS_DYNAMIC_SHADOWMAP`](crate::graphics_engine::render_pass::RenderStatus::RENDERSTATUS_DYNAMIC_SHADOWMAP)).
    pub m_IsRenderingDynamicShadowMap: bool,
    /// Set while the static shadow passes draw
    /// ([`RENDERSTATUS_STATIC_SHADOWMAP`](crate::graphics_engine::render_pass::RenderStatus::RENDERSTATUS_STATIC_SHADOWMAP)).
    pub m_IsRenderingStaticShadowMap: bool,
    /// Set while the reflective shadow map passes draw
    /// ([`RENDERSTATUS_RSM`](crate::graphics_engine::render_pass::RenderStatus::RENDERSTATUS_RSM)).
    pub m_IsRenderingReflectiveShadowMap: bool,
    _field_18fc: [u8; 32],
    /// The CPU staging copy of the global vertex-program constant buffer (the shaders'
    /// `GlobalConstants` cbuffer at vertex slot 0, one float4 row per element).
    /// [`SetGlobalShaderProgramCameraConstants`](crate::graphics_engine::render_engine::RenderEngine::SetGlobalShaderProgramCameraConstants)
    /// fills the per-view rows from a [`RenderContext`](crate::graphics_engine::graphics_engine::RenderContext), the fog and atmosphere setters fill rows
    /// 14--24, and [`SetAllGlobalShaderProgramConstants`](crate::graphics_engine::render_engine::RenderEngine::SetAllGlobalShaderProgramConstants)
    /// uploads the whole block to the GPU. Row layout (row = float4 index): 0--3 the full
    /// (translation-bearing) view-projection, 4 the camera world position, 5 the camera forward
    /// axis, 9 the render camera's world position with `w = 1` (written only by
    /// [`SetGlobalShaderConstants`](crate::graphics_engine::render_engine::RenderEngine::SetGlobalShaderConstants), from
    /// `CCameraManager::GetRenderCamera`, so a pass whose context carries another camera keeps the
    /// render camera's position here while rows 4 and 5 follow the pass; the road surfaces and the
    /// `roadbias` model permutations subtract this row, not row 4, before the offset
    /// view-projection), 14--24 fog and atmospheric scattering,
    /// 29--32 the translation-free
    /// [`m_OffsetViewProjection`](crate::graphics_engine::graphics_engine::RenderContext::m_OffsetViewProjection)
    /// (the matrix camera-relative opaque geometry multiplies by), 33--36 the previous
    /// view-projection, 37 frame time and dt, 38--43 the frustum planes, 44--47 the previous
    /// offset view-projection, and 48 the previous camera position.
    pub m_VPGlobalConstData: [crate::types::math::Vector4; 49],
    /// The CPU staging copy of the global fragment-program constant buffer (the shaders'
    /// `GlobalConstants` cbuffer at fragment slot 0, one float4 row per element): lighting,
    /// wetness, shadow, and per-view camera rows filled by
    /// [`SetGlobalShaderConstants`](crate::graphics_engine::render_engine::RenderEngine::SetGlobalShaderConstants), uploaded by
    /// [`SetAllGlobalShaderProgramConstants`](crate::graphics_engine::render_engine::RenderEngine::SetAllGlobalShaderProgramConstants). Row 0 `.w`
    /// is the sea level, row 7 `.w` is [`m_ActiveWaterPlaneLevel`](crate::graphics_engine::render_engine::RenderEngine::m_ActiveWaterPlaneLevel), and
    /// row 8 `.zw` is `(1 / DisplayWidth, 1 / DisplayHeight)` from `Graphics::GetDeviceInfo` (the device
    /// display size, not the bound render setup's).
    pub m_FPGlobalConstData: [crate::types::math::Vector4; 95],
    _field_221c: [u8; 4],
}
fn _RenderEngine_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0x2220], RenderEngine>([0u8; 0x2220]);
    }
    unreachable!()
}
impl RenderEngine {
    pub unsafe fn get() -> Option<&'static mut Self> {
        unsafe {
            let ptr: *mut Self = *(5417799192usize as *mut *mut Self);
            ptr.as_mut()
        }
    }
}
impl RenderEngine {
    pub const InitializeSystem_ADDRESS: usize = 0x1401AD550;
    /// The one-time startup of the render engine (`CRenderEngine::InitializeSystem`). Among its setup
    /// of the render passes it registers the Z-and-velocity pass's two depth buckets
    /// ([`RenderPass::Z_AND_VELOCITY_DEPTH_SQ_NEAR`](crate::graphics_engine::render_pass::RenderPass::Z_AND_VELOCITY_DEPTH_SQ_NEAR) and
    /// [`RenderPass::Z_AND_VELOCITY_DEPTH_SQ_FAR`](crate::graphics_engine::render_pass::RenderPass::Z_AND_VELOCITY_DEPTH_SQ_FAR)).
    pub unsafe fn InitializeSystem(&mut self, ctx: *const ::std::ffi::c_void) -> bool {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *mut Self,
                ctx: *const ::std::ffi::c_void,
            ) -> bool = ::std::mem::transmute(Self::InitializeSystem_ADDRESS);
            f(self as *mut Self as _, ctx)
        }
    }
    pub const BeginParticlePassGpuTimingQuery_ADDRESS: usize = 0x140173960;
    /// Begins the particle pass's GPU timing query and adapts
    /// [`m_TessFactorScale`](crate::graphics_engine::render_engine::RenderEngine::m_TessFactorScale) and
    /// [`m_ParticlePassGpuIntense`](crate::graphics_engine::render_engine::RenderEngine::m_ParticlePassGpuIntense) from its average GPU time.
    pub unsafe fn BeginParticlePassGpuTimingQuery(
        &mut self,
        ctx: *mut crate::graphics_engine::graphics_engine::HContext_t,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *mut Self,
                ctx: *mut crate::graphics_engine::graphics_engine::HContext_t,
            ) = ::std::mem::transmute(Self::BeginParticlePassGpuTimingQuery_ADDRESS);
            f(self as *mut Self as _, ctx)
        }
    }
    pub const SetFog_ADDRESS: usize = 0x140184F40;
    /// Builds the two-layer fog GlobalConstants from the render engine's time-of-day fog colours and
    /// distance and height ramps, using the render camera height
    /// ([`RenderContext::m_RenderCameraPosition`](crate::graphics_engine::graphics_engine::RenderContext::m_RenderCameraPosition)`.y`).
    /// `reflected` substitutes a fixed height of 1024 for the camera height (the reflection passes).
    /// Called at the tail of [`SetGlobalShaderConstants`](crate::graphics_engine::render_engine::RenderEngine::SetGlobalShaderConstants) and
    /// [`SetGlobalShaderProgramCameraConstants`](crate::graphics_engine::render_engine::RenderEngine::SetGlobalShaderProgramCameraConstants).
    pub unsafe fn SetFog(
        &mut self,
        ctx: *const crate::graphics_engine::graphics_engine::RenderContext,
        reflected: bool,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *mut Self,
                ctx: *const crate::graphics_engine::graphics_engine::RenderContext,
                reflected: bool,
            ) = ::std::mem::transmute(Self::SetFog_ADDRESS);
            f(self as *mut Self as _, ctx, reflected)
        }
    }
    pub const PostDraw_ADDRESS: usize = 0x1401C2350;
    /// The late render-pass step: finalizes and copies render targets under the context mutex.
    pub unsafe fn PostDraw(
        &mut self,
        context: *const crate::graphics_engine::graphics_engine::HContext_t,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *mut Self,
                context: *const crate::graphics_engine::graphics_engine::HContext_t,
            ) = ::std::mem::transmute(Self::PostDraw_ADDRESS);
            f(self as *mut Self as _, context)
        }
    }
    pub const DrawRenderPassRange_ADDRESS: usize = 0x140186600;
    /// Draws every render block in the half-open pass-index range `[first, last)`: for each pass it
    /// walks the [`RenderPass`](crate::graphics_engine::render_pass::RenderPass) list and vtable-dispatches each block.
    pub unsafe fn DrawRenderPassRange(
        &mut self,
        ctx: *mut crate::graphics_engine::graphics_engine::HContext_t,
        setup: *mut crate::graphics_engine::graphics_engine::HRenderSetup_t,
        first: crate::graphics_engine::render_engine::RenderPassId,
        last: crate::graphics_engine::render_engine::RenderPassId,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *mut Self,
                ctx: *mut crate::graphics_engine::graphics_engine::HContext_t,
                setup: *mut crate::graphics_engine::graphics_engine::HRenderSetup_t,
                first: crate::graphics_engine::render_engine::RenderPassId,
                last: crate::graphics_engine::render_engine::RenderPassId,
            ) = ::std::mem::transmute(Self::DrawRenderPassRange_ADDRESS);
            f(self as *mut Self as _, ctx, setup, first, last)
        }
    }
    pub const PreDraw_ADDRESS: usize = 0x140186760;
    /// The pre-pass step: iterates the pre-pass ids from
    /// [`RP_TERRAINPATCH_CLEAR`](crate::graphics_engine::render_engine::RenderPassId::RP_TERRAINPATCH_CLEAR) through
    /// [`RP_RAIN_OCCLUDER`](crate::graphics_engine::render_engine::RenderPassId::RP_RAIN_OCCLUDER) (terrain-patch prep, the sky lighting
    /// LUT, planar and environment reflections, cloud shadows, vegetation, the static and dynamic
    /// sun-shadow cascade atlas, the reflective-shadow passes, the water-simulation compute, and the
    /// rain occluder) and vtable-dispatches each [`RenderPass`](crate::graphics_engine::render_pass::RenderPass)'s `Draw`, feeding it the render
    /// context. Called from `HandleDrawThreadTask` before the GBuffer range. Each pass's
    /// [`m_Enabled`](crate::graphics_engine::render_pass::RenderPassState::m_Enabled) gates whether it draws.
    /// The pre-pass cameras are the sun, reflection, and world-space cameras (the pass's own external
    /// camera), not the render camera. The exception is terrain-patch prep
    /// ([`RP_TERRAINPATCH_CLEAR`](crate::graphics_engine::render_engine::RenderPassId::RP_TERRAINPATCH_CLEAR) through
    /// [`RP_TERRAINPATCH_ENUMERATION`](crate::graphics_engine::render_engine::RenderPassId::RP_TERRAINPATCH_ENUMERATION)), which falls
    /// through to the render camera.
    pub unsafe fn PreDraw(
        &mut self,
        ctx: *mut crate::graphics_engine::graphics_engine::HContext_t,
    ) -> u64 {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *mut Self,
                ctx: *mut crate::graphics_engine::graphics_engine::HContext_t,
            ) -> u64 = ::std::mem::transmute(Self::PreDraw_ADDRESS);
            f(self as *mut Self as _, ctx)
        }
    }
    pub const DrawGBuffer_ADDRESS: usize = 0x140186810;
    /// The GBuffer fill: binds two global textures on fragment texture slots 40 and 41 (and a sampler
    /// on slot 9), then draws the GBuffer pass range (the depth and
    /// velocity prefix, static and dynamic models, and decals).
    pub unsafe fn DrawGBuffer(
        &mut self,
        ctx: *mut crate::graphics_engine::graphics_engine::HContext_t,
        a3: i64,
        a4: *mut crate::graphics_engine::graphics_engine::HTexture_t,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *mut Self,
                ctx: *mut crate::graphics_engine::graphics_engine::HContext_t,
                a3: i64,
                a4: *mut crate::graphics_engine::graphics_engine::HTexture_t,
            ) = ::std::mem::transmute(Self::DrawGBuffer_ADDRESS);
            f(self as *mut Self as _, ctx, a3, a4)
        }
    }
    pub const Draw_ADDRESS: usize = 0x1401868A0;
    /// Lighting, reflections, opaque, environment, water, and transparency: draws the scene pass
    /// range, then clears the global texture samplers.
    pub unsafe fn Draw(
        &mut self,
        ctx: *mut crate::graphics_engine::graphics_engine::HContext_t,
    ) -> u64 {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *mut Self,
                ctx: *mut crate::graphics_engine::graphics_engine::HContext_t,
            ) -> u64 = ::std::mem::transmute(Self::Draw_ADDRESS);
            f(self as *mut Self as _, ctx)
        }
    }
    pub const DrawPosteffects_ADDRESS: usize = 0x140186910;
    /// The post-effects pass: draws the `RP_POSTEFFECTS` range, whose block is
    /// [`RenderBlockPostEffects::Draw`](crate::graphics_engine::post_effects::RenderBlockPostEffects::Draw).
    pub unsafe fn DrawPosteffects(
        &mut self,
        ctx: *mut crate::graphics_engine::graphics_engine::HContext_t,
        setup: *mut crate::graphics_engine::graphics_engine::HRenderSetup_t,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *mut Self,
                ctx: *mut crate::graphics_engine::graphics_engine::HContext_t,
                setup: *mut crate::graphics_engine::graphics_engine::HRenderSetup_t,
            ) = ::std::mem::transmute(Self::DrawPosteffects_ADDRESS);
            f(self as *mut Self as _, ctx, setup)
        }
    }
    pub const SetGlobalShaderConstants_ADDRESS: usize = 0x140185740;
    /// Uploads the global per-view constant buffer for the frame: lighting, fog, wetness, and the
    /// render camera's full (translation-bearing) view-projection and world position. This drives
    /// screen-space and non-geometry work, not opaque-geometry vertex placement. It first rebuilds the
    /// lighting frame constant buffer relative to the render camera position
    /// ([`LightManager::ApplyDynamicLights`](crate::graphics_engine::light_manager::LightManager::ApplyDynamicLights))
    /// and copies the light manager's per-frame resources into `ctx`
    /// ([`LightManager::UpdateRenderContext`](crate::graphics_engine::light_manager::LightManager::UpdateRenderContext)).
    pub unsafe fn SetGlobalShaderConstants(
        &mut self,
        ctx: *mut crate::graphics_engine::graphics_engine::RenderContext,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *mut Self,
                ctx: *mut crate::graphics_engine::graphics_engine::RenderContext,
            ) = ::std::mem::transmute(Self::SetGlobalShaderConstants_ADDRESS);
            f(self as *mut Self as _, ctx)
        }
    }
    pub const SetGlobalShaderProgramCameraConstants_ADDRESS: usize = 0x140186370;
    /// Refreshes the per-view rows of [`m_VPGlobalConstData`](crate::graphics_engine::render_engine::RenderEngine::m_VPGlobalConstData)
    /// from a [`RenderContext`](crate::graphics_engine::graphics_engine::RenderContext): the full view-projection (rows 0--3), the camera world position
    /// and forward axis (rows 4 and 5; row 9 is not among them), the offset view-projection (rows 29--32), the previous
    /// view-projection (rows 33--36), the frustum planes (rows 38--43), the previous offset
    /// view-projection (rows 44--47), and the previous camera position (row 48), then falls
    /// through to `SetFog`. Called by [`RenderPass::Draw`](crate::graphics_engine::render_pass::RenderPass::Draw)
    /// after `SetRenderContextCamera`, so every pass re-derives the global rows from its own
    /// context before drawing.
    pub unsafe fn SetGlobalShaderProgramCameraConstants(
        &mut self,
        ctx: *const crate::graphics_engine::graphics_engine::RenderContext,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *mut Self,
                ctx: *const crate::graphics_engine::graphics_engine::RenderContext,
            ) = ::std::mem::transmute(
                Self::SetGlobalShaderProgramCameraConstants_ADDRESS,
            );
            f(self as *mut Self as _, ctx)
        }
    }
    pub const SetAllGlobalShaderProgramConstants_ADDRESS: usize = 0x140173850;
    /// Uploads both global constant-buffer staging blocks
    /// ([`m_VPGlobalConstData`](crate::graphics_engine::render_engine::RenderEngine::m_VPGlobalConstData) and
    /// [`m_FPGlobalConstData`](crate::graphics_engine::render_engine::RenderEngine::m_FPGlobalConstData)) into the context's global
    /// constant buffers via lock/memcpy/unlock. Called per pass by
    /// [`RenderPass::Draw`](crate::graphics_engine::render_pass::RenderPass::Draw) and once per dispatch
    /// from `HandleDrawThreadTask`.
    pub unsafe fn SetAllGlobalShaderProgramConstants(
        &mut self,
        ctx: *const crate::graphics_engine::graphics_engine::RenderContext,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *mut Self,
                ctx: *const crate::graphics_engine::graphics_engine::RenderContext,
            ) = ::std::mem::transmute(Self::SetAllGlobalShaderProgramConstants_ADDRESS);
            f(self as *mut Self as _, ctx)
        }
    }
    pub const CalculateConstantBufferIndices_ADDRESS: usize = 0x1401866D0;
    /// Records, for every entry of every pass's
    /// [`m_CurrentDrawList`](crate::graphics_engine::render_pass::RenderPass::m_CurrentDrawList), the constant
    /// buffer its draws read
    /// ([`RBIInfo::m_ConstantBufferDrawIndex`](crate::graphics_engine::render_block::RBIInfo::m_ConstantBufferDrawIndex)):
    /// the last one written. Called from the [`GraphicsEngine::Draw`](crate::graphics_engine::graphics_engine::GraphicsEngine::Draw)
    /// prologue, after the list rotation and just before the draw task is dispatched, so the buffers
    /// written for the next frame meanwhile are not the ones being drawn from.
    pub unsafe fn CalculateConstantBufferIndices(
        &mut self,
        context: *mut crate::graphics_engine::graphics_engine::HContext_t,
        device: *mut crate::graphics_engine::graphics_engine::HDevice_t,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *mut Self,
                context: *mut crate::graphics_engine::graphics_engine::HContext_t,
                device: *mut crate::graphics_engine::graphics_engine::HDevice_t,
            ) = ::std::mem::transmute(Self::CalculateConstantBufferIndices_ADDRESS);
            f(self as *mut Self as _, context, device)
        }
    }
    pub const SetGlobalVertexProgramConstants_ADDRESS: usize = 0x1401738F0;
    /// Writes `count` float4 rows into [`m_VPGlobalConstData`](crate::graphics_engine::render_engine::RenderEngine::m_VPGlobalConstData)
    /// starting at row `index` (bounds-asserted against the array's length). The staging copy
    /// only; the GPU upload happens in
    /// [`SetAllGlobalShaderProgramConstants`](crate::graphics_engine::render_engine::RenderEngine::SetAllGlobalShaderProgramConstants).
    pub unsafe fn SetGlobalVertexProgramConstants(
        &mut self,
        index: u32,
        data: *const f32,
        count: u32,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *mut Self,
                index: u32,
                data: *const f32,
                count: u32,
            ) = ::std::mem::transmute(Self::SetGlobalVertexProgramConstants_ADDRESS);
            f(self as *mut Self as _, index, data, count)
        }
    }
    pub const ApplyJitterTransform_ADDRESS: usize = 0x140173AA0;
    /// The per-frame TAA jitter: forwards to [`PostEffectsManager::ApplySubsampleJitter`](crate::graphics_engine::post_effects::PostEffectsManager::ApplySubsampleJitter), which
    /// post-multiplies a sub-pixel clip-space translation onto `proj` only at the T2X resolve mode.
    pub unsafe fn ApplyJitterTransform(
        &mut self,
        proj: *mut crate::types::math::Matrix4,
        width: i32,
        height: i32,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *mut Self,
                proj: *mut crate::types::math::Matrix4,
                width: i32,
                height: i32,
            ) = ::std::mem::transmute(Self::ApplyJitterTransform_ADDRESS);
            f(self as *mut Self as _, proj, width, height)
        }
    }
    pub const EraseAllDeletedRenderBlocks_ADDRESS: usize = 0x1401A4ED0;
    /// Drains a separate deferred deletion list of render blocks, under its own critical section. Does
    /// not touch the per-pass draw lists.
    pub unsafe fn EraseAllDeletedRenderBlocks(&mut self) {
        unsafe {
            let f: unsafe extern "system" fn(this: *mut Self) = ::std::mem::transmute(
                Self::EraseAllDeletedRenderBlocks_ADDRESS,
            );
            f(self as *mut Self as _)
        }
    }
    pub const SortRenderPasses_ADDRESS: usize = 0x1401ABC40;
    /// The render-thread sort task's body: walks every registered pass across all pass
    /// categories, builds a sort context from the pass's sort camera (its external camera if set,
    /// else the render camera), and calls
    /// [`SortList`](crate::graphics_engine::render_pass::RenderPass::SortList) on each. Because
    /// `SortList` latches per rotation, passes drawn before the task reaches them are sorted
    /// lazily by `DoDraw` instead and skipped here.
    pub unsafe fn SortRenderPasses(&mut self) {
        unsafe {
            let f: unsafe extern "system" fn(this: *mut Self) = ::std::mem::transmute(
                Self::SortRenderPasses_ADDRESS,
            );
            f(self as *mut Self as _)
        }
    }
}
impl std::convert::AsRef<RenderEngine> for RenderEngine {
    fn as_ref(&self) -> &RenderEngine {
        self
    }
}
impl std::convert::AsMut<RenderEngine> for RenderEngine {
    fn as_mut(&mut self) -> &mut RenderEngine {
        self
    }
}
#[repr(i32)]
#[derive(PartialEq, Eq, PartialOrd, Ord, Debug, Copy, Clone)]
/// The flat, contiguous render-pass id enum. Every pass / first / last index in the render engine is
/// one of these. The render engine draws by pass-index range: the GBuffer from `RP_Z_OCCLUDERS` to
/// `RP_LAST_GBUFFER`, the scene from `RP_REFLECTIVE_WATER_PLANES` to `RP_LAST_MAIN`, and the
/// post-effects at `RP_POSTEFFECTS`. Named [`RenderPassId`](crate::graphics_engine::render_engine::RenderPassId) to avoid clashing with the [`RenderPass`](crate::graphics_engine::render_pass::RenderPass)
/// type.
///
/// Verified against the pass-name switch ([`GetRenderPassName`](crate::graphics_engine::render_engine::GetRenderPassName)).
/// [`RenderPassId::RP_PARTICLE_RIBBON`](crate::graphics_engine::render_engine::RenderPassId::RP_PARTICLE_RIBBON) is the one id the name switch does not name — it returns
/// `"NONE"` for it — but the pass itself is live: the effect system creates it and the ribbon
/// instantiator enqueues onto it, so the id is not a hole.
pub enum RenderPassId {
    RP_NONE = 0isize as _,
    RP_TERRAINPATCH_CLEAR = 1isize as _,
    RP_TERRAINPATCH_HISTOGRAM = 2isize as _,
    RP_TERRAINPATCH_TRIANGLES = 3isize as _,
    RP_TERRAINPATCH_SETUPDETAIL = 4isize as _,
    RP_TERRAINPATCH_SETUP = 5isize as _,
    RP_TERRAINPATCH_MORPH_TARGET = 6isize as _,
    RP_TERRAINPATCH_ENUMERATION = 7isize as _,
    PRE_RP_SKY_LIGHTING = 8isize as _,
    PRE_RP_REFLECTION_PRE = 9isize as _,
    PRE_RP_REFLECTION_DISTANT_BACKDROP = 10isize as _,
    PRE_RP_REFLECTION_ATMOSPHERE = 11isize as _,
    PRE_RP_REFLECTION_CLOUDS = 12isize as _,
    PRE_RP_REFLECTION_DETAIL_BACKDROP = 13isize as _,
    PRE_RP_REFLECTION_MESH = 14isize as _,
    PRE_RP_REFLECTION_DISTANT_LIGHTS = 15isize as _,
    PRE_RP_REFLECTION_POST = 16isize as _,
    PRE_RP_ENVREFLECTION = 17isize as _,
    PRE_RP_CLOUDSHADOWS = 18isize as _,
    PRE_RP_VEGETATION_UPDATE = 19isize as _,
    PRE_RP_VEG_INT_RECENTER = 20isize as _,
    PRE_RP_VEGETATION_INTERACTION = 21isize as _,
    PRE_RP_STATIC_SHADOW_0 = 22isize as _,
    PRE_RP_STATIC_SHADOW_1 = 23isize as _,
    PRE_RP_STATIC_SHADOW_2 = 24isize as _,
    PRE_RP_STATIC_SHADOW_3 = 25isize as _,
    PRE_RP_STATIC_SHADOW_4 = 26isize as _,
    PRE_RP_STATIC_SHADOW_5 = 27isize as _,
    PRE_RP_STATIC_SHADOW_6 = 28isize as _,
    PRE_RP_STATIC_SHADOW_7 = 29isize as _,
    PRE_RP_SHADOW_0 = 30isize as _,
    PRE_RP_SHADOW_1 = 31isize as _,
    PRE_RP_SHADOW_2 = 32isize as _,
    PRE_RP_SHADOW_3 = 33isize as _,
    PRE_RP_SHADOW_4 = 34isize as _,
    PRE_RP_SHADOW_5 = 35isize as _,
    PRE_RP_SHADOW_6 = 36isize as _,
    PRE_RP_SHADOW_7 = 37isize as _,
    PRE_RP_SHADOW_REFLECTIVE_SUN_NEAR = 38isize as _,
    PRE_RP_SHADOW_REFLECTIVE_SUN_FAR = 39isize as _,
    PRE_RP_SHADOW_REFLECTIVE_CAMERA = 40isize as _,
    PRE_RP_WATER_CS_PRE = 41isize as _,
    PRE_RP_WATER_WAKES_PRE = 42isize as _,
    PRE_RP_WATER_FOAM_PRE = 43isize as _,
    PRE_RP_WATER_DISPLACEMENT_PRE = 44isize as _,
    RP_RAIN_OCCLUDER = 45isize as _,
    PRE_RP_LAST_PREPASS = 46isize as _,
    RP_Z_OCCLUDERS = 47isize as _,
    RP_Z_COARSE_PASS = 48isize as _,
    RP_Z_PASS = 49isize as _,
    RP_Z_AND_VELOCITY_PASS = 50isize as _,
    RP_Z_DEBUG_VISUALIZATION = 51isize as _,
    RP_CLEAR = 52isize as _,
    RP_ROAD_STENCIL = 53isize as _,
    RP_TERRAINPATCH_DETAIL_MID = 54isize as _,
    RP_TERRAINPATCH_DETAIL_LOW = 55isize as _,
    RP_TERRAINPATCH_BASEMESH_TESSELLATE_NEAR = 56isize as _,
    RP_TERRAINPATCH_BASEMESH_NEAR = 57isize as _,
    RP_TERRAINPATCH_BASEMESH_TESSELLATE_FAR = 58isize as _,
    RP_TERRAINPATCH_BASEMESH_FAR = 59isize as _,
    RP_TERRAINPATCH_BASEMESH_TESSELLATE_COLOR = 60isize as _,
    RP_TERRAINPATCH_BASEMESH_COLOR = 61isize as _,
    RP_TERRAIN_APPLY_NEAR_DETAILED = 62isize as _,
    RP_TERRAIN_APPLY_NEAR = 63isize as _,
    RP_TERRAIN_APPLY_FAR = 64isize as _,
    RP_MODELS_DYNAMIC = 65isize as _,
    RP_MODELS_DYNAMIC_MASK_DAMAGE_POST_EFFECT = 66isize as _,
    RP_MODELS_STATIC = 67isize as _,
    RP_MODELS_REFLECTION = 68isize as _,
    RP_UNDERWATER_VEGETATION = 69isize as _,
    RP_VEGETATION_OPAQUE = 70isize as _,
    RP_VEGETATIONFINS = 71isize as _,
    RP_VEGETATIONGROUP = 72isize as _,
    RP_VEGETATIONGROUP2 = 73isize as _,
    RP_TERRAIN_FOREST = 74isize as _,
    RP_CREATURES = 75isize as _,
    RP_UNDERWATER_FOG_GRADIENT = 76isize as _,
    RP_Z_LOCK = 77isize as _,
    RP_ROAD_JUNCTION = 78isize as _,
    RP_ROAD_LAYERS = 79isize as _,
    RP_ROAD_JUNCTION_OPAQUE = 80isize as _,
    RP_DOWNSAMPLE_DEPTH = 81isize as _,
    RP_DECALS = 82isize as _,
    RP_SCREEN_SPACE_DECALS = 83isize as _,
    RP_SCREEN_SPACE_ROAD_DECALS = 84isize as _,
    RP_LAST_GBUFFER = 85isize as _,
    RP_REFLECTIVE_WATER_PLANES = 86isize as _,
    RP_AO_VOLUMES = 87isize as _,
    RP_SSAO = 88isize as _,
    RP_SCREEN_SPACE_REFLECTIONS = 89isize as _,
    RP_GLOBAL_ILLUMINATION = 90isize as _,
    RP_SCREEN_SPACE_SUBSURFACE_SKIN = 91isize as _,
    RP_DEFERRED_LIGHTS = 92isize as _,
    RP_DEBUG_GI = 93isize as _,
    RP_LINES = 94isize as _,
    RP_OCCLUDERS_DEBUG = 95isize as _,
    RP_BILLBOARD = 96isize as _,
    RP_OCCLUSION_QUERY = 97isize as _,
    RP_LAST_OPAQUE = 98isize as _,
    RP_STARS = 99isize as _,
    RP_SUN = 100isize as _,
    RP_MOON = 101isize as _,
    RP_SKYBOX = 102isize as _,
    RP_SKY_GRADIENT = 103isize as _,
    RP_FOG_GRADIENT = 104isize as _,
    RP_DEBUG_TRANSPARENCY = 105isize as _,
    RP_UNDERWATER_CLOUDS = 106isize as _,
    RP_UNDERWATER_VEGETATION_TRANSPARENT = 107isize as _,
    RP_COPY_FRAMEBUFFER = 108isize as _,
    RP_WATER = 109isize as _,
    RP_POST_WATER = 110isize as _,
    RP_SKIDMARKS = 111isize as _,
    RP_PRE_CLOUDS = 112isize as _,
    RP_LENSFLARE = 113isize as _,
    RP_POST_CLOUDS = 114isize as _,
    RP_APPLY_CLOUDS = 115isize as _,
    RP_VEGETATION_TRANSPARENT_AOIT = 116isize as _,
    RP_FOG_VOLUME_GENERATE = 117isize as _,
    RP_FOG_VOLUME_UPSAMPLE = 118isize as _,
    RP_FOG_VOLUME_APPLY = 119isize as _,
    RP_MASK_WATER = 120isize as _,
    RP_MODELS_TRANSPARENT = 121isize as _,
    RP_VEGETATION_TRANSPARENT = 122isize as _,
    RP_VEGETATION_POST_DRAW = 123isize as _,
    RP_BB_RAIN = 124isize as _,
    RP_MODELS_GLINT = 125isize as _,
    RP_WATER_GODRAYS = 126isize as _,
    RP_BULLETS = 127isize as _,
    RP_CONTRAILS = 128isize as _,
    RP_GROUNDHAZE = 129isize as _,
    RP_PARTICLE_RIBBON = 130isize as _,
    RP_MODEL_HALO_POST = 131isize as _,
    RP_PARTICLE_LOWRES = 132isize as _,
    RP_SPOTLIGHT_VOLUMETRICS = 133isize as _,
    RP_WINDOW_DECALS = 134isize as _,
    RP_MODELS_REFRACT = 135isize as _,
    RP_PARTICLE_GENERAL = 136isize as _,
    RP_PARTICLE_DISTORT = 137isize as _,
    RP_PARTICLE_LOWRES_OVERLAY = 138isize as _,
    RP_SCENE_CAPTURE = 139isize as _,
    RP_Z_FINAL_TRANSPARENT = 140isize as _,
    RP_CLEAR_SCREEN_SPACE_SUBSURFACE_SKIN = 141isize as _,
    RP_CLEAR_STENCIL = 142isize as _,
    RP_GHOST_EFFECT = 143isize as _,
    RP_OUTLINE_MASK = 144isize as _,
    RP_OUTLINE_EFFECT = 145isize as _,
    RP_OUTLINE_EFFECT_NO_DEPTH = 146isize as _,
    RP_OUTLINE_EFFECT_BLUR = 147isize as _,
    RP_FINAL_TRANSPARENT = 148isize as _,
    RP_PARTICLE_ONSCREEN = 149isize as _,
    RP_POSTEFFECTS = 150isize as _,
    RP_LAST_MAIN = 151isize as _,
    POST_RP_FULLSCREEN_VIDEO = 152isize as _,
    RP_VEGETATION_SAMPLING = 153isize as _,
    POST_RP_POSTEFFECTS_GLOBAL = 154isize as _,
    POST_RP_UI = 155isize as _,
    POST_RP_DEBUG_GFX = 156isize as _,
    RP_RENDERPASS_COUNT = 157isize as _,
}
fn _RenderPassId_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0x4], RenderPassId>([0u8; 0x4]);
    }
    unreachable!()
}
#[repr(C, align(8))]
/// The resource-creation context (`NGraphicsEngine::SResourceContext`) handed to render-block
/// types' `Create`/`Destroy`/`Recreate`: the graphics device plus the texture and shader caches.
/// The render engine embeds one ([`RenderEngine::m_ResourceContext`](crate::graphics_engine::render_engine::RenderEngine::m_ResourceContext)) that every type registration
/// and recreation path uses.
pub struct ResourceContext {
    pub m_GraphicsDevice: *mut crate::graphics_engine::graphics_engine::HDevice_t,
    pub m_TextureCache: *mut crate::graphics_engine::render_engine::TextureCache,
    pub m_ShaderCache: *mut crate::graphics_engine::render_engine::ShaderCache,
    /// The `Graphics::EMaxAniso` anisotropic-filtering level.
    pub m_MaxAniso: i32,
    _field_1c: [u8; 4],
}
fn _ResourceContext_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0x20], ResourceContext>([0u8; 0x20]);
    }
    unreachable!()
}
impl ResourceContext {}
impl std::convert::AsRef<ResourceContext> for ResourceContext {
    fn as_ref(&self) -> &ResourceContext {
        self
    }
}
impl std::convert::AsMut<ResourceContext> for ResourceContext {
    fn as_mut(&mut self) -> &mut ResourceContext {
        self
    }
}
#[repr(C, align(8))]
/// The terrain patch render system's per-frame state (partial: only the fields walked to
/// `m_TerrainCamera` are mapped). Owned by `CLandscapeManager`; updated by
/// [`TerrainPatchSystemUpdate`](crate::graphics_engine::render_engine::TerrainPatchSystemUpdate).
pub struct STerrainPatchSystem {
    _field_0: [u8; 80],
    /// Whether [`TerrainPatchSystemUpdate`](crate::graphics_engine::render_engine::TerrainPatchSystemUpdate) refreshes
    /// [`m_TerrainCamera`](crate::graphics_engine::render_engine::STerrainPatchSystem::m_TerrainCamera) from the LOD camera this frame; when
    /// clear, the previous frame's copy is kept.
    pub m_UpdateCamera: bool,
    _field_51: [u8; 3],
    /// The camera-space distance at which terrain patches subdivide (tessellation LOD).
    pub m_TessellationDistance: f32,
    /// A copy of the LOD camera ([`m_ActiveCamera`](crate::camera::camera_manager::CameraManager::m_ActiveCamera)) taken when
    /// [`m_UpdateCamera`](crate::graphics_engine::render_engine::STerrainPatchSystem::m_UpdateCamera) is set. The terrain render passes point
    /// their frustum camera at this and cull patches against its
    /// [`m_FrustumPlane`](crate::camera::camera::Camera::m_FrustumPlane).
    pub m_TerrainCamera: crate::camera::camera::Camera,
}
fn _STerrainPatchSystem_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0x608], STerrainPatchSystem>([0u8; 0x608]);
    }
    unreachable!()
}
impl STerrainPatchSystem {}
impl std::convert::AsRef<STerrainPatchSystem> for STerrainPatchSystem {
    fn as_ref(&self) -> &STerrainPatchSystem {
        self
    }
}
impl std::convert::AsMut<STerrainPatchSystem> for STerrainPatchSystem {
    fn as_mut(&mut self) -> &mut STerrainPatchSystem {
        self
    }
}
#[repr(C, align(8))]
/// The opaque shader cache (`SShaderCache`), the name-hash-keyed store the `ShaderCacheGet*Program`
/// family resolves shader holders from.
pub struct ShaderCache {}
impl ShaderCache {}
impl std::convert::AsRef<ShaderCache> for ShaderCache {
    fn as_ref(&self) -> &ShaderCache {
        self
    }
}
impl std::convert::AsMut<ShaderCache> for ShaderCache {
    fn as_mut(&mut self) -> &mut ShaderCache {
        self
    }
}
#[repr(C, align(8))]
/// The immediate operands inside the terrain setup types' `Create` functions that size the GPU
/// detail-tessellation budget buffers (see `CRenderBlockTerrainDetailSetup::Create` and
/// `CRenderBlockTerrainSetup::Create`). The detail-quad
/// pipeline allocates from these buffers with unbounded GPU cursors, so their sizes are the hard
/// budget of the detail tessellation skin; each constant is the address of a 32-bit element-count
/// immediate, paired with the shipped value in [`TerrainDetailBudgetValues`](crate::graphics_engine::render_engine::TerrainDetailBudgetValues).
pub struct TerrainDetailBudgetPatchSites {}
impl TerrainDetailBudgetPatchSites {}
impl TerrainDetailBudgetPatchSites {
    /// "Detail debug tessellation vertex buffer": the address of its element-count immediate
    /// (shipped value in [`TerrainDetailBudgetValues::DEBUG_VERTEX_COUNT`](crate::graphics_engine::render_engine::TerrainDetailBudgetValues::DEBUG_VERTEX_COUNT)).
    pub const DEBUG_VERTEX_COUNT_ADDRESS: u64 = 5372035357;
    /// "Detail tessellation index texture buffer" (the raw index buffer): the address of its
    /// size immediate (shipped value in [`TerrainDetailBudgetValues::INDEX_BYTES`](crate::graphics_engine::render_engine::TerrainDetailBudgetValues::INDEX_BYTES)).
    pub const INDEX_BYTES_ADDRESS: u64 = 5372035429;
    /// "Detail tessellation index texture buffer" (the 4-byte-typed view on the setup type):
    /// the address of its element-count immediate
    /// (shipped value in [`TerrainDetailBudgetValues::INDEX_VIEW_COUNT`](crate::graphics_engine::render_engine::TerrainDetailBudgetValues::INDEX_VIEW_COUNT)).
    pub const INDEX_VIEW_COUNT_ADDRESS: u64 = 5372046286;
    /// "Detail tessellation texel buffer": the address of its element-count immediate
    /// (shipped value in [`TerrainDetailBudgetValues::TEXEL_COUNT`](crate::graphics_engine::render_engine::TerrainDetailBudgetValues::TEXEL_COUNT)).
    pub const TEXEL_COUNT_ADDRESS: u64 = 5372035501;
    /// "Detail tessellation vertex buffer": the address of its element-count immediate
    /// (shipped value in [`TerrainDetailBudgetValues::VERTEX_COUNT`](crate::graphics_engine::render_engine::TerrainDetailBudgetValues::VERTEX_COUNT)).
    pub const VERTEX_COUNT_ADDRESS: u64 = 5372035278;
}
impl std::convert::AsRef<TerrainDetailBudgetPatchSites>
for TerrainDetailBudgetPatchSites {
    fn as_ref(&self) -> &TerrainDetailBudgetPatchSites {
        self
    }
}
impl std::convert::AsMut<TerrainDetailBudgetPatchSites>
for TerrainDetailBudgetPatchSites {
    fn as_mut(&mut self) -> &mut TerrainDetailBudgetPatchSites {
        self
    }
}
#[repr(C, align(8))]
/// The shipped sizes of the terrain detail-tessellation budget buffers, as the immediate operands
/// at the [`TerrainDetailBudgetPatchSites`](crate::graphics_engine::render_engine::TerrainDetailBudgetPatchSites) addresses encode them.
pub struct TerrainDetailBudgetValues {}
impl TerrainDetailBudgetValues {}
impl TerrainDetailBudgetValues {
    /// The detail debug tessellation vertex buffer: this many elements of 80 bytes.
    pub const DEBUG_VERTEX_COUNT: u32 = 65536;
    /// The detail tessellation index texture buffer (the raw index buffer): this many bytes.
    pub const INDEX_BYTES: u32 = 262144;
    /// The detail tessellation index texture buffer (the 4-byte-typed view on the setup type):
    /// this many elements.
    pub const INDEX_VIEW_COUNT: u32 = 32768;
    /// The detail tessellation texel buffer: this many elements of 16 bytes.
    pub const TEXEL_COUNT: u32 = 32768;
    /// The detail tessellation vertex buffer: this many elements of 16 bytes.
    pub const VERTEX_COUNT: u32 = 65536;
}
impl std::convert::AsRef<TerrainDetailBudgetValues> for TerrainDetailBudgetValues {
    fn as_ref(&self) -> &TerrainDetailBudgetValues {
        self
    }
}
impl std::convert::AsMut<TerrainDetailBudgetValues> for TerrainDetailBudgetValues {
    fn as_mut(&mut self) -> &mut TerrainDetailBudgetValues {
        self
    }
}
#[repr(C, align(8))]
/// The opaque texture cache (`STextureCache`).
pub struct TextureCache {}
impl TextureCache {}
impl std::convert::AsRef<TextureCache> for TextureCache {
    fn as_ref(&self) -> &TextureCache {
        self
    }
}
impl std::convert::AsMut<TextureCache> for TextureCache {
    fn as_mut(&mut self) -> &mut TextureCache {
        self
    }
}
pub const GetRenderPassName_ADDRESS: usize = 0x140175080;
/// The debug name for a render-pass id, from the engine's pass-name switch (the ground truth the
/// [`RenderPassId`](crate::graphics_engine::render_engine::RenderPassId) values are verified against). Returns `"NONE"` for unnamed indices.
pub unsafe fn GetRenderPassName(
    pass: crate::graphics_engine::render_engine::RenderPassId,
) -> *const u8 {
    unsafe {
        let f: unsafe extern "system" fn(
            pass: crate::graphics_engine::render_engine::RenderPassId,
        ) -> *const u8 = ::std::mem::transmute(GetRenderPassName_ADDRESS);
        f(pass)
    }
}
pub const GetRenderPassCategory_ADDRESS: usize = 0x1401750B0;
/// Maps a render-pass id to its coarse category (`ERenderPassCategory`, 30 values: terrain,
/// shadows, GBuffer, lighting, water, particles, post effects, UI, ...). The crash-telemetry
/// metrics aggregate per-pass GPU times by this grouping.
pub unsafe fn GetRenderPassCategory(
    pass: crate::graphics_engine::render_engine::RenderPassId,
) -> i32 {
    unsafe {
        let f: unsafe extern "system" fn(
            pass: crate::graphics_engine::render_engine::RenderPassId,
        ) -> i32 = ::std::mem::transmute(GetRenderPassCategory_ADDRESS);
        f(pass)
    }
}
pub const GetRenderPassCategoryName_ADDRESS: usize = 0x1401750E0;
/// The display name for a render-pass category, or null for out-of-range values.
pub unsafe fn GetRenderPassCategoryName(category: i32) -> *const u8 {
    unsafe {
        let f: unsafe extern "system" fn(category: i32) -> *const u8 = ::std::mem::transmute(
            GetRenderPassCategoryName_ADDRESS,
        );
        f(category)
    }
}
pub const TerrainPatchSystemUpdate_ADDRESS: usize = 0x14032F780;
/// The once-per-frame terrain patch system update (called from `CLandscapeManager::UpdateRender` in the
/// sim phase). When [`STerrainPatchSystem::m_UpdateCamera`](crate::graphics_engine::render_engine::STerrainPatchSystem::m_UpdateCamera) is set it copies the LOD camera
/// ([`m_ActiveCamera`](crate::camera::camera_manager::CameraManager::m_ActiveCamera)) into [`STerrainPatchSystem::m_TerrainCamera`](crate::graphics_engine::render_engine::STerrainPatchSystem::m_TerrainCamera) and points every
/// terrain render pass's frustum camera at it. `ctx` carries the source camera.
pub unsafe fn TerrainPatchSystemUpdate(
    handle: *mut crate::graphics_engine::render_engine::STerrainPatchSystem,
    ctx: *mut ::std::ffi::c_void,
) {
    unsafe {
        let f: unsafe extern "system" fn(
            handle: *mut crate::graphics_engine::render_engine::STerrainPatchSystem,
            ctx: *mut ::std::ffi::c_void,
        ) = ::std::mem::transmute(TerrainPatchSystemUpdate_ADDRESS);
        f(handle, ctx)
    }
}
pub const TextureCacheGetTexture_ADDRESS: usize = 0x1419694F0;
/// Looks a texture up in `cache` by its path's name hash and binds it to `holder` (a
/// `CTextureHolder`), creating the resource from the archive when it is not cached yet and falling
/// back to the cache's fail texture when it cannot be loaded. Returns the `ETextureCacheResult`.
pub unsafe fn TextureCacheGetTexture(
    cache: *mut crate::graphics_engine::render_engine::TextureCache,
    holder: *mut ::std::ffi::c_void,
    path: *const u8,
    texture_type: i32,
) -> i32 {
    unsafe {
        let f: unsafe extern "system" fn(
            cache: *mut crate::graphics_engine::render_engine::TextureCache,
            holder: *mut ::std::ffi::c_void,
            path: *const u8,
            texture_type: i32,
        ) -> i32 = ::std::mem::transmute(TextureCacheGetTexture_ADDRESS);
        f(cache, holder, path, texture_type)
    }
}
pub const ShaderCacheGetVertexProgram_ADDRESS: usize = 0x14196B6F0;
/// Looks a vertex program up in `cache` by its name's hash and binds it to `holder` (a
/// `CVertexProgramHolder`), releasing whatever the holder held before. Returns the
/// `EShaderCacheResult`.
pub unsafe fn ShaderCacheGetVertexProgram(
    cache: *mut crate::graphics_engine::render_engine::ShaderCache,
    holder: *mut ::std::ffi::c_void,
    name: *const u8,
) -> i32 {
    unsafe {
        let f: unsafe extern "system" fn(
            cache: *mut crate::graphics_engine::render_engine::ShaderCache,
            holder: *mut ::std::ffi::c_void,
            name: *const u8,
        ) -> i32 = ::std::mem::transmute(ShaderCacheGetVertexProgram_ADDRESS);
        f(cache, holder, name)
    }
}
pub const ShaderCacheGetFragmentProgram_ADDRESS: usize = 0x14196B780;
/// The fragment-program counterpart of [`ShaderCacheGetVertexProgram`](crate::graphics_engine::render_engine::ShaderCacheGetVertexProgram), binding a
/// `CFragmentProgramHolder`.
pub unsafe fn ShaderCacheGetFragmentProgram(
    cache: *mut crate::graphics_engine::render_engine::ShaderCache,
    holder: *mut ::std::ffi::c_void,
    name: *const u8,
) -> i32 {
    unsafe {
        let f: unsafe extern "system" fn(
            cache: *mut crate::graphics_engine::render_engine::ShaderCache,
            holder: *mut ::std::ffi::c_void,
            name: *const u8,
        ) -> i32 = ::std::mem::transmute(ShaderCacheGetFragmentProgram_ADDRESS);
        f(cache, holder, name)
    }
}
pub const ShaderCacheGetGeometryProgram_ADDRESS: usize = 0x14196B8A0;
/// The geometry-program counterpart of [`ShaderCacheGetVertexProgram`](crate::graphics_engine::render_engine::ShaderCacheGetVertexProgram), binding a
/// `CGeometryProgramHolder`.
pub unsafe fn ShaderCacheGetGeometryProgram(
    cache: *mut crate::graphics_engine::render_engine::ShaderCache,
    holder: *mut ::std::ffi::c_void,
    name: *const u8,
) -> i32 {
    unsafe {
        let f: unsafe extern "system" fn(
            cache: *mut crate::graphics_engine::render_engine::ShaderCache,
            holder: *mut ::std::ffi::c_void,
            name: *const u8,
        ) -> i32 = ::std::mem::transmute(ShaderCacheGetGeometryProgram_ADDRESS);
        f(cache, holder, name)
    }
}
pub const GetRenderPassInfo_ADDRESS: usize = 0x1401743A0;
/// Returns the display name of render pass `pass` and writes its category (`ERenderPassCategory`) to
/// `out_category` and the name to `out_name`; unknown ids give `"NONE"` and category 0.
pub unsafe fn GetRenderPassInfo(
    pass: crate::graphics_engine::render_engine::RenderPassId,
    out_category: *mut i32,
    out_name: *mut *const u8,
) -> *const u8 {
    unsafe {
        let f: unsafe extern "system" fn(
            pass: crate::graphics_engine::render_engine::RenderPassId,
            out_category: *mut i32,
            out_name: *mut *const u8,
        ) -> *const u8 = ::std::mem::transmute(GetRenderPassInfo_ADDRESS);
        f(pass, out_category, out_name)
    }
}
impl RenderBlockTypeBase {
    /// The type's display name as a string, or `None` when the vtable returns null or a non-UTF-8
    /// name. The borrow is `'static`: the engine's type names are string literals in the module
    /// image.
    ///
    /// # Safety
    /// `self` must be a live type object with a valid vtable.
    pub unsafe fn get_type_name_str(&self) -> Option<&'static str> {
        unsafe {
            let ptr = self.GetTypeName();
            if ptr.is_null() {
                return None;
            }
            std::ffi::CStr::from_ptr(ptr.cast()).to_str().ok()
        }
    }
}
impl RenderBlockTypeRegistry {
    /// The live registry: the static slot holds a pointer to the factory object whose leading
    /// fields are the vector.
    pub unsafe fn get() -> Option<&'static mut RenderBlockTypeRegistry> {
        unsafe { (*(0x142ED0F60usize as *const *mut RenderBlockTypeRegistry)).as_mut() }
    }
    /// The registered types as a slice.
    ///
    /// # Safety
    /// The registry's element range must point to live entries for the borrow.
    pub unsafe fn as_slice(&self) -> &[RenderBlockTypeEntry] {
        unsafe { self.m_Types.as_slice() }
    }
}
impl RenderBlockTypeInstances {
    /// Every slot of the table, nulls included. The table is not compacted, so a null is a hole
    /// rather than the end of the occupied range and the caller has to skip it and keep going.
    ///
    /// # Safety
    /// The module image must be loaded, so that the table's static storage is mapped.
    pub unsafe fn as_slice() -> &'static [*mut RenderBlockTypeBase] {
        unsafe {
            std::slice::from_raw_parts(
                Self::ADDRESS as *const *mut RenderBlockTypeBase,
                Self::CAPACITY as usize,
            )
        }
    }
}
