#![cfg_attr(any(), rustfmt::skip)]
#[repr(C, align(8))]
/// A character's ragdoll instance (`NAnimationSystem::CRagdollInstanceImpl`): the Havok ragdoll
/// built from the character's ragdoll resource, its bodies in the physics world, and the
/// controllers that drive them toward the animated pose. While its owner controls its displacement
/// the bodies follow the animation; otherwise they simulate freely and the character follows them.
/// Only some members are bound.
pub struct RagdollInstance {
    _field_0: [u8; 8],
    /// The physics world the ragdoll's bodies live in.
    pub m_World: *mut crate::physics::hknpWorld,
    /// The Havok ragdoll: the ragdoll's bodies and constraints, and its skeleton.
    pub m_Ragdoll: *mut crate::physics::hknpRagdoll,
    _field_18: [u8; 156],
    /// How much of the simulated pose the post-physics update writes into the animated pose, 0 to
    /// 1, over the animation's own pose from the hips out. A new instance starts at 0 and nothing in
    /// the preset's sync raises it: the canopy's ragdoll update, the get-up, and the animation
    /// graph's ragdoll blending tasks do.
    pub m_BlendWeight: f32,
}
fn _RagdollInstance_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0xB8], RagdollInstance>([0u8; 0xB8]);
    }
    unreachable!()
}
impl RagdollInstance {
    pub const PrePhysicsUpdate_ADDRESS: usize = 0x14040EF50;
    /// The ragdoll's step before the physics: does nothing for a zero `dt`, a disabled instance,
    /// or one not yet in the world. Otherwise it applies the preset's parameters, takes
    /// `wanted_world_matrix` as the ragdoll's wanted transform, maps the current pose of `pose`
    /// ([`PoseProducer::m_PoseT1`](crate::animation::pose_producer::PoseProducer::m_PoseT1)) onto the ragdoll's skeleton through the skeleton mapper, reading
    /// it through the pose's synced model-space (or, for a local-space mapping, local-space)
    /// transforms, and drives the keyframed bodies and the constraint motors toward the mapped
    /// pose. It reads nothing else of `pose`. Called by the ragdoll's owner with its character's
    /// pose producer from `CCharacter::PrePhysicsUpdateRagdoll`, which passes the character's
    /// [`m_WorldMatrixT1`](crate::character::character::Character::m_WorldMatrixT1) as it stands before
    /// the physics step: the pre-physics pass runs it before the character's integrating physics
    /// update, and the ragdoll's pre-simulation callback moves each keyframed body to the mapped
    /// pose placed on that matrix. The post-physics blend
    /// ([`Character::PostPhysicsUpdateRagdoll`](crate::character::character::Character::PostPhysicsUpdateRagdoll))
    /// reads the bodies against the matrix after the step, so keyframed bodies trail the root by
    /// the step's motion.
    pub unsafe fn PrePhysicsUpdate(
        &mut self,
        wanted_world_matrix: *const crate::types::math::Matrix4,
        pose: *mut crate::animation::pose_producer::PoseProducer,
        dt: f32,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *mut Self,
                wanted_world_matrix: *const crate::types::math::Matrix4,
                pose: *mut crate::animation::pose_producer::PoseProducer,
                dt: f32,
            ) = ::std::mem::transmute(Self::PrePhysicsUpdate_ADDRESS);
            f(self as *mut Self as _, wanted_world_matrix, pose, dt)
        }
    }
}
impl std::convert::AsRef<RagdollInstance> for RagdollInstance {
    fn as_ref(&self) -> &RagdollInstance {
        self
    }
}
impl std::convert::AsMut<RagdollInstance> for RagdollInstance {
    fn as_mut(&mut self) -> &mut RagdollInstance {
        self
    }
}
pub const NGetUpFromRagdoll_OnEnter_ADDRESS: usize = 0x14080E370;
/// Enters the `NGetUpFromRagdoll` state task. Rico's graph runs it in `S_GETUP_BLENDIN` and
/// `S_GETUP`, distinguished by the task's blend-in property. It reads the ragdoll blend progress
/// and support velocity from the character's blackboard and applies a
/// [`STATE_BOUND`](crate::animation::rule_system::AnimationModifierType::STATE_BOUND) modifier for the
/// matched get-up clip. For a valid world matrix in the blend-in state, it saves the current
/// transform and computes the destination transform from the hips and the supporting surface.
pub unsafe fn NGetUpFromRagdoll_OnEnter(
    context: *mut crate::state::StateContext,
    properties: *const ::std::ffi::c_void,
    instance: *mut ::std::ffi::c_void,
) {
    unsafe {
        let f: unsafe extern "system" fn(
            context: *mut crate::state::StateContext,
            properties: *const ::std::ffi::c_void,
            instance: *mut ::std::ffi::c_void,
        ) = ::std::mem::transmute(NGetUpFromRagdoll_OnEnter_ADDRESS);
        f(context, properties, instance)
    }
}
pub const NGetUpFromRagdoll_OnExit_ADDRESS: usize = 0x14080E480;
/// Exits the `NGetUpFromRagdoll` state task. It stores the blend progress and support velocity
/// in the character's blackboard for the next state and clears the proxy input's
/// [`gameControledVelocity`](crate::physics::CharacterInput::gameControledVelocity).
pub unsafe fn NGetUpFromRagdoll_OnExit(
    context: *mut crate::state::StateContext,
    properties: *const ::std::ffi::c_void,
    instance: *mut ::std::ffi::c_void,
) {
    unsafe {
        let f: unsafe extern "system" fn(
            context: *mut crate::state::StateContext,
            properties: *const ::std::ffi::c_void,
            instance: *mut ::std::ffi::c_void,
        ) = ::std::mem::transmute(NGetUpFromRagdoll_OnExit_ADDRESS);
        f(context, properties, instance)
    }
}
pub const NGetUpFromRagdoll_Update_ADDRESS: usize = 0x14080E540;
/// Updates the `NGetUpFromRagdoll` state task in
/// [`UpdatePassPrePhysics_Serial`](crate::character::character::Character::UpdatePassPrePhysics_Serial).
/// It decreases the ragdoll's [`m_BlendWeight`](crate::animation::ragdoll::RagdollInstance::m_BlendWeight) as the blend
/// progresses. In the blend-in state, it refreshes the destination transform early in the blend,
/// interpolates the character's world position and orientation, and enables
/// [`gameControledVelocity`](crate::physics::CharacterInput::gameControledVelocity) while positioning
/// the proxy. The saved support velocity also advances both endpoints of the position blend.
/// In the get-up state, it sets
/// [`MOTION_STATE_TASK_DEFINED`](crate::character::character::Character::MOTION_STATE_TASK_DEFINED) and
/// clears [`gameControledVelocity`](crate::physics::CharacterInput::gameControledVelocity). Both paths
/// write the support velocity to [`wantedVelocity`](crate::physics::CharacterInput::wantedVelocity) in
/// the character's local space. An optional animation segment separately blends the character and
/// proxy orientation toward upright.
pub unsafe fn NGetUpFromRagdoll_Update(
    context: *mut crate::state::StateContext,
    properties: *const ::std::ffi::c_void,
    instance: *mut ::std::ffi::c_void,
) {
    unsafe {
        let f: unsafe extern "system" fn(
            context: *mut crate::state::StateContext,
            properties: *const ::std::ffi::c_void,
            instance: *mut ::std::ffi::c_void,
        ) = ::std::mem::transmute(NGetUpFromRagdoll_Update_ADDRESS);
        f(context, properties, instance)
    }
}
