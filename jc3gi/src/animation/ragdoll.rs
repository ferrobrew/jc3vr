#![cfg_attr(any(), rustfmt::skip)]
#[repr(C, align(4))]
/// The per-instance runtime state of the `NGetUpFromRagdoll` state task
/// (`NGetUpFromRagdoll::SInstanceProperties`).
pub struct GetUpFromRagdollInstanceProperties {
    /// How far the blend has run, seconds. [`NGetUpFromRagdoll_OnEnter`](crate::animation::ragdoll::NGetUpFromRagdoll_OnEnter) reads it from the
    /// character's blackboard, where [`NGetUpFromRagdoll_OnExit`](crate::animation::ragdoll::NGetUpFromRagdoll_OnExit) stores it, so the get-up state
    /// carries on from where the blend-in left off. [`NGetUpFromRagdoll_Update`](crate::animation::ragdoll::NGetUpFromRagdoll_Update) advances it by the
    /// update's [`m_Dt`](crate::state::StateContext::m_Dt) while it is short of
    /// [`GetUpFromRagdollProperties::m_BlendDuration`](crate::animation::ragdoll::GetUpFromRagdollProperties::m_BlendDuration), and derives the blend from it before
    /// advancing.
    pub m_BlendTime: f32,
    /// The character's [`m_WorldMatrixT1`](crate::character::character::Character::m_WorldMatrixT1) as
    /// the blend-in began, which the root's blend starts from.
    pub m_StartTransform: crate::types::math::Matrix4,
    /// Where the blend-in places the root: on the surface under the ragdoll's hips, aligned with
    /// it (`NRagdollUtility::CreateSurfaceAlignedCharacterWorldTransform`), facing as the ragdoll's
    /// pose matched.
    pub m_DestinationTransform: crate::types::math::Matrix4,
    /// The velocity of the surface under the hips, from the same call, which carries both ends of
    /// the root's blend along with a moving support.
    pub m_SupportVelocity: crate::types::math::Vector3,
}
fn _GetUpFromRagdollInstanceProperties_size_check() {
    unsafe {
        ::std::mem::transmute::<
            [u8; 0x90],
            GetUpFromRagdollInstanceProperties,
        >([0u8; 0x90]);
    }
    unreachable!()
}
impl GetUpFromRagdollInstanceProperties {}
impl std::convert::AsRef<GetUpFromRagdollInstanceProperties>
for GetUpFromRagdollInstanceProperties {
    fn as_ref(&self) -> &GetUpFromRagdollInstanceProperties {
        self
    }
}
impl std::convert::AsMut<GetUpFromRagdollInstanceProperties>
for GetUpFromRagdollInstanceProperties {
    fn as_mut(&mut self) -> &mut GetUpFromRagdollInstanceProperties {
        self
    }
}
#[repr(C, align(4))]
/// The per-state loaded properties of the `NGetUpFromRagdoll` state task
/// (`NGetUpFromRagdoll::SProperties`). Only some members are bound.
pub struct GetUpFromRagdollProperties {
    /// How long the blend from the ragdoll to the animation runs, seconds: the time over which
    /// [`NGetUpFromRagdoll_Update`](crate::animation::ragdoll::NGetUpFromRagdoll_Update) brings the ragdoll's
    /// [`m_BlendWeight`](crate::animation::ragdoll::RagdollInstance::m_BlendWeight) down to zero and, in the blend-in state,
    /// turns the root to its destination.
    pub m_BlendDuration: f32,
    /// Whether the task runs as the blend-in (`S_GETUP_BLENDIN`), which places the root, rather
    /// than as the get-up proper (`S_GETUP`), which plays the matched clip.
    pub m_IsBlendIn: bool,
    _field_5: [u8; 3],
}
fn _GetUpFromRagdollProperties_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0x8], GetUpFromRagdollProperties>([0u8; 0x8]);
    }
    unreachable!()
}
impl GetUpFromRagdollProperties {}
impl std::convert::AsRef<GetUpFromRagdollProperties> for GetUpFromRagdollProperties {
    fn as_ref(&self) -> &GetUpFromRagdollProperties {
        self
    }
}
impl std::convert::AsMut<GetUpFromRagdollProperties> for GetUpFromRagdollProperties {
    fn as_mut(&mut self) -> &mut GetUpFromRagdollProperties {
        self
    }
}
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
/// `S_GETUP`, distinguished by [`GetUpFromRagdollProperties::m_IsBlendIn`](crate::animation::ragdoll::GetUpFromRagdollProperties::m_IsBlendIn). It reads the blend
/// progress and support velocity from the character's blackboard and applies a
/// [`STATE_BOUND`](crate::animation::rule_system::AnimationModifierType::STATE_BOUND) modifier for the
/// matched get-up clip. For a valid world matrix in the blend-in state, it saves the current
/// transform and computes the destination transform from the hips and the supporting surface.
pub unsafe fn NGetUpFromRagdoll_OnEnter(
    context: *mut crate::state::StateContext,
    properties: *const crate::animation::ragdoll::GetUpFromRagdollProperties,
    instance: *mut crate::animation::ragdoll::GetUpFromRagdollInstanceProperties,
) {
    unsafe {
        let f: unsafe extern "system" fn(
            context: *mut crate::state::StateContext,
            properties: *const crate::animation::ragdoll::GetUpFromRagdollProperties,
            instance: *mut crate::animation::ragdoll::GetUpFromRagdollInstanceProperties,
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
    properties: *const crate::animation::ragdoll::GetUpFromRagdollProperties,
    instance: *mut crate::animation::ragdoll::GetUpFromRagdollInstanceProperties,
) {
    unsafe {
        let f: unsafe extern "system" fn(
            context: *mut crate::state::StateContext,
            properties: *const crate::animation::ragdoll::GetUpFromRagdollProperties,
            instance: *mut crate::animation::ragdoll::GetUpFromRagdollInstanceProperties,
        ) = ::std::mem::transmute(NGetUpFromRagdoll_OnExit_ADDRESS);
        f(context, properties, instance)
    }
}
pub const NGetUpFromRagdoll_Update_ADDRESS: usize = 0x14080E540;
/// Updates the `NGetUpFromRagdoll` state task in
/// [`UpdatePassPrePhysics_Serial`](crate::character::character::Character::UpdatePassPrePhysics_Serial).
/// It brings the ragdoll's [`m_BlendWeight`](crate::animation::ragdoll::RagdollInstance::m_BlendWeight) down as
/// [`m_BlendTime`](crate::animation::ragdoll::GetUpFromRagdollInstanceProperties::m_BlendTime) approaches
/// [`m_BlendDuration`](crate::animation::ragdoll::GetUpFromRagdollProperties::m_BlendDuration), to zero at the end. In the
/// blend-in state, it refreshes the destination transform early in the blend, sets the
/// character's world transform between the start and the destination (the orientation in
/// proportion to the blend's progress, the position reaching the destination within the blend's
/// first part), and enables [`gameControledVelocity`](crate::physics::CharacterInput::gameControledVelocity)
/// while positioning the proxy. The saved support velocity then advances both endpoints of the
/// position blend. In the get-up state, it sets
/// [`MOTION_STATE_TASK_DEFINED`](crate::character::character::Character::MOTION_STATE_TASK_DEFINED) and
/// clears [`gameControledVelocity`](crate::physics::CharacterInput::gameControledVelocity). Both paths
/// write the support velocity to [`wantedVelocity`](crate::physics::CharacterInput::wantedVelocity) in
/// the character's local space. An optional animation segment separately blends the character and
/// proxy orientation toward upright.
pub unsafe fn NGetUpFromRagdoll_Update(
    context: *mut crate::state::StateContext,
    properties: *const crate::animation::ragdoll::GetUpFromRagdollProperties,
    instance: *mut crate::animation::ragdoll::GetUpFromRagdollInstanceProperties,
) {
    unsafe {
        let f: unsafe extern "system" fn(
            context: *mut crate::state::StateContext,
            properties: *const crate::animation::ragdoll::GetUpFromRagdollProperties,
            instance: *mut crate::animation::ragdoll::GetUpFromRagdollInstanceProperties,
        ) = ::std::mem::transmute(NGetUpFromRagdoll_Update_ADDRESS);
        f(context, properties, instance)
    }
}
