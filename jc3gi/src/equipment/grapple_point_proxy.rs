#![cfg_attr(any(), rustfmt::skip)]
#[repr(i32)]
#[derive(PartialEq, Eq, PartialOrd, Ord, Debug, Copy, Clone)]
/// What a grapple attachment proxy is attached to (`CGrapplePointProxy::EAttachmentObjectInfo`),
/// stored in [`GrapplePointProxy::m_AttachmentObjectInfo`](crate::equipment::grapple_point_proxy::GrapplePointProxy::m_AttachmentObjectInfo). The reel task picks its arrival test by
/// it ([`NStateTask_ReelIn::Update`](crate::equipment::grappling_hook::NStateTask_ReelIn::Update)).
pub enum AttachmentObjectInfo {
    AOI_Invalid = 0isize as _,
    AOI_Character = 1isize as _,
    AOI_Vehicle = 2isize as _,
    AOI_Static = 3isize as _,
    AOI_Generic = 4isize as _,
}
fn _AttachmentObjectInfo_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0x4], AttachmentObjectInfo>([0u8; 0x4]);
    }
    unreachable!()
}
#[repr(C, align(8))]
/// A grapple attachment fixed to a character bone (`CCharacterBoneAttachedPointProxy`), a
/// [`GrapplePointProxy`](crate::equipment::grapple_point_proxy::GrapplePointProxy). Its visual getters multiply the local attachment transform by the bone
/// and character transforms. A proxy built for a bone is virtual only: its constraint hint
/// ([`GetConstraintHint`](crate::equipment::grapple_point_proxy::CharacterBoneAttachedPointProxy::GetConstraintHint)) permits no wire constraint until the
/// attachment is physicalized, and the device end of every wire
/// ([`GrapplingHook::AttachLocalWireEndToDevice`](crate::equipment::grappling_hook::GrapplingHook::AttachLocalWireEndToDevice))
/// is such a proxy, so the active wire never holds a physics constraint.
pub struct CharacterBoneAttachedPointProxy {}
impl CharacterBoneAttachedPointProxy {
    pub const GetVisualPositionAndNormalWS_ADDRESS: usize = 0x1408D8180;
    /// Writes the attachment's world position and normal, or returns false without a character.
    pub unsafe fn GetVisualPositionAndNormalWS(
        &self,
        position: *mut crate::types::math::Vector3,
        normal: *mut crate::types::math::Vector3,
    ) -> bool {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *const Self,
                position: *mut crate::types::math::Vector3,
                normal: *mut crate::types::math::Vector3,
            ) -> bool = ::std::mem::transmute(
                Self::GetVisualPositionAndNormalWS_ADDRESS,
            );
            f(self as *const Self as _, position, normal)
        }
    }
    pub const GetVisualTransformWS_ADDRESS: usize = 0x1408D8280;
    /// Writes the attachment's world transform, or returns false without a character.
    pub unsafe fn GetVisualTransformWS(
        &self,
        transform: *mut crate::types::math::Matrix4,
    ) -> bool {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *const Self,
                transform: *mut crate::types::math::Matrix4,
            ) -> bool = ::std::mem::transmute(Self::GetVisualTransformWS_ADDRESS);
            f(self as *const Self as _, transform)
        }
    }
    pub const GetConstraintHint_ADDRESS: usize = 0x1408CA4D0;
    /// No constraint for a proxy that is not live, has no character, or is virtual only; an active
    /// (physical) constraint otherwise.
    pub unsafe fn GetConstraintHint(&self) -> i32 {
        unsafe {
            let f: unsafe extern "system" fn(this: *const Self) -> i32 = ::std::mem::transmute(
                Self::GetConstraintHint_ADDRESS,
            );
            f(self as *const Self as _)
        }
    }
}
impl std::convert::AsRef<CharacterBoneAttachedPointProxy>
for CharacterBoneAttachedPointProxy {
    fn as_ref(&self) -> &CharacterBoneAttachedPointProxy {
        self
    }
}
impl std::convert::AsMut<CharacterBoneAttachedPointProxy>
for CharacterBoneAttachedPointProxy {
    fn as_mut(&mut self) -> &mut CharacterBoneAttachedPointProxy {
        self
    }
}
#[repr(C, align(8))]
/// A grapple attachment on a physics game object (`CGenericObjectPointProxy`), a
/// [`GrapplePointProxy`](crate::equipment::grapple_point_proxy::GrapplePointProxy).
pub struct GenericObjectPointProxy {}
impl GenericObjectPointProxy {
    pub const GetConstraintHint_ADDRESS: usize = 0x1409247D0;
    /// Returns no constraint for an invalid proxy or a weapon whose grappling mode reels without
    /// attaching. Rigid objects request a virtual or physical constraint according to their motion
    /// type; other valid objects request a physical constraint.
    pub unsafe fn GetConstraintHint(&self) -> i32 {
        unsafe {
            let f: unsafe extern "system" fn(this: *const Self) -> i32 = ::std::mem::transmute(
                Self::GetConstraintHint_ADDRESS,
            );
            f(self as *const Self as _)
        }
    }
}
impl std::convert::AsRef<GenericObjectPointProxy> for GenericObjectPointProxy {
    fn as_ref(&self) -> &GenericObjectPointProxy {
        self
    }
}
impl std::convert::AsMut<GenericObjectPointProxy> for GenericObjectPointProxy {
    fn as_mut(&mut self) -> &mut GenericObjectPointProxy {
        self
    }
}
#[repr(C, align(8))]
/// The base of every grapple attachment (`CGrapplePointProxy`): what a wire end
/// ([`WireEnd::m_PointProxy`](crate::equipment::wire_end::WireEnd::m_PointProxy)) is attached to. Its
/// virtual interface answers for the attached thing whatever its kind: where the attach point is,
/// how it moves, the body behind it, and its mass. Only some members are bound.
pub struct GrapplePointProxy {
    vftable: *const crate::equipment::grapple_point_proxy::GrapplePointProxyVftable,
    _field_8: [u8; 4],
    /// What the proxy is attached to; see [`AttachmentObjectInfo`](crate::equipment::grapple_point_proxy::AttachmentObjectInfo).
    pub m_AttachmentObjectInfo: crate::equipment::grapple_point_proxy::AttachmentObjectInfo,
}
fn _GrapplePointProxy_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0x10], GrapplePointProxy>([0u8; 0x10]);
    }
    unreachable!()
}
impl GrapplePointProxy {
    pub fn vftable(
        &self,
    ) -> *const crate::equipment::grapple_point_proxy::GrapplePointProxyVftable {
        self.vftable
            as *const crate::equipment::grapple_point_proxy::GrapplePointProxyVftable
    }
    /// Writes the attach point's world position and normal, or returns false when the
    /// attached thing is gone.
    pub unsafe fn GetVisualPositionAndNormalWS(
        &self,
        position: *mut crate::types::math::Vector3,
        normal: *mut crate::types::math::Vector3,
    ) -> bool {
        unsafe {
            let f = (&raw const (*self.vftable()).GetVisualPositionAndNormalWS).read();
            f(self as *const Self as _, position, normal)
        }
    }
    /// Whether the proxy and the thing it is attached to are live.
    pub unsafe fn IsOk(&self) -> bool {
        unsafe {
            let f = (&raw const (*self.vftable()).IsOk).read();
            f(self as *const Self as _)
        }
    }
    /// The attached object's mass, kilograms: its physics instance's mass for a dynamic
    /// object, a vehicle's own mass for a vehicle, and a very large mass for an object that is
    /// not dynamic.
    pub unsafe fn GetObjectMass(&self) -> f32 {
        unsafe {
            let f = (&raw const (*self.vftable()).GetObjectMass).read();
            f(self as *const Self as _)
        }
    }
    /// Writes the attach point's world velocity: for a physics object, its body's velocity at
    /// the point (the linear velocity plus the angular velocity's part at the point), and zero
    /// when the object is gone. The reel blends the character's carried velocity toward it
    /// ([`NStateTask_ReelIn::UpdateReelVelocity`](crate::equipment::grappling_hook::NStateTask_ReelIn::UpdateReelVelocity)).
    pub unsafe fn GetObjectAttachPointVelocity(
        &self,
        velocity: *mut crate::types::math::Vector3,
    ) {
        unsafe {
            let f = (&raw const (*self.vftable()).GetObjectAttachPointVelocity).read();
            f(self as *const Self as _, velocity)
        }
    }
    /// Writes the id of the body a wire constraint at this end would join, or the invalid id
    /// ([`PfxCharacterInstance::INVALID_BODY_ID`](crate::physics::PfxCharacterInstance::INVALID_BODY_ID))
    /// without one: a physics object's own body while it is dynamic, a
    /// character's proxy body or the ragdoll bone it is attached to.
    /// [`GrapplingHookWire::CreateConstraint`](crate::equipment::grappling_hook::GrapplingHookWire::CreateConstraint)
    /// reads both ends' bodies through it.
    pub unsafe fn GetRigidBodyForConstraint(&self, result: *mut u32) -> *mut u32 {
        unsafe {
            let f = (&raw const (*self.vftable()).GetRigidBodyForConstraint).read();
            f(self as *const Self as _, result)
        }
    }
    /// The attached game object (its `CGameObject` subobject), or null.
    pub unsafe fn GetGameObject(&self) -> *mut crate::game::GameObject {
        unsafe {
            let f = (&raw const (*self.vftable()).GetGameObject).read();
            f(self as *const Self as _)
        }
    }
}
impl std::convert::AsRef<GrapplePointProxy> for GrapplePointProxy {
    fn as_ref(&self) -> &GrapplePointProxy {
        self
    }
}
impl std::convert::AsMut<GrapplePointProxy> for GrapplePointProxy {
    fn as_mut(&mut self) -> &mut GrapplePointProxy {
        self
    }
}
#[repr(C, align(8))]
pub struct GrapplePointProxyVftable {
    _vfunc_0: unsafe extern "system" fn(
        this: *mut crate::equipment::grapple_point_proxy::GrapplePointProxy,
    ),
    /// Writes the attach point's world position and normal, or returns false when the
    /// attached thing is gone.
    pub GetVisualPositionAndNormalWS: unsafe extern "system" fn(
        this: *const crate::equipment::grapple_point_proxy::GrapplePointProxy,
        position: *mut crate::types::math::Vector3,
        normal: *mut crate::types::math::Vector3,
    ) -> bool,
    _vfunc_2: unsafe extern "system" fn(
        this: *mut crate::equipment::grapple_point_proxy::GrapplePointProxy,
    ),
    /// Whether the proxy and the thing it is attached to are live.
    pub IsOk: unsafe extern "system" fn(
        this: *const crate::equipment::grapple_point_proxy::GrapplePointProxy,
    ) -> bool,
    /// The attached object's mass, kilograms: its physics instance's mass for a dynamic
    /// object, a vehicle's own mass for a vehicle, and a very large mass for an object that is
    /// not dynamic.
    pub GetObjectMass: unsafe extern "system" fn(
        this: *const crate::equipment::grapple_point_proxy::GrapplePointProxy,
    ) -> f32,
    /// Writes the attach point's world velocity: for a physics object, its body's velocity at
    /// the point (the linear velocity plus the angular velocity's part at the point), and zero
    /// when the object is gone. The reel blends the character's carried velocity toward it
    /// ([`NStateTask_ReelIn::UpdateReelVelocity`](crate::equipment::grappling_hook::NStateTask_ReelIn::UpdateReelVelocity)).
    pub GetObjectAttachPointVelocity: unsafe extern "system" fn(
        this: *const crate::equipment::grapple_point_proxy::GrapplePointProxy,
        velocity: *mut crate::types::math::Vector3,
    ),
    _vfunc_6: unsafe extern "system" fn(
        this: *mut crate::equipment::grapple_point_proxy::GrapplePointProxy,
    ),
    _vfunc_7: unsafe extern "system" fn(
        this: *mut crate::equipment::grapple_point_proxy::GrapplePointProxy,
    ),
    _vfunc_8: unsafe extern "system" fn(
        this: *mut crate::equipment::grapple_point_proxy::GrapplePointProxy,
    ),
    _vfunc_9: unsafe extern "system" fn(
        this: *mut crate::equipment::grapple_point_proxy::GrapplePointProxy,
    ),
    _vfunc_10: unsafe extern "system" fn(
        this: *mut crate::equipment::grapple_point_proxy::GrapplePointProxy,
    ),
    _vfunc_11: unsafe extern "system" fn(
        this: *mut crate::equipment::grapple_point_proxy::GrapplePointProxy,
    ),
    _vfunc_12: unsafe extern "system" fn(
        this: *mut crate::equipment::grapple_point_proxy::GrapplePointProxy,
    ),
    _vfunc_13: unsafe extern "system" fn(
        this: *mut crate::equipment::grapple_point_proxy::GrapplePointProxy,
    ),
    _vfunc_14: unsafe extern "system" fn(
        this: *mut crate::equipment::grapple_point_proxy::GrapplePointProxy,
    ),
    _vfunc_15: unsafe extern "system" fn(
        this: *mut crate::equipment::grapple_point_proxy::GrapplePointProxy,
    ),
    /// Writes the id of the body a wire constraint at this end would join, or the invalid id
    /// ([`PfxCharacterInstance::INVALID_BODY_ID`](crate::physics::PfxCharacterInstance::INVALID_BODY_ID))
    /// without one: a physics object's own body while it is dynamic, a
    /// character's proxy body or the ragdoll bone it is attached to.
    /// [`GrapplingHookWire::CreateConstraint`](crate::equipment::grappling_hook::GrapplingHookWire::CreateConstraint)
    /// reads both ends' bodies through it.
    pub GetRigidBodyForConstraint: unsafe extern "system" fn(
        this: *const crate::equipment::grapple_point_proxy::GrapplePointProxy,
        result: *mut u32,
    ) -> *mut u32,
    _vfunc_17: unsafe extern "system" fn(
        this: *mut crate::equipment::grapple_point_proxy::GrapplePointProxy,
    ),
    _vfunc_18: unsafe extern "system" fn(
        this: *mut crate::equipment::grapple_point_proxy::GrapplePointProxy,
    ),
    _vfunc_19: unsafe extern "system" fn(
        this: *mut crate::equipment::grapple_point_proxy::GrapplePointProxy,
    ),
    _vfunc_20: unsafe extern "system" fn(
        this: *mut crate::equipment::grapple_point_proxy::GrapplePointProxy,
    ),
    _vfunc_21: unsafe extern "system" fn(
        this: *mut crate::equipment::grapple_point_proxy::GrapplePointProxy,
    ),
    /// The attached game object (its `CGameObject` subobject), or null.
    pub GetGameObject: unsafe extern "system" fn(
        this: *const crate::equipment::grapple_point_proxy::GrapplePointProxy,
    ) -> *mut crate::game::GameObject,
}
fn _GrapplePointProxyVftable_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0xB8], GrapplePointProxyVftable>([0u8; 0xB8]);
    }
    unreachable!()
}
impl GrapplePointProxyVftable {}
impl std::convert::AsRef<GrapplePointProxyVftable> for GrapplePointProxyVftable {
    fn as_ref(&self) -> &GrapplePointProxyVftable {
        self
    }
}
impl std::convert::AsMut<GrapplePointProxyVftable> for GrapplePointProxyVftable {
    fn as_mut(&mut self) -> &mut GrapplePointProxyVftable {
        self
    }
}
#[repr(i32)]
#[derive(PartialEq, Eq, PartialOrd, Ord, Debug, Copy, Clone)]
/// How a vehicle reel places its chosen stunt-area entry
/// (`CVehicleGrapplePointProxy::EStuntPlaneTargetPolicy`), in
/// [`VehicleGrapplePointProxy::m_StuntplaneTargetPolicy`](crate::equipment::grapple_point_proxy::VehicleGrapplePointProxy::m_StuntplaneTargetPolicy). The entry selection
/// ([`ExtractReelInEntryInfo`](crate::equipment::grapple_point_proxy::VehicleGrapplePointProxy::ExtractReelInEntryInfo)) sets it, from how
/// far the character lies off the area's plane as seen from where the hook struck, and each
/// recalculation
/// ([`RecalculateReelInEntryTranslation`](crate::equipment::grapple_point_proxy::VehicleGrapplePointProxy::RecalculateReelInEntryTranslation))
/// places the entry by it.
pub enum StuntPlaneTargetPolicy {
    STUNTPLANE_POLICY_NOT_SET = 0isize as _,
    STUNTPLANE_POLICY_EDGE = 1isize as _,
    STUNTPLANE_POLICY_ACTUAL_TARGET = 2isize as _,
}
fn _StuntPlaneTargetPolicy_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0x4], StuntPlaneTargetPolicy>([0u8; 0x4]);
    }
    unreachable!()
}
#[repr(C, align(8))]
/// A grapple attachment to a vehicle or one of its physics parts (`CVehicleGrapplePointProxy`).
/// While the character reels toward a vehicle it also holds the vehicle interaction-graph entry
/// the reel will end in, and the reel steers to that entry's start
/// ([`GetReelInStuntPosition`](crate::equipment::grapple_point_proxy::VehicleGrapplePointProxy::GetReelInStuntPosition)) rather than to the hook. On a
/// helicopter the reel prefers any valid entry on the door side and falls back to a hang entry, so
/// a reel onto a helicopter ends at its door side when one validates. On a vehicle with stunt
/// areas the entries are its stunt-area nodes, which carry no authored facing: the reel's direction
/// supplies it.
pub struct VehicleGrapplePointProxy {
    _field_0: [u8; 168],
    /// Where the reel's chosen entry starts, in the vehicle's interaction graph's space: the
    /// entry's goal less the land clip's root motion along the entry's facing. The reel's target
    /// while the entry stands chosen.
    pub m_ReelInEntryPositionGS: crate::types::math::Vector3,
    /// Where the reel's chosen entry ends, in the graph's space. Its sideways part is what the
    /// reel's revalidation of the entry compares the character's with: the entry stays chosen
    /// while either is near the graph's middle or both lie on one side.
    pub m_ReelInGoalPositionGS: crate::types::math::Vector3,
    /// The index of the reel's chosen entry in the vehicle's interaction graph, or -1 for none.
    /// While the reel runs, its update revalidates the chosen entry on every tick and, with none
    /// chosen or the chosen one no longer valid, selects afresh from the character's position and
    /// the reel's direction ([`ExtractReelInEntryInfo`](crate::equipment::grapple_point_proxy::VehicleGrapplePointProxy::ExtractReelInEntryInfo)): it prefers
    /// the nearest valid entry on the door side and falls back to the nearest hang entry, or, on a
    /// vehicle with stunt areas, takes the stunt-area entry whose start the reel's path reaches.
    pub m_ReelInEntryIndex: i32,
    /// How the chosen stunt-area entry is placed.
    pub m_StuntplaneTargetPolicy: crate::equipment::grapple_point_proxy::StuntPlaneTargetPolicy,
}
fn _VehicleGrapplePointProxy_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0xC8], VehicleGrapplePointProxy>([0u8; 0xC8]);
    }
    unreachable!()
}
impl VehicleGrapplePointProxy {
    pub const GetVehicleType_ADDRESS: usize = 0x14093CB50;
    /// The kind of vehicle the attachment is on: [`VehicleGrappleType::None`](crate::equipment::grapple_point_proxy::VehicleGrappleType::None) when the proxy is
    /// not live or has no vehicle.
    pub unsafe fn GetVehicleType(
        &self,
    ) -> crate::equipment::grapple_point_proxy::VehicleGrappleType {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *const Self,
            ) -> crate::equipment::grapple_point_proxy::VehicleGrappleType = ::std::mem::transmute(
                Self::GetVehicleType_ADDRESS,
            );
            f(self as *const Self as _)
        }
    }
    pub const IsCurrentEntryHangNode_ADDRESS: usize = 0x14093B050;
    /// Whether the reel's chosen vehicle entry has the `reel_in_hang` use tag: the reel ends in the
    /// vehicle's stunt hang rather than at its door side.
    pub unsafe fn IsCurrentEntryHangNode(&self) -> bool {
        unsafe {
            let f: unsafe extern "system" fn(this: *const Self) -> bool = ::std::mem::transmute(
                Self::IsCurrentEntryHangNode_ADDRESS,
            );
            f(self as *const Self as _)
        }
    }
    pub const GetVehiclePtr_ADDRESS: usize = 0x1409256F0;
    /// The vehicle the attachment is on, or null when it is gone.
    pub unsafe fn GetVehiclePtr(&self) -> *mut crate::vehicle::vehicle::Vehicle {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *const Self,
            ) -> *mut crate::vehicle::vehicle::Vehicle = ::std::mem::transmute(
                Self::GetVehiclePtr_ADDRESS,
            );
            f(self as *const Self as _)
        }
    }
    pub const UpdateVehicleReelInEntrySelection_ADDRESS: usize = 0x140944120;
    /// The reel's update of its chosen entry for `character`, reeling toward
    /// `extension_position` along `direction`. With an entry chosen
    /// ([`VehicleGrapplePointProxy::m_ReelInEntryIndex`](crate::equipment::grapple_point_proxy::VehicleGrapplePointProxy::m_ReelInEntryIndex)), the entry is offered to the character's
    /// interaction user, its act checked from the character's state, and its side revalidated; a
    /// valid entry has its start and goal recalculated. With none chosen, or the chosen one no
    /// longer valid, an entry is selected afresh. Returns whether an entry stands chosen. Returns
    /// false without choosing for a vehicle that is upside down or refuses reel entries.
    ///
    /// The reel task passes the reel's direction on the previous tick
    /// ([`ReelActionParams::m_PreviousReelDirection`](crate::character::reel_action_params::ReelActionParams::m_PreviousReelDirection)),
    /// and records the result in the hook's attachment setup: an entry stands chosen, or the reel
    /// steers to the hook itself.
    pub unsafe fn UpdateVehicleReelInEntrySelection(
        &mut self,
        character: *mut crate::character::character::Character,
        extension_position: *const crate::types::math::Vector3,
        direction: *const crate::types::math::Vector3,
    ) -> bool {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *mut Self,
                character: *mut crate::character::character::Character,
                extension_position: *const crate::types::math::Vector3,
                direction: *const crate::types::math::Vector3,
            ) -> bool = ::std::mem::transmute(
                Self::UpdateVehicleReelInEntrySelection_ADDRESS,
            );
            f(self as *mut Self as _, character, extension_position, direction)
        }
    }
    pub const GetReelInStuntPosition_ADDRESS: usize = 0x14093CA00;
    /// Writes the chosen entry's start ([`m_ReelInEntryPositionGS`](crate::equipment::grapple_point_proxy::VehicleGrapplePointProxy::m_ReelInEntryPositionGS))
    /// carried into the world through the vehicle's interaction graph's transform into
    /// `ws_pos_out`. Returns false for a proxy that is not live, without a chosen entry, or without
    /// a vehicle. The grappling hook reads it as the reel's target on a vehicle. The disassembler
    /// labels this function `CGrapplingHookWire::IsTowingAnything`.
    pub unsafe fn GetReelInStuntPosition(
        &self,
        ws_pos_out: *mut crate::types::math::Vector3,
    ) -> bool {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *const Self,
                ws_pos_out: *mut crate::types::math::Vector3,
            ) -> bool = ::std::mem::transmute(Self::GetReelInStuntPosition_ADDRESS);
            f(self as *const Self as _, ws_pos_out)
        }
    }
    pub const ExtractReelInEntryInfo_ADDRESS: usize = 0x14093B2F0;
    /// Selects the reel's entry afresh for `character` reeling toward `grappled_pos_ws` along
    /// `estimated_reel_direction_ws`, returning whether one was found. It first clears the chosen
    /// entry, its start, and its goal, so a selection that finds nothing leaves none chosen. It
    /// walks the vehicle's interaction-graph entries whose act, the grapple's stunt land, leads
    /// from the character's state to the entry's state. For a stunt-area node it places a reference
    /// transform at the hook's point, at the character's projection onto the area, or at the
    /// area's nearest edge ([`StuntPlaneTargetPolicy`](crate::equipment::grapple_point_proxy::StuntPlaneTargetPolicy)), facing along the reel's direction, and
    /// offsets the start from the goal by the land clip's root motion
    /// ([`CalculateReelInEntryTranslation`](crate::equipment::grapple_point_proxy::VehicleGrapplePointProxy::CalculateReelInEntryTranslation)). A candidate
    /// whose start lies behind the character along the direction is dropped, unless it is placed at
    /// the nearest edge of an area the character is over. It scores the rest with a path check,
    /// stores the winner in [`m_ReelInEntryIndex`](crate::equipment::grapple_point_proxy::VehicleGrapplePointProxy::m_ReelInEntryIndex) with its start, its
    /// goal, and its policy, and adds it to the character's interaction user as a valid entry.
    /// [`UpdateVehicleReelInEntrySelection`](crate::equipment::grapple_point_proxy::VehicleGrapplePointProxy::UpdateVehicleReelInEntrySelection) calls it.
    pub unsafe fn ExtractReelInEntryInfo(
        &mut self,
        character: *mut crate::character::character::Character,
        vehicle: *mut crate::vehicle::vehicle::Vehicle,
        grappled_pos_ws: *const crate::types::math::Vector3,
        estimated_reel_direction_ws: *const crate::types::math::Vector3,
    ) -> bool {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *mut Self,
                character: *mut crate::character::character::Character,
                vehicle: *mut crate::vehicle::vehicle::Vehicle,
                grappled_pos_ws: *const crate::types::math::Vector3,
                estimated_reel_direction_ws: *const crate::types::math::Vector3,
            ) -> bool = ::std::mem::transmute(Self::ExtractReelInEntryInfo_ADDRESS);
            f(
                self as *mut Self as _,
                character,
                vehicle,
                grappled_pos_ws,
                estimated_reel_direction_ws,
            )
        }
    }
    pub const RevalidateReelInEntry_ADDRESS: usize = 0x140910860;
    /// Whether the chosen `entry` of `graph` is still valid for `character`, by the sideways test
    /// [`m_ReelInGoalPositionGS`](crate::equipment::grapple_point_proxy::VehicleGrapplePointProxy::m_ReelInGoalPositionGS) describes.
    pub unsafe fn RevalidateReelInEntry(
        &mut self,
        character: *mut crate::character::character::Character,
        vehicle: *mut crate::vehicle::vehicle::Vehicle,
        user: *mut crate::interaction::InteractionUserProxy,
        graph: *mut crate::interaction::InteractionGraph,
        entry: *mut crate::interaction::InteractionGraphEntry,
    ) -> bool {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *mut Self,
                character: *mut crate::character::character::Character,
                vehicle: *mut crate::vehicle::vehicle::Vehicle,
                user: *mut crate::interaction::InteractionUserProxy,
                graph: *mut crate::interaction::InteractionGraph,
                entry: *mut crate::interaction::InteractionGraphEntry,
            ) -> bool = ::std::mem::transmute(Self::RevalidateReelInEntry_ADDRESS);
            f(self as *mut Self as _, character, vehicle, user, graph, entry)
        }
    }
    pub const RecalculateReelInEntryTranslation_ADDRESS: usize = 0x1408F7FC0;
    /// Moves the chosen `entry`'s start for `character` reeling toward `grappled_pos_ws`. For a
    /// stunt-area node it rebuilds the entry's reference transform facing along
    /// `estimated_reel_dir_ws`, placed as [`m_StuntplaneTargetPolicy`](crate::equipment::grapple_point_proxy::VehicleGrapplePointProxy::m_StuntplaneTargetPolicy)
    /// says; for another node, at the graph's closest point to the character. It offsets the start
    /// from the land clip's root motion
    /// ([`CalculateReelInEntryTranslation`](crate::equipment::grapple_point_proxy::VehicleGrapplePointProxy::CalculateReelInEntryTranslation)) and commits it
    /// to [`m_ReelInEntryPositionGS`](crate::equipment::grapple_point_proxy::VehicleGrapplePointProxy::m_ReelInEntryPositionGS) only when it lies ahead of the
    /// character along the entry's facing and, for a stunt-area node, the path to it is clear;
    /// otherwise the start stays where it was. Since the reel steers toward the start and, through
    /// the reel task's direction, the start's facing follows the reel, a character that passes the
    /// start on a moving vehicle is given one facing back the way it came.
    pub unsafe fn RecalculateReelInEntryTranslation(
        &mut self,
        character: *mut crate::character::character::Character,
        grappled_pos_ws: *const crate::types::math::Vector3,
        estimated_reel_dir_ws: *const crate::types::math::Vector3,
        user: *mut crate::interaction::InteractionUserProxy,
        graph: *mut crate::interaction::InteractionGraph,
        entry: *mut crate::interaction::InteractionGraphEntry,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *mut Self,
                character: *mut crate::character::character::Character,
                grappled_pos_ws: *const crate::types::math::Vector3,
                estimated_reel_dir_ws: *const crate::types::math::Vector3,
                user: *mut crate::interaction::InteractionUserProxy,
                graph: *mut crate::interaction::InteractionGraph,
                entry: *mut crate::interaction::InteractionGraphEntry,
            ) = ::std::mem::transmute(Self::RecalculateReelInEntryTranslation_ADDRESS);
            f(
                self as *mut Self as _,
                character,
                grappled_pos_ws,
                estimated_reel_dir_ws,
                user,
                graph,
                entry,
            )
        }
    }
    pub const CalculateReelInEntryTranslation_ADDRESS: usize = 0x1408D8DF0;
    /// Computes `entry`'s start and goal in graph space (`start_out`, `goal_out`) from the
    /// reference transform `reference_transform_gs` and the entry's animation's extracted root
    /// motion, for a reel along `direction_gs`. Returns whether it could. `recalculating` is true
    /// from the recalculation and false from the selection; `off_target` is true unless the entry is
    /// placed by [`StuntPlaneTargetPolicy::STUNTPLANE_POLICY_ACTUAL_TARGET`](crate::equipment::grapple_point_proxy::StuntPlaneTargetPolicy::STUNTPLANE_POLICY_ACTUAL_TARGET).
    pub unsafe fn CalculateReelInEntryTranslation(
        &mut self,
        user: *mut crate::interaction::InteractionUserProxy,
        entry: *mut crate::interaction::InteractionGraphEntry,
        direction_gs: *const crate::types::math::Vector3,
        reference_transform_gs: *const crate::types::math::Matrix4,
        recalculating: bool,
        off_target: bool,
        start_out: *mut crate::types::math::Vector3,
        goal_out: *mut crate::types::math::Vector3,
    ) -> bool {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *mut Self,
                user: *mut crate::interaction::InteractionUserProxy,
                entry: *mut crate::interaction::InteractionGraphEntry,
                direction_gs: *const crate::types::math::Vector3,
                reference_transform_gs: *const crate::types::math::Matrix4,
                recalculating: bool,
                off_target: bool,
                start_out: *mut crate::types::math::Vector3,
                goal_out: *mut crate::types::math::Vector3,
            ) -> bool = ::std::mem::transmute(
                Self::CalculateReelInEntryTranslation_ADDRESS,
            );
            f(
                self as *mut Self as _,
                user,
                entry,
                direction_gs,
                reference_transform_gs,
                recalculating,
                off_target,
                start_out,
                goal_out,
            )
        }
    }
    pub const ReattachToNewPos_ADDRESS: usize = 0x140944290;
    /// Moves the attachment to a new world-space position and normal, updating both its visual
    /// local transform and its physics-local attachment while retaining the vehicle.
    pub unsafe fn ReattachToNewPos(
        &mut self,
        position: *const crate::types::math::Vector3,
        normal: *const crate::types::math::Vector3,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *mut Self,
                position: *const crate::types::math::Vector3,
                normal: *const crate::types::math::Vector3,
            ) = ::std::mem::transmute(Self::ReattachToNewPos_ADDRESS);
            f(self as *mut Self as _, position, normal)
        }
    }
}
impl std::convert::AsRef<VehicleGrapplePointProxy> for VehicleGrapplePointProxy {
    fn as_ref(&self) -> &VehicleGrapplePointProxy {
        self
    }
}
impl std::convert::AsMut<VehicleGrapplePointProxy> for VehicleGrapplePointProxy {
    fn as_mut(&mut self) -> &mut VehicleGrapplePointProxy {
        self
    }
}
#[repr(i32)]
#[derive(PartialEq, Eq, PartialOrd, Ord, Debug, Copy, Clone)]
/// What kind of vehicle a vehicle grapple attachment is on
/// (`CVehicleGrapplePointProxy::EVehicleType`), from
/// [`VehicleGrapplePointProxy::GetVehicleType`](crate::equipment::grapple_point_proxy::VehicleGrapplePointProxy::GetVehicleType).
pub enum VehicleGrappleType {
    Car = 0isize as _,
    Helicopter = 1isize as _,
    Boat = 2isize as _,
    MotorBike = 3isize as _,
    AirPlane = 4isize as _,
    None = 5isize as _,
}
fn _VehicleGrappleType_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0x4], VehicleGrappleType>([0u8; 0x4]);
    }
    unreachable!()
}
