#![cfg_attr(any(), rustfmt::skip)]
#[repr(C, align(4))]
/// `SWingsuitActionParams`: the wingsuit's per-character state, embedded in
/// [`Character`](crate::character::character::Character). Only some members are bound.
///
/// The transition members describe the opening into the suit. On entering a state that runs the
/// wingsuit's movement task while the character is in its transition to the suit
/// ([`SB_IN_TRANSITION_TO_WINGSUIT`](crate::state::StateBitFlag::SB_IN_TRANSITION_TO_WINGSUIT)), the task
/// ([`NStateTask_MovementWingSuitTask::OnEnter`](crate::input::parachute::NStateTask_MovementWingSuitTask::OnEnter))
/// records where the character and its velocity point and picks the direction the suit is to fly
/// out along. While the character's clip is within one of the transition's alignment segments, the
/// air physics ([`NAirMovement_UpdateAirPhysics`](crate::input::parachute::NAirMovement_UpdateAirPhysics))
/// turns the velocity and the character from the recorded directions toward that one.
pub struct WingsuitActionParams {
    _field_0: [u8; 156],
    /// The character's forward when the transition began: the negative Z axis of its world matrix.
    /// The air physics slerps the character's wanted direction from it toward
    /// [`m_TargetVelocityDir`](crate::character::wingsuit_action_params::WingsuitActionParams::m_TargetVelocityDir) within the `SEG_WINSGUIT_TRANSITION_ALIGN`,
    /// `SEG_WINSGUIT_TRANSITION_ALIGN_XZ` (the heading), and `SEG_WINSGUIT_TRANSITION_ALIGN_Y` (the
    /// pitch) segments.
    pub m_InitialCharacterDir: crate::types::math::Vector3,
    /// The direction of the character's measured velocity
    /// ([`Character::m_MeasuredWorldVelocity`](crate::character::character::Character::m_MeasuredWorldVelocity))
    /// when the transition began, normalized.
    pub m_InitialVelocityDir: crate::types::math::Vector3,
    /// The direction the transition turns the flight onto: the forward of the camera's input matrix
    /// (`GameCameraManager::GetInputMatrix`), its vertical component clamped to zero or below and
    /// limited by two angles of the character's movement settings (believed the suit's pitch
    /// limits; unverified), with the horizontal part rescaled to keep it a unit vector. Within the
    /// `SEG_WINSGUIT_TRANSITION_ALIGN` and `SEG_WINSGUIT_TRANSITION_ALIGN_VEL` segments, the air
    /// physics sets the velocity's direction to a slerp from
    /// [`m_InitialVelocityDir`](crate::character::wingsuit_action_params::WingsuitActionParams::m_InitialVelocityDir) toward this, by the smoothstepped
    /// segment time, keeping the velocity's magnitude. A camera pitched down therefore turns the
    /// speed the character opens with downward.
    pub m_TargetVelocityDir: crate::types::math::Vector3,
    /// The roll of the character's world matrix when the transition began, radians.
    pub m_InitialRoll: f32,
    _field_c4: [u8; 4],
    /// The character's world matrix when the transition began.
    pub m_InitialTransitionTransform: crate::types::math::Matrix4,
    /// Reset to the identity when the transition begins.
    pub m_PreviousTransitionTransform: crate::types::math::Matrix4,
    _field_148: [u8; 51],
    /// Whether the suit has stopped aligning the character to its velocity; cleared when the
    /// transition begins.
    pub m_StopWingsuitAlignWithVelocity: bool,
    _field_17c: [u8; 84],
}
fn _WingsuitActionParams_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0x1D0], WingsuitActionParams>([0u8; 0x1D0]);
    }
    unreachable!()
}
impl WingsuitActionParams {}
impl std::convert::AsRef<WingsuitActionParams> for WingsuitActionParams {
    fn as_ref(&self) -> &WingsuitActionParams {
        self
    }
}
impl std::convert::AsMut<WingsuitActionParams> for WingsuitActionParams {
    fn as_mut(&mut self) -> &mut WingsuitActionParams {
        self
    }
}
