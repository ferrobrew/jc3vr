#![cfg_attr(any(), rustfmt::skip)]
#[repr(C, align(4))]
/// `SReelActionParams`: the per-character state of a grapple reel, embedded in
/// [`Character`](crate::character::character::Character). The reel task updates it as the reel runs. Only
/// some members are bound.
pub struct ReelActionParams {
    _field_0: [u8; 68],
    /// The direction from where the reel started toward its target, normalized: on the reel's
    /// first update, from the character's root toward the point the reel then steers to. On a
    /// vehicle that update first sets it from the body's position toward the hook, for the
    /// update's entry selection, then replaces it.
    pub m_OriginalDir: crate::types::math::Vector3,
    /// Where the reel started: the character's root on the reel's first update.
    pub m_OriginalPos: crate::types::math::Vector3,
    /// The distance from the reel's start to its first target.
    pub m_OrigReelDist: f32,
    _field_60: [u8; 36],
    /// The direction from the character's root to the reel's target on the previous tick. The reel
    /// task stores each tick's direction once the tick's target is known, and passes the stored one
    /// to the vehicle entry's update
    /// ([`VehicleGrapplePointProxy::UpdateVehicleReelInEntrySelection`](crate::equipment::grapple_point_proxy::VehicleGrapplePointProxy::UpdateVehicleReelInEntrySelection)),
    /// which faces a stunt-area entry along it.
    pub m_PreviousReelDirection: crate::types::math::Vector3,
}
fn _ReelActionParams_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0x90], ReelActionParams>([0u8; 0x90]);
    }
    unreachable!()
}
impl ReelActionParams {}
impl std::convert::AsRef<ReelActionParams> for ReelActionParams {
    fn as_ref(&self) -> &ReelActionParams {
        self
    }
}
impl std::convert::AsMut<ReelActionParams> for ReelActionParams {
    fn as_mut(&mut self) -> &mut ReelActionParams {
        self
    }
}
