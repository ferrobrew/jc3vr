#![cfg_attr(any(), rustfmt::skip)]
#[repr(C, align(8))]
/// The per-frame constant-buffer ring.
pub struct ConstantBufferPool {}
impl ConstantBufferPool {
    pub const HandBackBuffers_ADDRESS: usize = 0x1400E04F0;
    /// Recycles last frame's constant buffers from the in-use stack back to the free pool.
    pub unsafe fn HandBackBuffers(&mut self) {
        unsafe {
            let f: unsafe extern "system" fn(this: *mut Self) = ::std::mem::transmute(
                Self::HandBackBuffers_ADDRESS,
            );
            f(self as *mut Self as _)
        }
    }
}
impl std::convert::AsRef<ConstantBufferPool> for ConstantBufferPool {
    fn as_ref(&self) -> &ConstantBufferPool {
        self
    }
}
impl std::convert::AsMut<ConstantBufferPool> for ConstantBufferPool {
    fn as_mut(&mut self) -> &mut ConstantBufferPool {
        self
    }
}
#[repr(C, align(8))]
/// The low-resolution particle render pass: draws the particle render blocks routed to it (see
/// `m_LowResRendering` on the particle block type) into a reduced-resolution target that the low-res
/// upsampling pass later composites back up.
pub struct LRParticleRenderPass {}
impl LRParticleRenderPass {
    pub const Draw_ADDRESS: usize = 0x1400A4170;
    /// Binds the reduced-resolution render setup, runs the base [`RenderPass::DoDraw`](crate::graphics_engine::render_pass::RenderPass::DoDraw) over the routed
    /// particle blocks, and restores the previously bound render setup.
    pub unsafe fn Draw(&mut self) {
        unsafe {
            let f: unsafe extern "system" fn(this: *mut Self) = ::std::mem::transmute(
                Self::Draw_ADDRESS,
            );
            f(self as *mut Self as _)
        }
    }
}
impl std::convert::AsRef<LRParticleRenderPass> for LRParticleRenderPass {
    fn as_ref(&self) -> &LRParticleRenderPass {
        self
    }
}
impl std::convert::AsMut<LRParticleRenderPass> for LRParticleRenderPass {
    fn as_mut(&mut self) -> &mut LRParticleRenderPass {
        self
    }
}
#[repr(C, align(8))]
/// One of a render pass's double-buffered render-block-item lists.
///
/// [`Add`](crate::graphics_engine::render_pass::RBILists::Add) appends entries; on overflow (`m_NumElements >= m_ListSize`) it spills into
/// the global overflow list. [`DoDraw`](crate::graphics_engine::render_pass::RenderPass::DoDraw) reads `min(m_ListSize, m_NumElements)`
/// entries and never writes `m_NumElements`, so a populated list can be redrawn any number of times.
pub struct RBILists {
    /// The array of entries.
    pub m_List: *mut crate::graphics_engine::render_pass::RenderInstance,
    /// The capacity.
    pub m_ListSize: u16,
    _field_a: [u8; 2],
    /// The live element count (volatile).
    pub m_NumElements: u32,
}
fn _RBILists_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0x10], RBILists>([0u8; 0x10]);
    }
    unreachable!()
}
impl RBILists {
    pub const Add_ADDRESS: usize = 0x14011C070;
    /// Appends one render-block-item, spilling to the global overflow list on capacity overflow.
    pub unsafe fn Add(
        &mut self,
        a2: i32,
        block: *mut crate::graphics_engine::render_pass::RenderBlock,
        info: *mut crate::graphics_engine::render_block::RBIInfo,
    ) -> u64 {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *mut Self,
                a2: i32,
                block: *mut crate::graphics_engine::render_pass::RenderBlock,
                info: *mut crate::graphics_engine::render_block::RBIInfo,
            ) -> u64 = ::std::mem::transmute(Self::Add_ADDRESS);
            f(self as *mut Self as _, a2, block, info)
        }
    }
}
impl std::convert::AsRef<RBILists> for RBILists {
    fn as_ref(&self) -> &RBILists {
        self
    }
}
impl std::convert::AsMut<RBILists> for RBILists {
    fn as_mut(&mut self) -> &mut RBILists {
        self
    }
}
#[repr(C, align(8))]
/// One render block enqueued onto a draw list (`NGraphicsEngine::IRenderBlock`). Mapped by vtable
/// only; instances are handled behind pointers.
pub struct RenderBlock {
    vftable: *const crate::graphics_engine::render_pass::RenderBlockVftable,
}
fn _RenderBlock_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0x8], RenderBlock>([0u8; 0x8]);
    }
    unreachable!()
}
impl RenderBlock {
    pub fn vftable(
        &self,
    ) -> *const crate::graphics_engine::render_pass::RenderBlockVftable {
        self.vftable as *const crate::graphics_engine::render_pass::RenderBlockVftable
    }
    /// Returns the block's [`RenderBlockTypeBase`](crate::graphics_engine::render_engine::RenderBlockTypeBase). [`RenderPass::DoDraw`](crate::graphics_engine::render_pass::RenderPass::DoDraw) calls this per
    /// entry to detect type runs and drive the type-level setup/restore.
    pub unsafe fn GetType(
        &mut self,
    ) -> *mut crate::graphics_engine::render_engine::RenderBlockTypeBase {
        unsafe {
            let f = (&raw const (*self.vftable()).GetType).read();
            f(self as *mut Self as _)
        }
    }
    /// The number of the block's vertices.
    pub unsafe fn GetVertexCount(
        &self,
        ctx: *mut crate::graphics_engine::graphics_engine::HContext_t,
    ) -> u32 {
        unsafe {
            let f = (&raw const (*self.vftable()).GetVertexCount).read();
            f(self as *const Self as _, ctx)
        }
    }
    /// The number of the block's indices, three for each triangle.
    pub unsafe fn GetIndexCount(
        &self,
        ctx: *mut crate::graphics_engine::graphics_engine::HContext_t,
    ) -> u32 {
        unsafe {
            let f = (&raw const (*self.vftable()).GetIndexCount).read();
            f(self as *const Self as _, ctx)
        }
    }
    /// Returns the block's 64-bit sort identifier (typically derived from its shaders and
    /// material so equal-state blocks batch together). The sort-ID computation passes store
    /// the result in [`RenderInstance::m_SortID`](crate::graphics_engine::render_pass::RenderInstance::m_SortID).
    pub unsafe fn GetSortID(
        &mut self,
        sc: *const crate::graphics_engine::render_pass::SortContext,
        info: *const crate::graphics_engine::render_block::RBIInfo,
    ) -> u64 {
        unsafe {
            let f = (&raw const (*self.vftable()).GetSortID).read();
            f(self as *mut Self as _, sc, info)
        }
    }
    /// Returns the squared distance from the instance's world translation
    /// (`info.m_Transform[sc.m_RenderFrameIndex]`) to [`SortContext::m_CameraPosition`](crate::graphics_engine::render_pass::SortContext::m_CameraPosition). The
    /// depth-aware sort-ID computations store the result (or its depth-bucket index) in
    /// [`RenderInstance::m_Depth`](crate::graphics_engine::render_pass::RenderInstance::m_Depth).
    pub unsafe fn GetSqDistanceToCamera(
        &mut self,
        sc: *const crate::graphics_engine::render_pass::SortContext,
        info: *const crate::graphics_engine::render_block::RBIInfo,
    ) -> f32 {
        unsafe {
            let f = (&raw const (*self.vftable()).GetSqDistanceToCamera).read();
            f(self as *mut Self as _, sc, info)
        }
    }
    /// Per-block state setup for the colour path, called by [`RenderPass::DoDraw`](crate::graphics_engine::render_pass::RenderPass::DoDraw) when the
    /// block pointer changes within a type run.
    pub unsafe fn Setup(
        &mut self,
        ctx: *mut crate::graphics_engine::graphics_engine::RenderContext,
        sort_id: u64,
        a4: u64,
    ) {
        unsafe {
            let f = (&raw const (*self.vftable()).Setup).read();
            f(self as *mut Self as _, ctx, sort_id, a4)
        }
    }
    /// Per-block state setup for the depth-only path (the Z passes).
    pub unsafe fn SetupZ(
        &mut self,
        ctx: *mut crate::graphics_engine::graphics_engine::RenderContext,
        sort_id: u64,
        a4: u64,
    ) {
        unsafe {
            let f = (&raw const (*self.vftable()).SetupZ).read();
            f(self as *mut Self as _, ctx, sort_id, a4)
        }
    }
    /// Issues the block's draw calls for the colour path.
    pub unsafe fn Draw(
        &mut self,
        ctx: *mut crate::graphics_engine::graphics_engine::RenderContext,
        info: *const crate::graphics_engine::render_block::RBIInfo,
    ) {
        unsafe {
            let f = (&raw const (*self.vftable()).Draw).read();
            f(self as *mut Self as _, ctx, info)
        }
    }
    /// Issues the block's draw calls for the depth-only path (the Z passes).
    pub unsafe fn DrawZ(
        &mut self,
        ctx: *mut crate::graphics_engine::graphics_engine::RenderContext,
        info: *const crate::graphics_engine::render_block::RBIInfo,
    ) {
        unsafe {
            let f = (&raw const (*self.vftable()).DrawZ).read();
            f(self as *mut Self as _, ctx, info)
        }
    }
    /// Writes the block's local-space bounding box; returns whether one is available.
    pub unsafe fn GetBoundingBox(
        &mut self,
        min: *mut crate::types::math::Vector3,
        max: *mut crate::types::math::Vector3,
    ) -> bool {
        unsafe {
            let f = (&raw const (*self.vftable()).GetBoundingBox).read();
            f(self as *mut Self as _, min, max)
        }
    }
}
impl std::convert::AsRef<RenderBlock> for RenderBlock {
    fn as_ref(&self) -> &RenderBlock {
        self
    }
}
impl std::convert::AsMut<RenderBlock> for RenderBlock {
    fn as_mut(&mut self) -> &mut RenderBlock {
        self
    }
}
#[repr(C, align(8))]
pub struct RenderBlockVftable {
    _vfunc_0: unsafe extern "system" fn(
        this: *mut crate::graphics_engine::render_pass::RenderBlock,
    ),
    _vfunc_1: unsafe extern "system" fn(
        this: *mut crate::graphics_engine::render_pass::RenderBlock,
    ),
    _vfunc_2: unsafe extern "system" fn(
        this: *mut crate::graphics_engine::render_pass::RenderBlock,
    ),
    _vfunc_3: unsafe extern "system" fn(
        this: *mut crate::graphics_engine::render_pass::RenderBlock,
    ),
    _vfunc_4: unsafe extern "system" fn(
        this: *mut crate::graphics_engine::render_pass::RenderBlock,
    ),
    _vfunc_5: unsafe extern "system" fn(
        this: *mut crate::graphics_engine::render_pass::RenderBlock,
    ),
    _vfunc_6: unsafe extern "system" fn(
        this: *mut crate::graphics_engine::render_pass::RenderBlock,
    ),
    _vfunc_7: unsafe extern "system" fn(
        this: *mut crate::graphics_engine::render_pass::RenderBlock,
    ),
    _vfunc_8: unsafe extern "system" fn(
        this: *mut crate::graphics_engine::render_pass::RenderBlock,
    ),
    _vfunc_9: unsafe extern "system" fn(
        this: *mut crate::graphics_engine::render_pass::RenderBlock,
    ),
    _vfunc_10: unsafe extern "system" fn(
        this: *mut crate::graphics_engine::render_pass::RenderBlock,
    ),
    _vfunc_11: unsafe extern "system" fn(
        this: *mut crate::graphics_engine::render_pass::RenderBlock,
    ),
    /// Returns the block's [`RenderBlockTypeBase`](crate::graphics_engine::render_engine::RenderBlockTypeBase). [`RenderPass::DoDraw`](crate::graphics_engine::render_pass::RenderPass::DoDraw) calls this per
    /// entry to detect type runs and drive the type-level setup/restore.
    pub GetType: unsafe extern "system" fn(
        this: *mut crate::graphics_engine::render_pass::RenderBlock,
    ) -> *mut crate::graphics_engine::render_engine::RenderBlockTypeBase,
    _vfunc_13: unsafe extern "system" fn(
        this: *mut crate::graphics_engine::render_pass::RenderBlock,
    ),
    _vfunc_14: unsafe extern "system" fn(
        this: *mut crate::graphics_engine::render_pass::RenderBlock,
    ),
    _vfunc_15: unsafe extern "system" fn(
        this: *mut crate::graphics_engine::render_pass::RenderBlock,
    ),
    _vfunc_16: unsafe extern "system" fn(
        this: *mut crate::graphics_engine::render_pass::RenderBlock,
    ),
    _vfunc_17: unsafe extern "system" fn(
        this: *mut crate::graphics_engine::render_pass::RenderBlock,
    ),
    _vfunc_18: unsafe extern "system" fn(
        this: *mut crate::graphics_engine::render_pass::RenderBlock,
    ),
    /// The number of the block's vertices.
    pub GetVertexCount: unsafe extern "system" fn(
        this: *const crate::graphics_engine::render_pass::RenderBlock,
        ctx: *mut crate::graphics_engine::graphics_engine::HContext_t,
    ) -> u32,
    /// The number of the block's indices, three for each triangle.
    pub GetIndexCount: unsafe extern "system" fn(
        this: *const crate::graphics_engine::render_pass::RenderBlock,
        ctx: *mut crate::graphics_engine::graphics_engine::HContext_t,
    ) -> u32,
    _vfunc_21: unsafe extern "system" fn(
        this: *mut crate::graphics_engine::render_pass::RenderBlock,
    ),
    _vfunc_22: unsafe extern "system" fn(
        this: *mut crate::graphics_engine::render_pass::RenderBlock,
    ),
    _vfunc_23: unsafe extern "system" fn(
        this: *mut crate::graphics_engine::render_pass::RenderBlock,
    ),
    _vfunc_24: unsafe extern "system" fn(
        this: *mut crate::graphics_engine::render_pass::RenderBlock,
    ),
    _vfunc_25: unsafe extern "system" fn(
        this: *mut crate::graphics_engine::render_pass::RenderBlock,
    ),
    /// Returns the block's 64-bit sort identifier (typically derived from its shaders and
    /// material so equal-state blocks batch together). The sort-ID computation passes store
    /// the result in [`RenderInstance::m_SortID`](crate::graphics_engine::render_pass::RenderInstance::m_SortID).
    pub GetSortID: unsafe extern "system" fn(
        this: *mut crate::graphics_engine::render_pass::RenderBlock,
        sc: *const crate::graphics_engine::render_pass::SortContext,
        info: *const crate::graphics_engine::render_block::RBIInfo,
    ) -> u64,
    /// Returns the squared distance from the instance's world translation
    /// (`info.m_Transform[sc.m_RenderFrameIndex]`) to [`SortContext::m_CameraPosition`](crate::graphics_engine::render_pass::SortContext::m_CameraPosition). The
    /// depth-aware sort-ID computations store the result (or its depth-bucket index) in
    /// [`RenderInstance::m_Depth`](crate::graphics_engine::render_pass::RenderInstance::m_Depth).
    pub GetSqDistanceToCamera: unsafe extern "system" fn(
        this: *mut crate::graphics_engine::render_pass::RenderBlock,
        sc: *const crate::graphics_engine::render_pass::SortContext,
        info: *const crate::graphics_engine::render_block::RBIInfo,
    ) -> f32,
    /// Per-block state setup for the colour path, called by [`RenderPass::DoDraw`](crate::graphics_engine::render_pass::RenderPass::DoDraw) when the
    /// block pointer changes within a type run.
    pub Setup: unsafe extern "system" fn(
        this: *mut crate::graphics_engine::render_pass::RenderBlock,
        ctx: *mut crate::graphics_engine::graphics_engine::RenderContext,
        sort_id: u64,
        a4: u64,
    ),
    /// Per-block state setup for the depth-only path (the Z passes).
    pub SetupZ: unsafe extern "system" fn(
        this: *mut crate::graphics_engine::render_pass::RenderBlock,
        ctx: *mut crate::graphics_engine::graphics_engine::RenderContext,
        sort_id: u64,
        a4: u64,
    ),
    /// Issues the block's draw calls for the colour path.
    pub Draw: unsafe extern "system" fn(
        this: *mut crate::graphics_engine::render_pass::RenderBlock,
        ctx: *mut crate::graphics_engine::graphics_engine::RenderContext,
        info: *const crate::graphics_engine::render_block::RBIInfo,
    ),
    /// Issues the block's draw calls for the depth-only path (the Z passes).
    pub DrawZ: unsafe extern "system" fn(
        this: *mut crate::graphics_engine::render_pass::RenderBlock,
        ctx: *mut crate::graphics_engine::graphics_engine::RenderContext,
        info: *const crate::graphics_engine::render_block::RBIInfo,
    ),
    _vfunc_32: unsafe extern "system" fn(
        this: *mut crate::graphics_engine::render_pass::RenderBlock,
    ),
    /// Writes the block's local-space bounding box; returns whether one is available.
    pub GetBoundingBox: unsafe extern "system" fn(
        this: *mut crate::graphics_engine::render_pass::RenderBlock,
        min: *mut crate::types::math::Vector3,
        max: *mut crate::types::math::Vector3,
    ) -> bool,
}
fn _RenderBlockVftable_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0x110], RenderBlockVftable>([0u8; 0x110]);
    }
    unreachable!()
}
impl RenderBlockVftable {}
impl std::convert::AsRef<RenderBlockVftable> for RenderBlockVftable {
    fn as_ref(&self) -> &RenderBlockVftable {
        self
    }
}
impl std::convert::AsMut<RenderBlockVftable> for RenderBlockVftable {
    fn as_mut(&mut self) -> &mut RenderBlockVftable {
        self
    }
}
#[derive(Copy, Clone)]
#[repr(C, align(8))]
/// One draw-list entry (`NGraphicsEngine::SRenderInstance`): a render block plus its per-instance
/// info and the sort keys the per-frame sort orders it by.
pub struct RenderInstance {
    /// The block's sort identifier, written per frame by the sort-ID computation in
    /// [`RenderPass::SortList`](crate::graphics_engine::render_pass::RenderPass::SortList) from [`GetSortID`](crate::graphics_engine::render_pass::RenderBlock::GetSortID). The final ordering key
    /// after depth and type.
    pub m_SortID: u64,
    /// The render block.
    pub m_RenderBlock: *mut crate::graphics_engine::render_pass::RenderBlock,
    /// The per-instance info handed to the block's draw call.
    pub m_Info: *mut crate::graphics_engine::render_block::RBIInfo,
    /// The block's type index, the second ordering key. Written by [`RBILists::Add`](crate::graphics_engine::render_pass::RBILists::Add).
    pub m_RenderBlockType: i32,
    /// The primary ordering key, written per frame by the sort-ID computation in
    /// [`RenderPass::SortList`](crate::graphics_engine::render_pass::RenderPass::SortList): zero for non-depth sorts, the raw squared camera distance for
    /// `FrontToBack`/`BackToFront`, or the depth-bucket index (see
    /// [`RenderPass::m_DepthSqTable`](crate::graphics_engine::render_pass::RenderPass::m_DepthSqTable)) for `FrontToBackBucketed`.
    pub m_Depth: f32,
}
fn _RenderInstance_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0x20], RenderInstance>([0u8; 0x20]);
    }
    unreachable!()
}
impl RenderInstance {}
impl std::convert::AsRef<RenderInstance> for RenderInstance {
    fn as_ref(&self) -> &RenderInstance {
        self
    }
}
impl std::convert::AsMut<RenderInstance> for RenderInstance {
    fn as_mut(&mut self) -> &mut RenderInstance {
        self
    }
}
#[repr(C, align(8))]
/// The base render pass (`NGraphicsEngine::CRenderPass`). Specialized passes derive from it and
/// extend past the base extent.
pub struct RenderPass {
    _field_0: [u8; 40],
    /// The list that new render-block-items append to this frame. Each rotation,
    /// [`SaveRenderFrameData`](crate::graphics_engine::render_pass::RenderPass::SaveRenderFrameData) re-points it at the new parity's list
    /// and zeroes its count; zeroing that count is how a pass's draw-time additions are reset.
    pub m_CurrentAddList: *mut crate::graphics_engine::render_pass::RBILists,
    /// The list [`DoDraw`](crate::graphics_engine::render_pass::RenderPass::DoDraw) draws this frame: the other parity's list, populated
    /// by last rotation's adds. Re-pointed alongside
    /// [`m_CurrentAddList`](crate::graphics_engine::render_pass::RenderPass::m_CurrentAddList) by
    /// [`SaveRenderFrameData`](crate::graphics_engine::render_pass::RenderPass::SaveRenderFrameData).
    pub m_CurrentDrawList: *mut crate::graphics_engine::render_pass::RBILists,
    _field_38: [u8; 16],
    /// Whether the pass renders back-to-front (the alpha-blend render setting). The `Auto` sort
    /// method resolves to `BackToFront` when set, `FrontToBackBucketed` otherwise.
    pub m_RenderBackToFront: i32,
    _field_4c: [u8; 12],
    /// The pass's stencil depth-fail operation (an entry of the pass's shipped `RenderSettings`, a
    /// `Graphics::EStencilOp`). [`PreDraw`](crate::graphics_engine::render_pass::RenderPass::PreDraw) applies the pass's stencil state
    /// ([`SetStencilOp`](crate::graphics_engine::draw::SetStencilOp) and siblings) when
    /// [`m_StencilTestEnable`](crate::graphics_engine::render_pass::RenderPass::m_StencilTestEnable) is enabled, and copies these settings into
    /// the render context's stencil settings either way.
    pub m_StencilOpZFail: u32,
    /// The stencil depth-pass operation (a `RenderSettings` entry).
    pub m_StencilOpZPass: u32,
    /// The stencil fail operation (a `RenderSettings` entry).
    pub m_StencilOpSFail: u32,
    /// The stencil comparison function (a `RenderSettings` entry, a `Graphics::EStencilFunc`).
    pub m_StencilFunc: u32,
    /// The stencil read mask (a `RenderSettings` entry).
    pub m_StencilMask: u32,
    /// The stencil write mask (a `RenderSettings` entry).
    pub m_StencilWriteMask: u32,
    /// The stencil reference value (a `RenderSettings` entry).
    pub m_StencilRef: u32,
    /// Whether the pass stencil-tests (a `RenderSettings` entry). The per-pass settings
    /// are shipped data; the engine also clears it in code for a few passes (the depth downsample
    /// and the outline blur).
    pub m_StencilTestEnable: u32,
    _field_78: [u8; 22],
    /// Pass state flags. [`m_Enabled`](crate::graphics_engine::render_pass::RenderPassState::m_Enabled) gates whether the pass draws;
    /// [`ShadowManager::CommitRenderPassSettings`](crate::graphics_engine::shadow_manager::ShadowManager::CommitRenderPassSettings)
    /// drives it per dispatch for the shadow passes.
    pub m_StateFlags: crate::graphics_engine::render_pass::RenderPassState,
    _field_90: [u8; 12],
    /// List/sort state flags; carries the [`m_Sorted`](crate::graphics_engine::render_pass::RenderPassSortState::m_Sorted) latch.
    pub m_SortStateFlags: crate::graphics_engine::render_pass::RenderPassSortState,
    /// The pass's [`RenderPassId`](crate::graphics_engine::render_engine::RenderPassId), stored narrow.
    pub m_Index: i16,
    /// The render setup [`PreDraw`](crate::graphics_engine::render_pass::RenderPass::PreDraw) binds for the pass, or null for the caller's.
    pub m_RenderSetup: *mut crate::graphics_engine::graphics_engine::HRenderSetup_t,
    _field_a8: [u8; 1944],
    /// The camera supplied to the pass. [`SaveRenderFrameData`](crate::graphics_engine::render_pass::RenderPass::SaveRenderFrameData) copies
    /// it into [`ExternalRenderCamera`](crate::graphics_engine::render_pass::RenderPass::ExternalRenderCamera) before drawing.
    pub ExternalCamera: *mut crate::camera::camera::Camera,
    /// The camera whose frustum planes the pass puts in its context's global constants when it has no
    /// [`ExternalCamera`](crate::graphics_engine::render_pass::RenderPass::ExternalCamera), or null for the render camera's. It draws with the render
    /// camera all the same. The terrain passes have the terrain system's
    /// ([`STerrainPatchSystem::m_TerrainCamera`](crate::graphics_engine::render_engine::STerrainPatchSystem::m_TerrainCamera)).
    pub m_FrustumCamera: *const crate::camera::camera::Camera,
    _field_850: [u8; 8],
    /// The spinlock serializing [`SortList`](crate::graphics_engine::render_pass::RenderPass::SortList) against concurrent callers
    /// (the render-engine sort task and the lazy sort in [`DoDraw`](crate::graphics_engine::render_pass::RenderPass::DoDraw)).
    pub m_SortLock: *mut ::std::ffi::c_void,
    _field_860: [u8; 16],
    /// The pass-owned snapshot that [`Draw`](crate::graphics_engine::render_pass::RenderPass::Draw) converts to a render camera and uses to
    /// populate the render context.
    pub ExternalRenderCamera: *mut crate::camera::camera::Camera,
    /// How [`SortList`](crate::graphics_engine::render_pass::RenderPass::SortList) orders the draw list. Most passes leave the
    /// constructor default (`Auto`); passes that opt out set `None`.
    pub m_SortMethod: crate::graphics_engine::render_pass::RenderPassSortMethod,
    /// The number of live entries in [`m_DepthSqTable`](crate::graphics_engine::render_pass::RenderPass::m_DepthSqTable). The
    /// constructor initializes a single zero bucket; with one bucket the bucketed sort computes no
    /// depth keys.
    pub m_NumDepthBuckets: u16,
    _field_87e: [u8; 2],
    /// The depth-bucket boundary table for `FrontToBackBucketed` sorting: ascending *squared*
    /// minimum distances, one per bucket. An instance's bucket is the first entry its
    /// squared camera distance is below. Boundaries are registered at pass creation by squaring
    /// the boundary distance, appending it, and re-sorting the live prefix (the engine's
    /// `AddDepthBucket`, inlined into `CRenderEngine::InitializeSystem`); the
    /// only stock user is the Z-and-velocity pass, with boundaries
    /// [`Z_AND_VELOCITY_DEPTH_SQ_NEAR`](crate::graphics_engine::render_pass::RenderPass::Z_AND_VELOCITY_DEPTH_SQ_NEAR) and
    /// [`Z_AND_VELOCITY_DEPTH_SQ_FAR`](crate::graphics_engine::render_pass::RenderPass::Z_AND_VELOCITY_DEPTH_SQ_FAR).
    pub m_DepthSqTable: [f32; 16],
}
fn _RenderPass_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0x8C0], RenderPass>([0u8; 0x8C0]);
    }
    unreachable!()
}
impl RenderPass {
    pub const SetupRenderFrameData_ADDRESS: usize = 0x14048C4E0;
    /// Appends `count` render-block-items (`items`) to the active draw / add lists (`a3` holds the
    /// lists). Static. Called per batch, including from CPU fragment worker threads, not once per
    /// frame.
    pub unsafe fn SetupRenderFrameData(
        a1: *mut ::std::ffi::c_void,
        count: i32,
        a3: *mut ::std::ffi::c_void,
        items: *mut ::std::ffi::c_void,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                a1: *mut ::std::ffi::c_void,
                count: i32,
                a3: *mut ::std::ffi::c_void,
                items: *mut ::std::ffi::c_void,
            ) = ::std::mem::transmute(Self::SetupRenderFrameData_ADDRESS);
            f(a1, count, a3, items)
        }
    }
    pub const SetupRenderContext_ADDRESS: usize = 0x140174060;
    /// Stamps the per-pass render-context state (`CRenderPass::SetupRenderContext`, static): the
    /// [`RenderStatus`](crate::graphics_engine::render_pass::RenderStatus) shadow and reflection bits from the render engine's `m_IsRendering*` flags, the
    /// render camera's world position
    /// ([`m_RenderCameraPosition`](crate::graphics_engine::graphics_engine::RenderContext::m_RenderCameraPosition)),
    /// the frame counter and its ring slots
    /// ([`m_RenderFrameNo`](crate::graphics_engine::graphics_engine::RenderContext::m_RenderFrameNo),
    /// [`m_RenderFrameIndex`](crate::graphics_engine::graphics_engine::RenderContext::m_RenderFrameIndex),
    /// [`m_PreviousRenderFrameIndex`](crate::graphics_engine::graphics_engine::RenderContext::m_PreviousRenderFrameIndex)),
    /// the active light counts, global light and sun vectors, the display size, the time of day and
    /// its light modulator, the underwater flag, the weather scalars, and the active pass id
    /// (`pass` may be null, giving `RP_NONE`). It finishes with
    /// `CRenderEngine::UpdateRenderContextGlobals`, which copies the global constant buffers,
    /// scene copies, reflection textures, and the light manager's per-frame resources.
    pub unsafe fn SetupRenderContext(
        ctx: *mut crate::graphics_engine::graphics_engine::RenderContext,
        pass: *mut crate::graphics_engine::render_pass::RenderPass,
        context: *mut crate::graphics_engine::graphics_engine::HContext_t,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                ctx: *mut crate::graphics_engine::graphics_engine::RenderContext,
                pass: *mut crate::graphics_engine::render_pass::RenderPass,
                context: *mut crate::graphics_engine::graphics_engine::HContext_t,
            ) = ::std::mem::transmute(Self::SetupRenderContext_ADDRESS);
            f(ctx, pass, context)
        }
    }
    pub const SetRenderContextCamera_ADDRESS: usize = 0x140187430;
    /// Fills the per-view render context from `camera` (the render camera, or a shadow or reflective
    /// light camera selected by the pass flags): the view, projection, and translation-free offset
    /// view-projection via [`CalculateOffsetViewProjectionMatrix`](crate::graphics_engine::render_pass::CalculateOffsetViewProjectionMatrix), the separate camera world
    /// position, and the parity-buffered shadow matrices. Static.
    pub unsafe fn SetRenderContextCamera(
        ctx: *mut crate::graphics_engine::graphics_engine::RenderContext,
        camera: *const crate::camera::camera::Camera,
    ) -> u64 {
        unsafe {
            let f: unsafe extern "system" fn(
                ctx: *mut crate::graphics_engine::graphics_engine::RenderContext,
                camera: *const crate::camera::camera::Camera,
            ) -> u64 = ::std::mem::transmute(Self::SetRenderContextCamera_ADDRESS);
            f(ctx, camera)
        }
    }
    pub const SetRenderContextFrustum_ADDRESS: usize = 0x140173BC0;
    /// Replaces the frustum planes in the render context
    /// ([`RenderContext::m_FrustumPlanes`](crate::graphics_engine::graphics_engine::RenderContext::m_FrustumPlanes)) with
    /// those of `camera`. [`Draw`](crate::graphics_engine::render_pass::RenderPass::Draw) calls it after [`SetRenderContextCamera`](crate::graphics_engine::render_pass::RenderPass::SetRenderContextCamera)
    /// with [`m_FrustumCamera`](crate::graphics_engine::render_pass::RenderPass::m_FrustumCamera), or the render camera for a pass without one. Static.
    pub unsafe fn SetRenderContextFrustum(
        ctx: *mut crate::graphics_engine::graphics_engine::RenderContext,
        camera: *const crate::camera::camera::Camera,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                ctx: *mut crate::graphics_engine::graphics_engine::RenderContext,
                camera: *const crate::camera::camera::Camera,
            ) = ::std::mem::transmute(Self::SetRenderContextFrustum_ADDRESS);
            f(ctx, camera)
        }
    }
    pub const SaveRenderFrameData_ADDRESS: usize = 0x140194480;
    /// The per-pass half of the list rotation, driven by the per-frame `CKeep1000Frames` call in the
    /// `CGraphicsEngine::Draw` prologue: points `m_CurrentAddList` at the new parity's list, the draw
    /// list at the other, and zeroes the new add-list's element count. Also snapshots the pass camera.
    /// It is an entry of the pass vtable.
    pub unsafe fn SaveRenderFrameData(&mut self, parity: u32) {
        unsafe {
            let f: unsafe extern "system" fn(this: *mut Self, parity: u32) = ::std::mem::transmute(
                Self::SaveRenderFrameData_ADDRESS,
            );
            f(self as *mut Self as _, parity)
        }
    }
    pub const Draw_ADDRESS: usize = 0x140194540;
    /// The virtual per-pass draw entry (the first entry of the pass vtable): when the pass has work, it runs
    /// `SetupRenderContext`, selects the pass camera (the pass's external camera if set, else the
    /// render camera) into the context via
    /// [`SetRenderContextCamera`](crate::graphics_engine::render_pass::RenderPass::SetRenderContextCamera), refreshes and uploads the
    /// global constant buffers
    /// ([`SetGlobalShaderProgramCameraConstants`](crate::graphics_engine::render_engine::RenderEngine::SetGlobalShaderProgramCameraConstants)
    /// then
    /// [`SetAllGlobalShaderProgramConstants`](crate::graphics_engine::render_engine::RenderEngine::SetAllGlobalShaderProgramConstants),
    /// under the `"SetGlobals"` marker), binds the pass's render setup and the global textures,
    /// and vtable-dispatches the pass body ([`PreDraw`](crate::graphics_engine::render_pass::RenderPass::PreDraw) and
    /// [`DoDraw`](crate::graphics_engine::render_pass::RenderPass::DoDraw)).
    pub unsafe fn Draw(&mut self) {
        unsafe {
            let f: unsafe extern "system" fn(this: *mut Self) = ::std::mem::transmute(
                Self::Draw_ADDRESS,
            );
            f(self as *mut Self as _)
        }
    }
    pub const GetSortCamera_ADDRESS: usize = 0x140174360;
    /// The camera the pass's draw list is sorted against: the pass's external camera, set up with
    /// [`Camera::SetupRenderCamera`](crate::camera::camera::Camera::SetupRenderCamera) without the TAA
    /// jitter, or the camera manager's render camera when the pass has none.
    pub unsafe fn GetSortCamera(&self) -> *const crate::camera::camera::Camera {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *const Self,
            ) -> *const crate::camera::camera::Camera = ::std::mem::transmute(
                Self::GetSortCamera_ADDRESS,
            );
            f(self as *const Self as _)
        }
    }
    pub const PreDraw_ADDRESS: usize = 0x140186DB0;
    /// The per-pass pre-draw (a pass vtable entry): resolves the back buffer and depth buffer when the pass
    /// asks for them, binds the pass's render setup, applies its stencil state (see
    /// [`m_StencilTestEnable`](crate::graphics_engine::render_pass::RenderPass::m_StencilTestEnable)) and depth bias, and issues the pass's
    /// colour, depth, and stencil clears ([`ClearFlags`](crate::graphics_engine::draw::ClearFlags)).
    pub unsafe fn PreDraw(
        &mut self,
        ctx: *mut crate::graphics_engine::graphics_engine::RenderContext,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *mut Self,
                ctx: *mut crate::graphics_engine::graphics_engine::RenderContext,
            ) = ::std::mem::transmute(Self::PreDraw_ADDRESS);
            f(self as *mut Self as _, ctx)
        }
    }
    pub const DoDraw_ADDRESS: usize = 0x1401AC7A0;
    /// Draws the current draw list, walking `min(m_ListSize, m_NumElements)` blocks and
    /// vtable-dispatching each. Non-destructive -- never writes `m_NumElements`. Calls
    /// [`SortList`](crate::graphics_engine::render_pass::RenderPass::SortList) lazily before drawing. Consecutive blocks of one type
    /// form a type run: [`ChangeRenderBlockType`](crate::graphics_engine::render_pass::RenderPass::ChangeRenderBlockType) switches
    /// between runs, and the tail closes the final run (its type-level restore and its scope
    /// marker). It follows `Draw` and `PreDraw` in the pass vtable.
    pub unsafe fn DoDraw(
        &mut self,
        ctx: *mut crate::graphics_engine::graphics_engine::RenderContext,
        color_mask: u32,
    ) -> bool {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *mut Self,
                ctx: *mut crate::graphics_engine::graphics_engine::RenderContext,
                color_mask: u32,
            ) -> bool = ::std::mem::transmute(Self::DoDraw_ADDRESS);
            f(self as *mut Self as _, ctx, color_mask)
        }
    }
    pub const ChangeRenderBlockType_ADDRESS: usize = 0x140187310;
    /// Switches the active render-block type between type runs in [`DoDraw`](crate::graphics_engine::render_pass::RenderPass::DoDraw):
    /// restores `prev` (dispatching the Z, colour, or glint restore variant selected by the pass
    /// id) and closes its scope marker (`Graphics::EndScopeMarker`), then re-applies the
    /// pass render states, sets up `next`, and opens a scope marker (`Graphics::BeginScopeMarker`)
    /// named by its
    /// [`GetTypeName`](crate::graphics_engine::render_engine::RenderBlockTypeBase::GetTypeName). Either
    /// pointer may be null at a run boundary. `inout_count` is the pass's running drawn-block
    /// counter, zeroed on a type switch.
    pub unsafe fn ChangeRenderBlockType(
        &mut self,
        ctx: *mut crate::graphics_engine::graphics_engine::RenderContext,
        prev: *mut crate::graphics_engine::render_engine::RenderBlockTypeBase,
        next: *mut crate::graphics_engine::render_engine::RenderBlockTypeBase,
        inout_count: *mut u32,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *mut Self,
                ctx: *mut crate::graphics_engine::graphics_engine::RenderContext,
                prev: *mut crate::graphics_engine::render_engine::RenderBlockTypeBase,
                next: *mut crate::graphics_engine::render_engine::RenderBlockTypeBase,
                inout_count: *mut u32,
            ) = ::std::mem::transmute(Self::ChangeRenderBlockType_ADDRESS);
            f(self as *mut Self as _, ctx, prev, next, inout_count)
        }
    }
    pub const SortList_ADDRESS: usize = 0x1401A87C0;
    /// Sorts the current draw list by ([`m_Depth`](crate::graphics_engine::render_pass::RenderInstance::m_Depth),
    /// [`m_RenderBlockType`](crate::graphics_engine::render_pass::RenderInstance::m_RenderBlockType),
    /// [`m_SortID`](crate::graphics_engine::render_pass::RenderInstance::m_SortID)) according to
    /// [`m_SortMethod`](crate::graphics_engine::render_pass::RenderPass::m_SortMethod), first recomputing each entry's depth and
    /// sort-ID keys through the block vtable
    /// ([`GetSortID`](crate::graphics_engine::render_pass::RenderBlock::GetSortID) / [`GetSqDistanceToCamera`](crate::graphics_engine::render_pass::RenderBlock::GetSqDistanceToCamera)).
    /// Latches [`m_Sorted`](crate::graphics_engine::render_pass::RenderPassSortState::m_Sorted) under [`m_SortLock`](crate::graphics_engine::render_pass::RenderPass::m_SortLock),
    /// so the sort runs at most once per list rotation; both the render-engine sort task
    /// (`CRenderEngine::SortRenderPasses`) and the lazy call in [`DoDraw`](crate::graphics_engine::render_pass::RenderPass::DoDraw)
    /// funnel here.
    pub unsafe fn SortList(
        &mut self,
        sc: *const crate::graphics_engine::render_pass::SortContext,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *mut Self,
                sc: *const crate::graphics_engine::render_pass::SortContext,
            ) = ::std::mem::transmute(Self::SortList_ADDRESS);
            f(self as *mut Self as _, sc)
        }
    }
}
impl RenderPass {
    /// The second squared depth-bucket boundary (in square metres) registered on the Z-and-velocity
    /// pass.
    pub const Z_AND_VELOCITY_DEPTH_SQ_FAR: f32 = 14400.0;
    /// The first squared depth-bucket boundary (in square metres) `CRenderEngine::InitializeSystem`
    /// registers on the Z-and-velocity pass in [`m_DepthSqTable`](crate::graphics_engine::render_pass::RenderPass::m_DepthSqTable).
    pub const Z_AND_VELOCITY_DEPTH_SQ_NEAR: f32 = 1600.0;
}
impl std::convert::AsRef<RenderPass> for RenderPass {
    fn as_ref(&self) -> &RenderPass {
        self
    }
}
impl std::convert::AsMut<RenderPass> for RenderPass {
    fn as_mut(&mut self) -> &mut RenderPass {
        self
    }
}
#[repr(i32)]
#[derive(PartialEq, Eq, PartialOrd, Ord, Debug, Copy, Clone)]
/// How a render pass orders its draw list (`NGraphicsEngine::ERenderPassSortMethod`).
pub enum RenderPassSortMethod {
    RenderPassSortMethod_Auto = 0isize as _,
    RenderPassSortMethod_None = 1isize as _,
    RenderPassSortMethod_SortID = 2isize as _,
    RenderPassSortMethod_BackToFront = 3isize as _,
    RenderPassSortMethod_FrontToBack = 4isize as _,
    RenderPassSortMethod_FrontToBackBucketed = 5isize as _,
}
fn _RenderPassSortMethod_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0x4], RenderPassSortMethod>([0u8; 0x4]);
    }
    unreachable!()
}
crate::__bitflags! {
    #[doc =
    " Pass list/sort state flags. Only the sorted latch is identified; the remaining bits are"]
    #[doc = " unmapped."] pub struct RenderPassSortState : u16 { const m_Sorted =
    1024usize as _; }
}
fn _RenderPassSortState_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0x2], RenderPassSortState>([0u8; 0x2]);
    }
    unreachable!()
}
crate::__bitflags! {
    #[doc =
    " Render-pass state flags. Only the draw gate is identified; the remaining bits are unmapped."]
    pub struct RenderPassState : u16 { const m_Enabled = 8usize as _; }
}
fn _RenderPassState_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0x2], RenderPassState>([0u8; 0x2]);
    }
    unreachable!()
}
crate::__bitflags! {
    #[doc =
    " The render-status bits of [`RenderContext::m_RenderStatus`](crate::graphics_engine::graphics_engine::RenderContext::m_RenderStatus)"]
    #[doc =
    " (`RenderContext::ERenderStatus`), which tell render blocks what kind of pass is drawing so they"]
    #[doc =
    " can select depth, shadow, or reflection shader permutations. [`SetupRenderContext`](crate::graphics_engine::render_pass::RenderPass::SetupRenderContext) clears and sets"]
    #[doc =
    " [`RENDERSTATUS_STATIC_SHADOWMAP`](crate::graphics_engine::render_pass::RenderStatus::RENDERSTATUS_STATIC_SHADOWMAP),"]
    #[doc =
    " [`RENDERSTATUS_DYNAMIC_SHADOWMAP`](crate::graphics_engine::render_pass::RenderStatus::RENDERSTATUS_DYNAMIC_SHADOWMAP),"]
    #[doc =
    " [`RENDERSTATUS_REFLECTIONS`](crate::graphics_engine::render_pass::RenderStatus::RENDERSTATUS_REFLECTIONS), and"]
    #[doc =
    " [`RENDERSTATUS_RSM`](crate::graphics_engine::render_pass::RenderStatus::RENDERSTATUS_RSM) with the values given here, and also clears"]
    #[doc =
    " [`RENDERSTATUS_MIRROR`](crate::graphics_engine::render_pass::RenderStatus::RENDERSTATUS_MIRROR). The other values are unconfirmed."]
    pub struct RenderStatus : u32 { const RENDERSTATUS_DEFAULT = 1usize as _; const
    RENDERSTATUS_STATIC_SHADOWMAP = 2usize as _; const RENDERSTATUS_DYNAMIC_SHADOWMAP =
    4usize as _; const RENDERSTATUS_REFLECTIONS = 8usize as _; const RENDERSTATUS_TILING
    = 16usize as _; const RENDERSTATUS_MIRROR = 32usize as _; const RENDERSTATUS_RSM =
    64usize as _; const RENDERSTATUS_BILLBOARD_ARRAY = 128usize as _; const
    RENDERSTATUS_SHADOWMAP = 6usize as _; }
}
fn _RenderStatus_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0x4], RenderStatus>([0u8; 0x4]);
    }
    unreachable!()
}
#[repr(C, align(8))]
/// The render pass of the screen-space reflections (`CScreenSpaceReflectionPass`,
/// [`RP_SCREEN_SPACE_REFLECTIONS`](crate::graphics_engine::render_engine::RenderPassId::RP_SCREEN_SPACE_REFLECTIONS)).
///
/// Its draw first gathers the scene's depth, normals, and gloss at the pass's own size, with the planes laid
/// over water in place of what lies below them. Then it marches the ray each glossy pixel mirrors through
/// that depth, looks what it meets up in the last frame's scene, blurs the result as wide as the surface is
/// rough, and leaves the light and its weight in two targets, which the deferred lighting and the water
/// read at each pixel's place on the whole screen.
pub struct ScreenSpaceReflectionPass {
    _field_0: [u8; 2384],
    /// The weight of the reflection, from zero to one.
    pub m_ReflectionAlphaTexture: *mut crate::graphics_engine::texture::Texture,
    _field_958: [u8; 24],
    /// The reflected light, multiplied by its weight.
    pub m_ReflectionTexture: *mut crate::graphics_engine::texture::Texture,
    _field_978: [u8; 8],
    /// The setup the march draws with: the light and its weight for targets.
    pub m_ReflectionRenderSetup: *mut crate::graphics_engine::graphics_engine::HRenderSetup_t,
    _field_988: [u8; 32],
    /// The scene as the last frame lit it.
    pub m_PrevSceneBuffer: *mut crate::graphics_engine::texture::Texture,
    /// The half-resolution scene depth.
    pub m_DownsampledDepthBuffer: *mut crate::graphics_engine::texture::Texture,
    /// The scene's world space normals, packed into zero to one.
    pub m_NormalBuffer: *mut crate::graphics_engine::texture::Texture,
    /// The scene's surface properties, whose first channel is the gloss.
    pub m_GlossBuffer: *mut crate::graphics_engine::texture::Texture,
    _field_9c8: [u8; 8],
    /// The depth of the planes laid over water, zero where there are none.
    pub m_WaterPlaneReflectionProxyTexture: *mut crate::graphics_engine::texture::Texture,
    /// The gathered distance the march runs through, along the camera's axis, as a share of the far
    /// plane's, with the water planes in it. One where there is nothing.
    pub m_CompositeReflectionDepthBuffer: *mut crate::graphics_engine::texture::Texture,
    _field_9e0: [u8; 72],
    /// The step of the march, in pixels of the pass's size, for a surface at the camera.
    pub m_SSRayTracePixelSampleStride: f32,
    /// The most the start of a ray is moved along, in steps, by a pattern over the pixels.
    pub m_SSRayTraceJitterFactor: f32,
    /// How far a ray goes, metres. The reflection fades towards it.
    pub m_SSRayTraceMaxDistance: f32,
    /// How far behind a surface a ray still counts as having met it, metres.
    pub m_SSRayTraceDepthThickness: f32,
    /// The share of the steps after which the reflection fades.
    pub m_SSRayTraceMaxStepFadeoutStart: f32,
    pub m_SSRayTraceMaxDistanceFadeoutStart: f32,
    /// The distance of the surface at which the step has shrunk to its least, metres.
    pub m_SSRayTraceMinStrideZDistance: f32,
    /// The least step, as a share of
    /// [`m_SSRayTracePixelSampleStride`](crate::graphics_engine::render_pass::ScreenSpaceReflectionPass::m_SSRayTracePixelSampleStride).
    pub m_SSRayTraceMinStrideFactor: f32,
    /// The most steps a ray takes.
    pub m_SSRayTraceMaxSampleSteps: i32,
    _field_a4c: [u8; 8],
    /// The gloss every surface has at least for the blur.
    pub m_MakeItWet: f32,
    /// The strength of the reflections.
    pub m_LocalReflectionStrength: f32,
    /// Added to the cosine between the view ray and the mirrored ray. Below one minus this the
    /// reflection fades, so rays that lead back to the camera reflect nothing.
    pub m_TowardsCameraFadeBias: f32,
    /// The gloss below which a surface reflects nothing.
    pub m_MinGlossFadeInLevel: f32,
    _field_a64: [u8; 4],
    /// The size of the pass's targets, and what the blur's dispatches and constants are derived from.
    pub m_WorkingWidth: i32,
    pub m_WorkingHeight: i32,
    /// Whether the targets exist.
    pub m_Initialized: bool,
    /// Whether the reflections are drawn. Clear, the draw clears the targets instead.
    pub m_EnableReflection: bool,
    _field_a72: [u8; 2],
    /// Selects the blur path: the two dispatches when set, the two draws when clear.
    pub m_ComputeBlur: bool,
    /// Selects the march: by pixels of the screen when set, by even parts of the ray when clear.
    pub m_UseSSRayTraceReflections: bool,
    _field_a76: [u8; 2],
}
fn _ScreenSpaceReflectionPass_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0xA78], ScreenSpaceReflectionPass>([0u8; 0xA78]);
    }
    unreachable!()
}
impl ScreenSpaceReflectionPass {}
impl std::convert::AsRef<ScreenSpaceReflectionPass> for ScreenSpaceReflectionPass {
    fn as_ref(&self) -> &ScreenSpaceReflectionPass {
        self
    }
}
impl std::convert::AsMut<ScreenSpaceReflectionPass> for ScreenSpaceReflectionPass {
    fn as_mut(&mut self) -> &mut ScreenSpaceReflectionPass {
        self
    }
}
#[derive(Copy, Clone)]
#[repr(C, align(8))]
/// The camera context a render pass sorts against (`NGraphicsEngine::IRenderBlock::SSortContext`).
/// [`RenderPass::SortList`](crate::graphics_engine::render_pass::RenderPass::SortList) receives it from either of its two callers:
/// `CRenderEngine::SortRenderPasses` builds it from the pass's sort camera (its external camera if
/// set, else the render camera), and [`RenderPass::DoDraw`](crate::graphics_engine::render_pass::RenderPass::DoDraw)'s lazy call builds it from the render
/// context's camera fields.
pub struct SortContext {
    /// The [`RenderPassId`](crate::graphics_engine::render_engine::RenderPassId) of the pass being sorted.
    pub m_RenderPassIndex: i32,
    /// The `%3` render-frame ring index selecting which of the info's buffered world transforms
    /// the distance query reads.
    pub m_RenderFrameIndex: u32,
    /// The sort camera's world position.
    pub m_CameraPosition: crate::types::math::Vector3,
    /// The sort camera's near-plane distance.
    pub m_CameraNear: f32,
}
fn _SortContext_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0x18], SortContext>([0u8; 0x18]);
    }
    unreachable!()
}
impl SortContext {}
impl std::convert::AsRef<SortContext> for SortContext {
    fn as_ref(&self) -> &SortContext {
        self
    }
}
impl std::convert::AsMut<SortContext> for SortContext {
    fn as_mut(&mut self) -> &mut SortContext {
        self
    }
}
#[repr(C, align(8))]
/// The render pass of the blended foliage (`CVegetationTransparentPass`,
/// [`RP_VEGETATION_TRANSPARENT_AOIT`](crate::graphics_engine::render_engine::RenderPassId::RP_VEGETATION_TRANSPARENT_AOIT)),
/// which blends its layers in any order (adaptive order-independent transparency).
///
/// Its draw sends the list's blocks to a depth and a colour volume of the display's size, two layers
/// deep, each fragment at its own pixel, and then blends the volumes over the scene with one draw that
/// reads them at the pixel and empties them again.
pub struct VegetationTransparentPass {
    _field_0: [u8; 2240],
    /// The depth and the coverage of the two layers.
    pub m_AOITDepthBuffer: *mut crate::graphics_engine::graphics_engine::HTexture_t,
    /// The colours of the two layers.
    pub m_AOITColorBuffer: *mut crate::graphics_engine::graphics_engine::HTexture_t,
    _field_8d0: [u8; 8],
    /// The setup the foliage is drawn with: no colour target, the scene's depth, and the volumes for
    /// writing.
    pub m_AOITRenderSetup: *mut crate::graphics_engine::graphics_engine::HRenderSetup_t,
    /// The setup the volumes are blended over the scene with.
    pub m_AOITResolveRenderSetup: *mut crate::graphics_engine::graphics_engine::HRenderSetup_t,
    _field_8e8: [u8; 48],
    /// Whether the volumes and the setups exist.
    pub m_Initialized: bool,
    _field_919: [u8; 7],
}
fn _VegetationTransparentPass_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0x920], VegetationTransparentPass>([0u8; 0x920]);
    }
    unreachable!()
}
impl VegetationTransparentPass {}
impl std::convert::AsRef<VegetationTransparentPass> for VegetationTransparentPass {
    fn as_ref(&self) -> &VegetationTransparentPass {
        self
    }
}
impl std::convert::AsMut<VegetationTransparentPass> for VegetationTransparentPass {
    fn as_mut(&mut self) -> &mut VegetationTransparentPass {
        self
    }
}
pub unsafe fn get_current_add_buffer() -> &'static mut u32 {
    unsafe { &mut *(0x142ED7680 as *mut u32) }
}
pub unsafe fn get_render_block_overflow_count() -> &'static mut u32 {
    unsafe { &mut *(0x142ED0FA0 as *mut u32) }
}
pub const CalculateOffsetViewProjectionMatrix_ADDRESS: usize = 0x140136020;
/// Copies `src` (a view matrix), zeroes its translation row, and multiplies by `proj`, writing the
/// translation-free offset view-projection into `dst`. This is the view-projection that camera-relative
/// opaque geometry actually uses; the camera world position is supplied separately. Static.
pub unsafe fn CalculateOffsetViewProjectionMatrix(
    src: *const crate::types::math::Matrix4,
    proj: *const crate::types::math::Matrix4,
    dst: *mut crate::types::math::Matrix4,
) {
    unsafe {
        let f: unsafe extern "system" fn(
            src: *const crate::types::math::Matrix4,
            proj: *const crate::types::math::Matrix4,
            dst: *mut crate::types::math::Matrix4,
        ) = ::std::mem::transmute(CalculateOffsetViewProjectionMatrix_ADDRESS);
        f(src, proj, dst)
    }
}
pub const CalculateOffsetWorldViewProjectionMatrix_ADDRESS: usize = 0x140136070;
/// Copies the world matrix `world` into `dst`, makes its translation row relative to
/// [`RenderContext::m_CameraPosition`](crate::graphics_engine::graphics_engine::RenderContext::m_CameraPosition)
/// (with `w = 1`), and multiplies it by
/// [`RenderContext::m_OffsetViewProjection`](crate::graphics_engine::graphics_engine::RenderContext::m_OffsetViewProjection):
/// the camera-relative world-view-projection the render blocks bake into their constant buffers
/// (`CRenderBlock::CalculateOffsetWorldViewProjectionMatrix`). Static.
pub unsafe fn CalculateOffsetWorldViewProjectionMatrix(
    ctx: *const crate::graphics_engine::graphics_engine::RenderContext,
    world: *const crate::types::math::Matrix4,
    dst: *mut crate::types::math::Matrix4,
) {
    unsafe {
        let f: unsafe extern "system" fn(
            ctx: *const crate::graphics_engine::graphics_engine::RenderContext,
            world: *const crate::types::math::Matrix4,
            dst: *mut crate::types::math::Matrix4,
        ) = ::std::mem::transmute(CalculateOffsetWorldViewProjectionMatrix_ADDRESS);
        f(ctx, world, dst)
    }
}
