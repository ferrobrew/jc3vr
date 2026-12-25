#![cfg_attr(any(), rustfmt::skip)]
#[derive(Copy, Clone)]
#[repr(C, align(16))]
/// One box of a cull world (`SBFBCAABB`), as [`BFBCProcess`](crate::graphics_engine::bfbc::BFBCProcess) tests it.
pub struct BFBCAABB {
    /// The lowest corner.
    pub m_Min: crate::types::math::Vector3,
    /// What the box's word starts from in every cull.
    pub m_Flags: u32,
    /// The highest corner.
    pub m_Max: crate::types::math::Vector3,
    _field_1c: [u8; 4],
}
fn _BFBCAABB_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0x20], BFBCAABB>([0u8; 0x20]);
    }
    unreachable!()
}
impl BFBCAABB {}
impl std::convert::AsRef<BFBCAABB> for BFBCAABB {
    fn as_ref(&self) -> &BFBCAABB {
        self
    }
}
impl std::convert::AsMut<BFBCAABB> for BFBCAABB {
    fn as_mut(&mut self) -> &mut BFBCAABB {
        self
    }
}
/// The function [`BFBCProcess`](crate::graphics_engine::bfbc::BFBCProcess) hands the boxes that passed: the context, how many there are, the
/// caller's `user` word, and the boxes.
pub type BFBCCallback = unsafe extern "system" fn(
    bfbc: *mut crate::graphics_engine::bfbc::BFBCContext,
    count: i32,
    user: *mut ::std::ffi::c_void,
    results: *const crate::graphics_engine::bfbc::BFBCResult,
);
#[repr(C, align(8))]
/// A cull world (`SBFBCContext`): the boxes one owner registers, each with a word of user data, which
/// [`BFBCProcess`](crate::graphics_engine::bfbc::BFBCProcess) tests. The static world is a world of worlds: the user data of each of its boxes is
/// one model collection's own context. Its layout is internal to the culling library and not mapped.
pub struct BFBCContext {}
impl BFBCContext {}
impl std::convert::AsRef<BFBCContext> for BFBCContext {
    fn as_ref(&self) -> &BFBCContext {
        self
    }
}
impl std::convert::AsMut<BFBCContext> for BFBCContext {
    fn as_mut(&mut self) -> &mut BFBCContext {
        self
    }
}
#[derive(Copy, Clone)]
#[repr(C, align(16))]
/// The parameters of the frustum test (`SBFBCFrustumCullParameters`): the camera's frustum, then those
/// of the occluders that hide what is behind them.
pub struct BFBCFrustumCullParameters {
    /// The condition under which each frustum culls a box (`EBFBCCondition`).
    pub m_FrustumConditions: [i32; 32],
    /// The frustums. The first is the camera's.
    pub m_OccluderFrustums: [crate::graphics_engine::bfbc::BFBCOccluderFrustum; 32],
    /// How many frustums are tested: the camera's, plus one for each active occluder.
    pub m_FrustumCount: u32,
    _field_1284: [u8; 12],
}
fn _BFBCFrustumCullParameters_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0x1290], BFBCFrustumCullParameters>([0u8; 0x1290]);
    }
    unreachable!()
}
impl BFBCFrustumCullParameters {}
impl BFBCFrustumCullParameters {
    /// The condition (`EBFBCCondition`) under which a frustum culls a box that is wholly outside it, as
    /// the camera's is given.
    pub const CONDITION_OUTSIDE: i32 = 1;
}
impl std::convert::AsRef<BFBCFrustumCullParameters> for BFBCFrustumCullParameters {
    fn as_ref(&self) -> &BFBCFrustumCullParameters {
        self
    }
}
impl std::convert::AsMut<BFBCFrustumCullParameters> for BFBCFrustumCullParameters {
    fn as_mut(&mut self) -> &mut BFBCFrustumCullParameters {
        self
    }
}
#[repr(C, align(8))]
/// The occluder collection the BFBC occluder-frustum build draws candidates from. Opaque.
pub struct BFBCOccluderCollection {}
impl BFBCOccluderCollection {}
impl std::convert::AsRef<BFBCOccluderCollection> for BFBCOccluderCollection {
    fn as_ref(&self) -> &BFBCOccluderCollection {
        self
    }
}
impl std::convert::AsMut<BFBCOccluderCollection> for BFBCOccluderCollection {
    fn as_mut(&mut self) -> &mut BFBCOccluderCollection {
        self
    }
}
#[derive(Copy, Clone)]
#[repr(C, align(16))]
/// A cull frustum (`SBFBCOccluderFrustum`): a set of planes the cull tests boxes against.
pub struct BFBCOccluderFrustum {
    /// The planes, stored for the vectorised box test.
    pub m_Planes: [f32; 32],
    /// How many planes there are.
    pub m_PlaneCount: i32,
    _field_84: [u8; 12],
}
fn _BFBCOccluderFrustum_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0x90], BFBCOccluderFrustum>([0u8; 0x90]);
    }
    unreachable!()
}
impl BFBCOccluderFrustum {}
impl std::convert::AsRef<BFBCOccluderFrustum> for BFBCOccluderFrustum {
    fn as_ref(&self) -> &BFBCOccluderFrustum {
        self
    }
}
impl std::convert::AsMut<BFBCOccluderFrustum> for BFBCOccluderFrustum {
    fn as_mut(&mut self) -> &mut BFBCOccluderFrustum {
        self
    }
}
#[repr(C, align(8))]
/// The settings for the BFBC occluder-frustum build. Opaque.
pub struct BFBCOccluderFrustumSettings {}
impl BFBCOccluderFrustumSettings {}
impl std::convert::AsRef<BFBCOccluderFrustumSettings> for BFBCOccluderFrustumSettings {
    fn as_ref(&self) -> &BFBCOccluderFrustumSettings {
        self
    }
}
impl std::convert::AsMut<BFBCOccluderFrustumSettings> for BFBCOccluderFrustumSettings {
    fn as_mut(&mut self) -> &mut BFBCOccluderFrustumSettings {
        self
    }
}
#[repr(i32)]
#[derive(PartialEq, Eq, PartialOrd, Ord, Debug, Copy, Clone)]
/// A test [`BFBCProcess`](crate::graphics_engine::bfbc::BFBCProcess) applies to each box (`EBFBCProcessFunction`), which also decides the reading
/// of its [`BFBCProcessParameter`](crate::graphics_engine::bfbc::BFBCProcessParameter).
pub enum BFBCProcessFunction {
    E_BFBC_PROCESSFUNCTION_FRUSTUM_CULL = 0isize as _,
    E_BFBC_PROCESSFUNCTION_SIZE_CULL = 1isize as _,
    E_BFBC_PROCESSFUNCTION_LIGHTGRID = 2isize as _,
    E_BFBC_PROCESSFUNCTION_FOG_CULL = 3isize as _,
    E_BFBC_PROCESSFUNCTION_SCREENSPACE_SIZE_CULL = 4isize as _,
    E_BFBC_PROCESSFUNCTION_DISTANCE_SQUARED = 5isize as _,
}
fn _BFBCProcessFunction_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0x4], BFBCProcessFunction>([0u8; 0x4]);
    }
    unreachable!()
}
#[derive(Copy, Clone)]
#[repr(C, align(16))]
/// The parameters of one test (`SBFBCProcessParameter`), read by its [`BFBCProcessFunction`](crate::graphics_engine::bfbc::BFBCProcessFunction). Only two
/// readings are mapped.
pub union BFBCProcessParameter {
    pub m_FrustumCullParameters: ::core::mem::ManuallyDrop<
        crate::graphics_engine::bfbc::BFBCFrustumCullParameters,
    >,
    pub m_ScreenspaceSizeCullParameters: ::core::mem::ManuallyDrop<
        crate::graphics_engine::bfbc::BFBCScreenspaceSizeCullParameters,
    >,
}
fn _BFBCProcessParameter_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0x1290], BFBCProcessParameter>([0u8; 0x1290]);
    }
    unreachable!()
}
impl ::core::fmt::Debug for BFBCProcessParameter {
    fn fmt(&self, f: &mut ::core::fmt::Formatter<'_>) -> ::core::fmt::Result {
        f.write_str(concat!("BFBCProcessParameter", " { .. }"))
    }
}
#[repr(C, align(8))]
/// What a cull function carries from one cull to the next (`SBFBCProcessState`). Opaque.
pub struct BFBCProcessState {}
impl BFBCProcessState {}
impl std::convert::AsRef<BFBCProcessState> for BFBCProcessState {
    fn as_ref(&self) -> &BFBCProcessState {
        self
    }
}
impl std::convert::AsMut<BFBCProcessState> for BFBCProcessState {
    fn as_mut(&mut self) -> &mut BFBCProcessState {
        self
    }
}
#[derive(Copy, Clone)]
#[repr(C, align(8))]
/// One box that passed a cull (`SBFBCResult`).
pub struct BFBCResult {
    /// The user data the box was registered with: a model instance, or a model collection's context in
    /// the static world.
    pub m_ObjectUserData: *mut ::std::ffi::c_void,
    _field_8: [u8; 8],
}
fn _BFBCResult_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0x10], BFBCResult>([0u8; 0x10]);
    }
    unreachable!()
}
impl BFBCResult {}
impl std::convert::AsRef<BFBCResult> for BFBCResult {
    fn as_ref(&self) -> &BFBCResult {
        self
    }
}
impl std::convert::AsMut<BFBCResult> for BFBCResult {
    fn as_mut(&mut self) -> &mut BFBCResult {
        self
    }
}
#[derive(Copy, Clone)]
#[repr(C, align(4))]
/// The parameters of the size test (`SBFBCScreenspaceSizeCullParameters`): a box is culled when it
/// covers too little of the screen.
pub struct BFBCScreenspaceSizeCullParameters {
    /// Where the camera is.
    pub m_EyePosition: crate::types::math::Vector3,
    /// The share of the screen's height below which a box is culled.
    pub m_MinScreenspacePercentage: f32,
    /// The tangent of half the camera's vertical field of view.
    pub m_FovFactor: f32,
}
fn _BFBCScreenspaceSizeCullParameters_size_check() {
    unsafe {
        ::std::mem::transmute::<
            [u8; 0x14],
            BFBCScreenspaceSizeCullParameters,
        >([0u8; 0x14]);
    }
    unreachable!()
}
impl BFBCScreenspaceSizeCullParameters {}
impl std::convert::AsRef<BFBCScreenspaceSizeCullParameters>
for BFBCScreenspaceSizeCullParameters {
    fn as_ref(&self) -> &BFBCScreenspaceSizeCullParameters {
        self
    }
}
impl std::convert::AsMut<BFBCScreenspaceSizeCullParameters>
for BFBCScreenspaceSizeCullParameters {
    fn as_mut(&mut self) -> &mut BFBCScreenspaceSizeCullParameters {
        self
    }
}
#[derive(Copy, Clone)]
#[repr(C, align(4))]
/// What a cull did (`SBFBCStat`).
pub struct BFBCStat {
    pub m_Tested: u32,
    pub m_Culled: u32,
    pub m_CullTime: f32,
    pub m_CallbackTime: f32,
    pub m_TotalTime: f32,
    pub m_ActiveJobs: u32,
}
fn _BFBCStat_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0x18], BFBCStat>([0u8; 0x18]);
    }
    unreachable!()
}
impl BFBCStat {}
impl std::convert::AsRef<BFBCStat> for BFBCStat {
    fn as_ref(&self) -> &BFBCStat {
        self
    }
}
impl std::convert::AsMut<BFBCStat> for BFBCStat {
    fn as_mut(&mut self) -> &mut BFBCStat {
        self
    }
}
/// The most boxes [`BFBCProcess`](crate::graphics_engine::bfbc::BFBCProcess) tests in one batch.
pub const BFBC_BATCH_BOXES: u32 = 512;
/// The bit a test sets in the word of a box it culls.
pub const BFBC_CULLED: u32 = 1;
pub const BFBCProcess_ADDRESS: usize = 0x141E47E40;
/// Tests every box of `bfbc` with each of the `count` `process_functions` in order, a parameter each, and calls
/// `callback` with batches of the ones that pass them all.
///
/// It returns once every callback has. A context large enough and allowed to is split over CPU
/// fragments, so the callback can run on several threads at once. It copies the parameters, and takes
/// no lock against boxes being added or removed. `states` and `stats` may be null: a frustum test
/// without a state keeps nothing from one cull to the next. `occluder_mask` is zero for the static
/// world and one for the dynamic one.
pub unsafe fn BFBCProcess(
    bfbc: *mut crate::graphics_engine::bfbc::BFBCContext,
    count: u32,
    process_functions: *const crate::graphics_engine::bfbc::BFBCProcessFunction,
    parameters: *const crate::graphics_engine::bfbc::BFBCProcessParameter,
    states: *mut *mut crate::graphics_engine::bfbc::BFBCProcessState,
    occluder_mask: u16,
    user: *mut ::std::ffi::c_void,
    callback: unsafe extern "system" fn(
        bfbc: *mut crate::graphics_engine::bfbc::BFBCContext,
        count: i32,
        user: *mut ::std::ffi::c_void,
        results: *const crate::graphics_engine::bfbc::BFBCResult,
    ),
    stats: *mut crate::graphics_engine::bfbc::BFBCStat,
) {
    unsafe {
        let f: unsafe extern "system" fn(
            bfbc: *mut crate::graphics_engine::bfbc::BFBCContext,
            count: u32,
            process_functions: *const crate::graphics_engine::bfbc::BFBCProcessFunction,
            parameters: *const crate::graphics_engine::bfbc::BFBCProcessParameter,
            states: *mut *mut crate::graphics_engine::bfbc::BFBCProcessState,
            occluder_mask: u16,
            user: *mut ::std::ffi::c_void,
            callback: unsafe extern "system" fn(
                bfbc: *mut crate::graphics_engine::bfbc::BFBCContext,
                count: i32,
                user: *mut ::std::ffi::c_void,
                results: *const crate::graphics_engine::bfbc::BFBCResult,
            ),
            stats: *mut crate::graphics_engine::bfbc::BFBCStat,
        ) = ::std::mem::transmute(BFBCProcess_ADDRESS);
        f(
            bfbc,
            count,
            process_functions,
            parameters,
            states,
            occluder_mask,
            user,
            callback,
            stats,
        )
    }
}
pub const BFBCProcessFrustumCull_ADDRESS: usize = 0x141E45E30;
/// The frustum test ([`E_BFBC_PROCESSFUNCTION_FRUSTUM_CULL`](crate::graphics_engine::bfbc::BFBCProcessFunction::E_BFBC_PROCESSFUNCTION_FRUSTUM_CULL))
/// of one batch of at most [`BFBC_BATCH_BOXES`](crate::graphics_engine::bfbc::BFBC_BATCH_BOXES) boxes: tests each of the `count` boxes against every frustum of
/// `parameters` and sets [`BFBC_CULLED`](crate::graphics_engine::bfbc::BFBC_CULLED) in the word in `flags` of one that a frustum culls. A box whose
/// word has the bit already is not tested. `state` may be null. Several threads can run it at once.
pub unsafe fn BFBCProcessFrustumCull(
    parameters: *const crate::graphics_engine::bfbc::BFBCFrustumCullParameters,
    boxes: *const crate::graphics_engine::bfbc::BFBCAABB,
    count: i32,
    state: *mut crate::graphics_engine::bfbc::BFBCProcessState,
    flags: *mut u32,
) {
    unsafe {
        let f: unsafe extern "system" fn(
            parameters: *const crate::graphics_engine::bfbc::BFBCFrustumCullParameters,
            boxes: *const crate::graphics_engine::bfbc::BFBCAABB,
            count: i32,
            state: *mut crate::graphics_engine::bfbc::BFBCProcessState,
            flags: *mut u32,
        ) = ::std::mem::transmute(BFBCProcessFrustumCull_ADDRESS);
        f(parameters, boxes, count, state, flags)
    }
}
pub const BFBCCalculateCameraFrustum_ADDRESS: usize = 0x141E3B930;
/// Builds a six-plane camera cull frustum into `out` from a row-major view matrix and projection
/// matrix: it multiplies them and extracts the planes from the product (Gribb–Hartmann), so the
/// result is independent of the projection's handedness and depth convention.
pub unsafe fn BFBCCalculateCameraFrustum(
    view: *const f32,
    projection: *const f32,
    out: *mut crate::graphics_engine::bfbc::BFBCOccluderFrustum,
) {
    unsafe {
        let f: unsafe extern "system" fn(
            view: *const f32,
            projection: *const f32,
            out: *mut crate::graphics_engine::bfbc::BFBCOccluderFrustum,
        ) = ::std::mem::transmute(BFBCCalculateCameraFrustum_ADDRESS);
        f(view, projection, out)
    }
}
pub const BFBCCalculateOccluderFrustums_ADDRESS: usize = 0x141E46CA0;
/// Builds the occluder frustums for a cull: selects occluder candidates from `collection` with
/// `settings`, then builds a frustum per chosen occluder into `out_frustums`. Returns the number of
/// frustums built.
pub unsafe fn BFBCCalculateOccluderFrustums(
    collection: *mut crate::graphics_engine::bfbc::BFBCOccluderCollection,
    settings: *const crate::graphics_engine::bfbc::BFBCOccluderFrustumSettings,
    state: *mut crate::graphics_engine::bfbc::BFBCProcessState,
    out_frustums: *mut crate::graphics_engine::bfbc::BFBCOccluderFrustum,
) -> i32 {
    unsafe {
        let f: unsafe extern "system" fn(
            collection: *mut crate::graphics_engine::bfbc::BFBCOccluderCollection,
            settings: *const crate::graphics_engine::bfbc::BFBCOccluderFrustumSettings,
            state: *mut crate::graphics_engine::bfbc::BFBCProcessState,
            out_frustums: *mut crate::graphics_engine::bfbc::BFBCOccluderFrustum,
        ) -> i32 = ::std::mem::transmute(BFBCCalculateOccluderFrustums_ADDRESS);
        f(collection, settings, state, out_frustums)
    }
}
