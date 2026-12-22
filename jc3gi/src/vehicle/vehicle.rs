#![cfg_attr(any(), rustfmt::skip)]
#[repr(C, align(8))]
/// A plane (`CAirPlane`): a [`Vehicle`](crate::vehicle::vehicle::Vehicle) with fixed wings. Only some members are bound.
pub struct AirPlane {
    /// The plane's vehicle base.
    pub vehicle: crate::vehicle::vehicle::Vehicle,
}
fn _AirPlane_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0x54F0], AirPlane>([0u8; 0x54F0]);
    }
    unreachable!()
}
impl AirPlane {
    pub const UpdateVehicleInputsFromActionMap_ADDRESS: usize = 0x141060950;
    /// The plane's per-tick input reader, on top of the vehicle's own. Unless the plane is
    /// destroyed, its driver is knocked out or dead, an AI's input is stale, or it is under an EMP,
    /// it reads `action_map` (a `CActionMap`): the turn from `PLANE_TURN_LEFT` and
    /// `PLANE_TURN_RIGHT`, the roll from `PLANE_ROLL_LEFT` and `PLANE_ROLL_RIGHT`, the pitch from
    /// `PLANE_PITCH_UP` and `PLANE_PITCH_DOWN`, and the throttle into
    /// [`Vehicle::m_SteeringAcceleration`](crate::vehicle::vehicle::Vehicle::m_SteeringAcceleration) and [`Vehicle::m_SteeringBrake`](crate::vehicle::vehicle::Vehicle::m_SteeringBrake) (no acceleration while
    /// the movement is locked). With a living driver and the plane in control, a `PLANE_INC_TRUST`
    /// value above [`NITROUS_THRUST_THRESHOLD`](crate::vehicle::vehicle::AirPlane::NITROUS_THRUST_THRESHOLD) raises
    /// [`Vehicle::m_NitrousInput`](crate::vehicle::vehicle::Vehicle::m_NitrousInput) to it; otherwise the nitrous input is kept.
    pub unsafe fn UpdateVehicleInputsFromActionMap(
        &mut self,
        action_map: *mut ::std::ffi::c_void,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *mut Self,
                action_map: *mut ::std::ffi::c_void,
            ) = ::std::mem::transmute(Self::UpdateVehicleInputsFromActionMap_ADDRESS);
            f(self as *mut Self as _, action_map)
        }
    }
}
impl AirPlane {
    /// The thrust input above which a plane's input reader feeds the nitrous
    /// ([`Vehicle::m_NitrousInput`](crate::vehicle::vehicle::Vehicle::m_NitrousInput)): the plane's nitrous is a full `PLANE_INC_TRUST` rather than an
    /// input of its own.
    pub const NITROUS_THRUST_THRESHOLD: f32 = 0.9;
}
impl std::convert::AsRef<AirPlane> for AirPlane {
    fn as_ref(&self) -> &AirPlane {
        self
    }
}
impl std::convert::AsMut<AirPlane> for AirPlane {
    fn as_mut(&mut self) -> &mut AirPlane {
        self
    }
}
#[repr(C, align(8))]
/// `CDoorInfo`: one door part of a vehicle's [`VehicleDoorController`](crate::vehicle::vehicle::VehicleDoorController) and its state. A closed door
/// is merged into the vehicle's body; opening it loosens the part onto the hinge constraint of the
/// vehicle's physics prototype, as a body of its own
/// ([`PartInstance::GetPfxVehiclePartIfAny`](crate::vehicle::parts::PartInstance::GetPfxVehiclePartIfAny))
/// owned by a [`VehiclePartGameObject`](crate::vehicle::parts::VehiclePartGameObject).
///
/// Each post-simulation update, the controller acts on [`m_PendingState`](crate::vehicle::vehicle::DoorInfo::m_PendingState).
/// An opening request loosens the part
/// ([`PfxBreakable::EnablePart`](crate::vehicle::parts::PfxBreakable::EnablePart) with
/// [`PartEventReason::EPER_PartOperated`](crate::vehicle::parts::PartEventReason::EPER_PartOperated)),
/// and both requests convert the hinge to a powered one whose motor turns it toward the open or the
/// closed angle. A door that has opened stops its motor, unless it is kept open, and then swings
/// freely on its hinge. A freely swinging door whose hinge angle above its minimum
/// ([`PfxBreakable::GetHingeAngleAboveMin`](crate::vehicle::parts::PfxBreakable::GetHingeAngleAboveMin))
/// falls below [`LATCH_ANGLE_DEG`](crate::vehicle::vehicle::DoorInfo::LATCH_ANGLE_DEG) while it swings shut faster than
/// [`LATCH_SPEED_DEG_S`](crate::vehicle::vehicle::DoorInfo::LATCH_SPEED_DEG_S) is merged back into the body
/// ([`PartInstance::MergePart`](crate::vehicle::parts::PartInstance::MergePart), then
/// [`Vehicle::OnFinishedClosingDoor`](crate::vehicle::vehicle::Vehicle::OnFinishedClosingDoor)): a door swung shut hard latches. The speed is the change of
/// the angle since [`m_PreviousAngle_Deg`](crate::vehicle::vehicle::DoorInfo::m_PreviousAngle_Deg) over the update's step. A door
/// the motor closes is merged once it reaches its smallest angle.
///
/// The latch is skipped for a door with [`FLAG_KEEP_OPEN`](crate::vehicle::vehicle::DoorInfo::FLAG_KEEP_OPEN). Such a door that
/// is [`DoorState::DOOR_OPEN`](crate::vehicle::vehicle::DoorState::DOOR_OPEN) and touching nothing is asked to open again (a pending
/// [`DoorState::DOOR_OPENING`](crate::vehicle::vehicle::DoorState::DOOR_OPENING), so the motor turns it back) once the hinge's largest angle exceeds
/// its angle above the smallest plus [`m_KeepOpenMinAngle_Rad`](crate::vehicle::vehicle::DoorInfo::m_KeepOpenMinAngle_Rad) by
/// more than [`KEEP_OPEN_REOPEN_RAD`](crate::vehicle::vehicle::DoorInfo::KEEP_OPEN_REOPEN_RAD). With the kept angle at the
/// hinge's largest, that never holds, so the door swings freely and never latches. Only some
/// members are bound.
pub struct DoorInfo {
    /// The state the controller moves the door to on its next update, or
    /// [`DoorState::DOOR_CLOSED`](crate::vehicle::vehicle::DoorState::DOOR_CLOSED) when nothing is pending.
    pub m_PendingState: crate::vehicle::vehicle::DoorState,
    /// The current state. Successful `CVehicle::SpawnPhysicalPart` stores the spawned door
    /// object's weak reference in this entry and sets this to [`DoorState::DOOR_OPEN`](crate::vehicle::vehicle::DoorState::DOOR_OPEN)
    /// before the part's loosened event. The next post-simulation update replaces it with
    /// an opening or closing state only when a matching pending request starts an animation.
    pub m_State: crate::vehicle::vehicle::DoorState,
    pub m_DoorSlot: crate::vehicle::vehicle::DoorSlot,
    _field_c: [u8; 4],
    /// The door's part instance in the vehicle's physics body.
    pub m_PartInstance: *mut crate::vehicle::parts::PartInstance,
    _field_18: [u8; 4],
    /// The hinge's smallest angle, radians.
    pub m_HingeMinAngle_Rad: f32,
    /// The hinge's largest angle, radians.
    pub m_HingeMaxAngle_Rad: f32,
    _field_24: [u8; 4],
    /// The smallest angle a door kept open is held at, radians. An opening request sets it a given
    /// angle below the hinge's largest (no lower than the smallest) when it keeps the door open, and
    /// to the hinge's smallest otherwise.
    pub m_KeepOpenMinAngle_Rad: f32,
    /// A freely swinging door's hinge angle above its minimum on the controller's last update,
    /// degrees, from which it measures how fast the door swings shut.
    pub m_PreviousAngle_Deg: f32,
    _field_30: [u8; 12],
    pub m_Flags: u32,
    _field_40: [u8; 16],
}
fn _DoorInfo_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0x50], DoorInfo>([0u8; 0x50]);
    }
    unreachable!()
}
impl DoorInfo {}
impl DoorInfo {
    /// The flag of [`m_Flags`](crate::vehicle::vehicle::DoorInfo::m_Flags) an opening request that keeps the door open sets.
    pub const FLAG_KEEP_OPEN: u32 = 2;
    /// How far a kept-open door must fall short of its kept angle before it is asked to open again,
    /// radians. A static of the controller's update.
    pub const KEEP_OPEN_REOPEN_RAD: f32 = 0.0017453292;
    /// The angle above the hinge's smallest below which a free door swinging shut latches, degrees.
    /// A static of the controller's update.
    pub const LATCH_ANGLE_DEG: f32 = 2.0;
    /// The closing speed above which a free door within [`LATCH_ANGLE_DEG`](crate::vehicle::vehicle::DoorInfo::LATCH_ANGLE_DEG)
    /// latches, degrees per second. A static of the controller's update.
    pub const LATCH_SPEED_DEG_S: f32 = 10.0;
}
impl std::convert::AsRef<DoorInfo> for DoorInfo {
    fn as_ref(&self) -> &DoorInfo {
        self
    }
}
impl std::convert::AsMut<DoorInfo> for DoorInfo {
    fn as_mut(&mut self) -> &mut DoorInfo {
        self
    }
}
#[repr(C, align(8))]
/// One node of the red-black tree behind [`VehicleDoorController`](crate::vehicle::vehicle::VehicleDoorController)'s door map
/// (`std::_Tree_nod<...>::_Node`): a slot and its doors.
pub struct DoorMapNode {
    pub m_Left: *mut crate::vehicle::vehicle::DoorMapNode,
    pub m_Parent: *mut crate::vehicle::vehicle::DoorMapNode,
    pub m_Right: *mut crate::vehicle::vehicle::DoorMapNode,
    /// The slot this node holds.
    pub m_DoorSlot: crate::vehicle::vehicle::DoorSlot,
    _field_1c: [u8; 4],
    /// The first of the slot's doors (the vector's `_Myfirst`).
    pub m_DoorsBegin: *mut crate::vehicle::vehicle::DoorInfo,
    /// One past the last of the slot's doors (`_Mylast`).
    pub m_DoorsEnd: *mut crate::vehicle::vehicle::DoorInfo,
    _field_30: [u8; 17],
    /// Whether the node is the head, the tree's sentinel, rather than a slot (`_Isnil`).
    pub m_IsNil: bool,
    _field_42: [u8; 6],
}
fn _DoorMapNode_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0x48], DoorMapNode>([0u8; 0x48]);
    }
    unreachable!()
}
impl DoorMapNode {}
impl std::convert::AsRef<DoorMapNode> for DoorMapNode {
    fn as_ref(&self) -> &DoorMapNode {
        self
    }
}
impl std::convert::AsMut<DoorMapNode> for DoorMapNode {
    fn as_mut(&mut self) -> &mut DoorMapNode {
        self
    }
}
#[repr(i32)]
#[derive(PartialEq, Eq, PartialOrd, Ord, Debug, Copy, Clone)]
/// The door slots of a vehicle (`NVehicle::EDoorSlot`): which opening a [`DoorInfo`](crate::vehicle::vehicle::DoorInfo) is. A slot
/// may hold several door parts that open together.
pub enum DoorSlot {
    FRONT_LEFT = 0isize as _,
    FRONT_RIGHT = 1isize as _,
    REAR_LEFT = 2isize as _,
    REAR_RIGHT = 3isize as _,
    CENTER_LEFT = 4isize as _,
    CENTER_RIGHT = 5isize as _,
    TURRET_DOOR = 6isize as _,
    TRUNK = 7isize as _,
    HOOD = 8isize as _,
    REAR_DOOR = 9isize as _,
    CARGO_BAY_DOOR = 10isize as _,
    FOLDING_WING = 11isize as _,
    MISSILE_HATCH = 12isize as _,
}
fn _DoorSlot_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0x4], DoorSlot>([0u8; 0x4]);
    }
    unreachable!()
}
#[repr(i32)]
#[derive(PartialEq, Eq, PartialOrd, Ord, Debug, Copy, Clone)]
/// A door's state (`NVehicle::EDoorState`), as [`DoorInfo::m_State`](crate::vehicle::vehicle::DoorInfo::m_State) and
/// [`DoorInfo::m_PendingState`](crate::vehicle::vehicle::DoorInfo::m_PendingState) hold it.
pub enum DoorState {
    DOOR_OPEN = 0isize as _,
    DOOR_OPENING = 1isize as _,
    DOOR_CLOSING = 2isize as _,
    DOOR_MISSING = 3isize as _,
    DOOR_CLOSED = 4isize as _,
}
fn _DoorState_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0x4], DoorState>([0u8; 0x4]);
    }
    unreachable!()
}
#[repr(C, align(8))]
/// `CEntryVehicleDoorExistCondition`: an animation-graph condition on a vehicle entry of the
/// character's interaction graph, which holds while its slot has a door that has not broken off,
/// whether open or closed. Only the slot is bound.
pub struct EntryVehicleDoorExistCondition {
    _field_0: [u8; 16],
    /// The door slot the condition reads.
    pub m_DoorSlot: crate::vehicle::vehicle::DoorSlot,
    _field_14: [u8; 4],
}
fn _EntryVehicleDoorExistCondition_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0x18], EntryVehicleDoorExistCondition>([0u8; 0x18]);
    }
    unreachable!()
}
impl EntryVehicleDoorExistCondition {
    pub const EvaluateEntry_ADDRESS: usize = 0x140AC2140;
    /// Whether the entry's vehicle, the top root object of `entry`'s graph's context, is a
    /// [`Vehicle`](crate::vehicle::vehicle::Vehicle) whose slot [`m_DoorSlot`](crate::vehicle::vehicle::EntryVehicleDoorExistCondition::m_DoorSlot) has a door
    /// ([`Vehicle::DoorExists`](crate::vehicle::vehicle::Vehicle::DoorExists)).
    pub unsafe fn EvaluateEntry(
        &self,
        user: *mut crate::interaction::InteractionUserProxy,
        entry: *mut crate::interaction::InteractionGraphEntry,
    ) -> bool {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *const Self,
                user: *mut crate::interaction::InteractionUserProxy,
                entry: *mut crate::interaction::InteractionGraphEntry,
            ) -> bool = ::std::mem::transmute(Self::EvaluateEntry_ADDRESS);
            f(self as *const Self as _, user, entry)
        }
    }
}
impl std::convert::AsRef<EntryVehicleDoorExistCondition>
for EntryVehicleDoorExistCondition {
    fn as_ref(&self) -> &EntryVehicleDoorExistCondition {
        self
    }
}
impl std::convert::AsMut<EntryVehicleDoorExistCondition>
for EntryVehicleDoorExistCondition {
    fn as_mut(&mut self) -> &mut EntryVehicleDoorExistCondition {
        self
    }
}
#[repr(C, align(8))]
/// `CEntryVehicleDoorIsClosedCondition`: an animation-graph condition on a vehicle entry of the
/// character's interaction graph, which holds while the door of its slot exists and is closed.
/// An entry whose clip opens the door is expected to carry it, so that with that door open or
/// broken off the graph takes the slot's entry without a door (such as
/// `S_ENTER_PASSENGER_NO_DOOR_VEHICLE`), in which the character climbs in past the open doorway;
/// which entries carry it is in the shipped interaction graphs and is unverified. Only the slot is
/// bound.
pub struct EntryVehicleDoorIsClosedCondition {
    _field_0: [u8; 16],
    /// The door slot the condition reads.
    pub m_DoorSlot: crate::vehicle::vehicle::DoorSlot,
    _field_14: [u8; 4],
}
fn _EntryVehicleDoorIsClosedCondition_size_check() {
    unsafe {
        ::std::mem::transmute::<
            [u8; 0x18],
            EntryVehicleDoorIsClosedCondition,
        >([0u8; 0x18]);
    }
    unreachable!()
}
impl EntryVehicleDoorIsClosedCondition {
    pub const EvaluateEntry_ADDRESS: usize = 0x140AC2050;
    /// Whether the entry's vehicle, the top root object of `entry`'s graph's context, is a
    /// [`Vehicle`](crate::vehicle::vehicle::Vehicle) whose door of [`m_DoorSlot`](crate::vehicle::vehicle::EntryVehicleDoorIsClosedCondition::m_DoorSlot) exists and is closed
    /// ([`Vehicle::DoorExists`](crate::vehicle::vehicle::Vehicle::DoorExists), [`Vehicle::IsDoorClosed`](crate::vehicle::vehicle::Vehicle::IsDoorClosed)).
    pub unsafe fn EvaluateEntry(
        &self,
        user: *mut crate::interaction::InteractionUserProxy,
        entry: *mut crate::interaction::InteractionGraphEntry,
    ) -> bool {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *const Self,
                user: *mut crate::interaction::InteractionUserProxy,
                entry: *mut crate::interaction::InteractionGraphEntry,
            ) -> bool = ::std::mem::transmute(Self::EvaluateEntry_ADDRESS);
            f(self as *const Self as _, user, entry)
        }
    }
}
impl std::convert::AsRef<EntryVehicleDoorIsClosedCondition>
for EntryVehicleDoorIsClosedCondition {
    fn as_ref(&self) -> &EntryVehicleDoorIsClosedCondition {
        self
    }
}
impl std::convert::AsMut<EntryVehicleDoorIsClosedCondition>
for EntryVehicleDoorIsClosedCondition {
    fn as_mut(&mut self) -> &mut EntryVehicleDoorIsClosedCondition {
        self
    }
}
#[repr(C, align(8))]
/// A helicopter (`CHelicopter`): a [`Vehicle`](crate::vehicle::vehicle::Vehicle) flown by its rotors. Only its run-time type is bound.
pub struct Helicopter {}
impl Helicopter {
    pub const TYPE_ID_ADDRESS: usize = 0x140610050;
    /// `CHelicopter::TYPE_ID`: the run-time type id of `CHelicopter`, for
    /// [`GameObject::IsType`](crate::game::GameObject::IsType). Registers it on first use.
    pub unsafe fn TYPE_ID() -> *const u32 {
        unsafe {
            let f: unsafe extern "system" fn() -> *const u32 = ::std::mem::transmute(
                Self::TYPE_ID_ADDRESS,
            );
            f()
        }
    }
}
impl std::convert::AsRef<Helicopter> for Helicopter {
    fn as_ref(&self) -> &Helicopter {
        self
    }
}
impl std::convert::AsMut<Helicopter> for Helicopter {
    fn as_mut(&mut self) -> &mut Helicopter {
        self
    }
}
#[repr(C, align(4))]
/// The per-instance loaded properties of [`NStateTask_InputVehicleEnterTask`](crate::vehicle::vehicle::NStateTask_InputVehicleEnterTask)
/// (`NStateTask_InputVehicleEnterTask::SProperties`).
pub struct InputVehicleEnterTaskProperties {
    /// The action read.
    pub m_Button: crate::input::input_action_map::Action,
    /// How long the action must be held to move to another seat rather than enter, seconds.
    pub m_Holdtime: f32,
    /// How long an entry requested through the character's blackboard stays honoured, seconds.
    pub m_Buffertime: f32,
}
fn _InputVehicleEnterTaskProperties_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0xC], InputVehicleEnterTaskProperties>([0u8; 0xC]);
    }
    unreachable!()
}
impl InputVehicleEnterTaskProperties {}
impl std::convert::AsRef<InputVehicleEnterTaskProperties>
for InputVehicleEnterTaskProperties {
    fn as_ref(&self) -> &InputVehicleEnterTaskProperties {
        self
    }
}
impl std::convert::AsMut<InputVehicleEnterTaskProperties>
for InputVehicleEnterTaskProperties {
    fn as_mut(&mut self) -> &mut InputVehicleEnterTaskProperties {
        self
    }
}
#[repr(C, align(4))]
/// The per-instance loaded properties of [`NStateTask_InputVehicleExitTask`](crate::vehicle::vehicle::NStateTask_InputVehicleExitTask)
/// (`NStateTask_InputVehicleExitTask::SProperties`).
pub struct InputVehicleExitTaskProperties {
    /// The act the task queues to leave the seat (the runtime `idstring` value of an `ACT_*` id).
    pub m_Act: u32,
    /// The action whose release leaves the seat.
    pub m_Button: crate::input::input_action_map::Action,
    /// The longest the action may have been pressed before its release for the release to leave
    /// the seat, seconds.
    pub m_Time: f32,
}
fn _InputVehicleExitTaskProperties_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0xC], InputVehicleExitTaskProperties>([0u8; 0xC]);
    }
    unreachable!()
}
impl InputVehicleExitTaskProperties {}
impl std::convert::AsRef<InputVehicleExitTaskProperties>
for InputVehicleExitTaskProperties {
    fn as_ref(&self) -> &InputVehicleExitTaskProperties {
        self
    }
}
impl std::convert::AsMut<InputVehicleExitTaskProperties>
for InputVehicleExitTaskProperties {
    fn as_mut(&mut self) -> &mut InputVehicleExitTaskProperties {
        self
    }
}
#[repr(C, align(8))]
/// The input state task that enters a vehicle and changes seat in it
/// (`NStateTask_InputVehicleEnterTask`), for the local player outside cinematic mode.
pub struct NStateTask_InputVehicleEnterTask {}
impl NStateTask_InputVehicleEnterTask {
    pub const Update_ADDRESS: usize = 0x140824690;
    /// The per-frame update. With no seat change available, a press of
    /// [`InputVehicleEnterTaskProperties::m_Button`](crate::vehicle::vehicle::InputVehicleEnterTaskProperties::m_Button) queues `ACT_ENTER_VEHICLE` on every pressed
    /// frame. A seat change is available when the player's interaction node has a transition to a
    /// gunner seat ([`HasAvailableGunnerDestination`](crate::vehicle::vehicle::NStateTask_InputVehicleEnterTask::HasAvailableGunnerDestination)), when
    /// the player is in a gunner seat (the change is back to the driver's seat), or when the player
    /// is in the driver's seat of a vehicle with a reachable cargo bay. Then a press held for
    /// [`InputVehicleEnterTaskProperties::m_Holdtime`](crate::vehicle::vehicle::InputVehicleEnterTaskProperties::m_Holdtime) targets that seat and queues
    /// `ACT_ENTER_VEHICLE_MOUNTED_WEAPON` (or `ACT_ENTER_VEHICLE_CARGO_BAY` for the cargo bay),
    /// once per press, and a release sooner than that queues `ACT_ENTER_VEHICLE`.
    pub unsafe fn Update(
        ctx: *mut crate::state::StateContext,
        properties: *const crate::vehicle::vehicle::InputVehicleEnterTaskProperties,
        instance: *mut ::std::ffi::c_void,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                ctx: *mut crate::state::StateContext,
                properties: *const crate::vehicle::vehicle::InputVehicleEnterTaskProperties,
                instance: *mut ::std::ffi::c_void,
            ) = ::std::mem::transmute(Self::Update_ADDRESS);
            f(ctx, properties, instance)
        }
    }
    pub const HasAvailableGunnerDestination_ADDRESS: usize = 0x14081A200;
    /// Whether the user's current interaction node has a transition to a gunner seat node, or, off
    /// a node, whether any available graph entry leads to one. [`Update`](crate::vehicle::vehicle::NStateTask_InputVehicleEnterTask::Update) passes the
    /// local player's own proxy
    /// ([`Character::m_InteractionUserProxy`](crate::character::character::Character::m_InteractionUserProxy)).
    pub unsafe fn HasAvailableGunnerDestination(
        user: *const crate::interaction::InteractionUserProxy,
    ) -> bool {
        unsafe {
            let f: unsafe extern "system" fn(
                user: *const crate::interaction::InteractionUserProxy,
            ) -> bool = ::std::mem::transmute(
                Self::HasAvailableGunnerDestination_ADDRESS,
            );
            f(user)
        }
    }
}
impl std::convert::AsRef<NStateTask_InputVehicleEnterTask>
for NStateTask_InputVehicleEnterTask {
    fn as_ref(&self) -> &NStateTask_InputVehicleEnterTask {
        self
    }
}
impl std::convert::AsMut<NStateTask_InputVehicleEnterTask>
for NStateTask_InputVehicleEnterTask {
    fn as_mut(&mut self) -> &mut NStateTask_InputVehicleEnterTask {
        self
    }
}
#[repr(C, align(8))]
/// The input state task of a seated player that leaves the vehicle
/// (`NStateTask_InputVehicleExitTask`). The exit is a tap: the task reads the release of
/// [`InputVehicleExitTaskProperties::m_Button`](crate::vehicle::vehicle::InputVehicleExitTaskProperties::m_Button), and a press held longer than
/// [`InputVehicleExitTaskProperties::m_Time`](crate::vehicle::vehicle::InputVehicleExitTaskProperties::m_Time) before its release leaves nothing behind.
pub struct NStateTask_InputVehicleExitTask {}
impl NStateTask_InputVehicleExitTask {
    pub const Update_ADDRESS: usize = 0x140824990;
    /// The per-frame update, skipped while the `CROMManager` shows either of its availability
    /// notices. For the local player, when another occupant of the interaction graph is on the
    /// player's node, it queues [`InputVehicleExitTaskProperties::m_Act`](crate::vehicle::vehicle::InputVehicleExitTaskProperties::m_Act). For a character with an
    /// avatar, it queues the act on the frame the avatar's action map reports
    /// [`InputVehicleExitTaskProperties::m_Button`](crate::vehicle::vehicle::InputVehicleExitTaskProperties::m_Button) released with its time pressed before the
    /// release at most [`InputVehicleExitTaskProperties::m_Time`](crate::vehicle::vehicle::InputVehicleExitTaskProperties::m_Time). Both queue the act with a
    /// callback that runs [`NStateTask_InputVehicleExitTask_TeleportUpwards`](crate::vehicle::vehicle::NStateTask_InputVehicleExitTask_TeleportUpwards) when the queued
    /// action reports that it did not exit.
    pub unsafe fn Update(
        ctx: *mut crate::state::StateContext,
        properties: *const crate::vehicle::vehicle::InputVehicleExitTaskProperties,
        instance: *mut ::std::ffi::c_void,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                ctx: *mut crate::state::StateContext,
                properties: *const crate::vehicle::vehicle::InputVehicleExitTaskProperties,
                instance: *mut ::std::ffi::c_void,
            ) = ::std::mem::transmute(Self::Update_ADDRESS);
            f(ctx, properties, instance)
        }
    }
}
impl std::convert::AsRef<NStateTask_InputVehicleExitTask>
for NStateTask_InputVehicleExitTask {
    fn as_ref(&self) -> &NStateTask_InputVehicleExitTask {
        self
    }
}
impl std::convert::AsMut<NStateTask_InputVehicleExitTask>
for NStateTask_InputVehicleExitTask {
    fn as_mut(&mut self) -> &mut NStateTask_InputVehicleExitTask {
        self
    }
}
#[repr(i32)]
#[derive(PartialEq, Eq, PartialOrd, Ord, Debug)]
/// A vehicle seat identifier (`NVehicle::ESeat`): an index into [`Vehicle::m_Seats`](crate::vehicle::vehicle::Vehicle::m_Seats), with the
/// seat categories laid out in bands (driver, passengers, gunners, stunt positions, scripted).
pub enum Seat {
    EDriverSeat = 0isize as _,
    EPassengerSeat = 1isize as _,
    EGunnerSeat = 6isize as _,
    EStuntSeat = 8isize as _,
    EScriptedSeats = 20isize as _,
    ENoSeatIdentifier = -1isize as _,
}
fn _Seat_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0x4], Seat>([0u8; 0x4]);
    }
    unreachable!()
}
#[repr(C, align(8))]
/// A vehicle (`CVehicle`). Like other game objects it carries its `CGameObject` base at the same
/// offset as a character does
/// ([`Character::GAME_OBJECT_BASE_OFFSET`](crate::character::character::Character::GAME_OBJECT_BASE_OFFSET)),
/// and the vtable there serves RTTI and the transform virtuals. Only some members are bound.
pub struct Vehicle {
    _field_0: [u8; 559],
    /// The damageable object's general invulnerability. Vehicle damage admission refuses part
    /// damage while set, independently of each part's own protection.
    pub m_Invulnerable: bool,
    _field_230: [u8; 528],
    /// The signed throttle the vehicle's input reader last applied (`m_SteeringValues.Acceleration`).
    /// A plane's reader ([`AirPlane::UpdateVehicleInputsFromActionMap`](crate::vehicle::vehicle::AirPlane::UpdateVehicleInputsFromActionMap)) sets it to the
    /// `PLANE_INC_TRUST` value less the `PLANE_DEC_TRUST` value, so it is negative while braking.
    /// [`UpdateLandingGearVariables`](crate::vehicle::vehicle::Vehicle::UpdateLandingGearVariables) reads it.
    pub m_SteeringAcceleration: f32,
    /// The brake the vehicle's input reader last applied (`m_SteeringValues.Brake`), `0..=1`: a
    /// plane's is the `PLANE_DEC_TRUST` value.
    pub m_SteeringBrake: f32,
    _field_448: [u8; 12],
    /// The signed steering amount the vehicle's controller last applied
    /// (`m_SteeringValues.Turn`). It is the value of the vehicle's `steering_turn` variable, which
    /// value-driven effects and hinged parts can be driven by.
    pub m_SteeringTurn: f32,
    _field_458: [u8; 32],
    /// The vehicle's world transform at the start of the current simulation step, as the engine's
    /// row-major matrix.
    pub m_WorldMatrixT0: crate::types::math::Matrix4,
    /// The vehicle's world transform at the end of the current simulation step.
    pub m_WorldMatrixT1: crate::types::math::Matrix4,
    /// The render transform: [`m_WorldMatrixT0`](crate::vehicle::vehicle::Vehicle::m_WorldMatrixT0) and
    /// [`m_WorldMatrixT1`](crate::vehicle::vehicle::Vehicle::m_WorldMatrixT1) interpolated by the render update's frame
    /// fraction. `CVehicle::UpdateRender_Parallel` hands it to
    /// [`UpdateRender_ModelMatrices`](crate::vehicle::vehicle::Vehicle::UpdateRender_ModelMatrices).
    pub m_InterpolatedWorldMatrix: crate::types::math::Matrix4,
    _field_538: [u8; 1520],
    /// The vehicle's seats, indexed by [`Seat`](crate::vehicle::vehicle::Seat).
    pub m_Seats: [crate::vehicle::vehicle::VehicleSeat; 42],
    _field_1308: [u8; 724],
    /// The seat the local player occupies, or [`Seat::ENoSeatIdentifier`](crate::vehicle::vehicle::Seat::ENoSeatIdentifier). The game's input
    /// contexts test it against [`Seat::EDriverSeat`](crate::vehicle::vehicle::Seat::EDriverSeat) to decide whether driver controls apply.
    pub m_LocalPlayerSeat: crate::vehicle::vehicle::Seat,
    _field_15e0: [u8; 16],
    /// The interaction context that holds the vehicle's graph of seats and entries
    /// ([`InteractionContext::m_InteractionGraphs`](crate::interaction::InteractionContext::m_InteractionGraphs)), or null.
    pub m_InteractionContext: *mut crate::interaction::InteractionContext,
    _field_15f8: [u8; 112],
    /// The vehicle's doors, hood, trunk, hatches, and other opening parts, and their state.
    pub m_VehicleDoorController: crate::vehicle::vehicle::VehicleDoorController,
    _field_1690: [u8; 397],
    /// Whether the landing gear should be down. While the local player drives,
    /// [`UpdateLandingGearVariables`](crate::vehicle::vehicle::Vehicle::UpdateLandingGearVariables) rewrites it on every update;
    /// otherwise it keeps the value the AI steering last set.
    pub m_DesiredLandingGearState: bool,
    _field_181e: [u8; 18],
    /// The vehicle's stunt areas: where a character in a stunt position stands on it. A
    /// helicopter's stunt position is a hang from the airframe instead, entered through the
    /// vehicle's interaction context rather than an area.
    pub m_StuntAreas: crate::vehicle::stunt_areas::StuntAreas,
    _field_4938: [u8; 552],
    /// The vehicle's damage-immune mode. Vehicle damage admission suppresses part damage while set.
    pub m_InJesusMode: bool,
    _field_4b61: [u8; 107],
    /// Whether the vehicle is out of action: its explosion, its destruction, its annihilation, and
    /// an EMP's hit set it, and a repair clears it. Setting it from clear notifies the vehicle
    /// through a virtual.
    pub m_Incapacitated: bool,
    _field_4bcd: [u8; 53],
    /// Whether the holstered weapons of the characters seated in the vehicle are hidden: the
    /// seat states' hide task
    /// ([`NWeaponHideInVehicleTask_OnEnter`](crate::equipment::weapon_animation::NWeaponHideInVehicleTask_OnEnter))
    /// makes a holstered slot weapon holstered-invisible while it is set.
    pub m_HideCharacterWeapons: bool,
    _field_4c03: [u8; 49],
    /// The world-space point the vehicle's weapons aim at, written by
    /// [`SetAimTargetPosition`](crate::vehicle::vehicle::Vehicle::SetAimTargetPosition).
    pub m_AimingTargetPosition: crate::types::math::Vector3,
    _field_4c40: [u8; 16],
    /// The vehicle's built-in weapons, which aim from
    /// [`m_AimingTargetPosition`](crate::vehicle::vehicle::Vehicle::m_AimingTargetPosition).
    /// [`UpdatePostParts_WeaponsAttachment_Parallel`](crate::vehicle::vehicle::Vehicle::UpdatePostParts_WeaponsAttachment_Parallel)
    /// places each on the vehicle every update.
    pub m_BuiltInWeapons: crate::types::std_vector::Vector<
        crate::types::shared_ptr::SharedPtr<crate::equipment::weapon::WeaponBase>,
    >,
    /// The mounted weapons the vehicle carries, such as a turret's machine gun, each a strong
    /// reference whose weapon has the vehicle as its holder. A gunner seat's user mans one of them.
    /// [`UpdatePostParts_WeaponsAttachment_Parallel`](crate::vehicle::vehicle::Vehicle::UpdatePostParts_WeaponsAttachment_Parallel)
    /// places every non-null entry on its mount part each update. When the vehicle explodes, it
    /// drops each through the weapon's drop virtual
    /// ([`WeaponBase::OnDrop`](crate::equipment::weapon::WeaponBase::OnDrop)) and then clears the entry,
    /// releasing its reference, so the weapon is no longer placed and falls free.
    pub m_MountedWeapon: crate::types::std_vector::Vector<
        crate::types::shared_ptr::SharedPtr<crate::equipment::weapon::WeaponBase>,
    >,
    _field_4c90: [u8; 60],
    /// The nitrous input, `0..=1`: a plane's input reader raises it to the thrust input while that
    /// is above [`AirPlane::NITROUS_THRUST_THRESHOLD`](crate::vehicle::vehicle::AirPlane::NITROUS_THRUST_THRESHOLD).
    pub m_NitrousInput: f32,
    _field_4cd0: [u8; 120],
    /// How long, in seconds, AI-controlled vehicle weapons keep an externally supplied aim target.
    /// [`SetAimTargetPosition`](crate::vehicle::vehicle::Vehicle::SetAimTargetPosition) sets it to `-1` when the local player
    /// drives and to `2` otherwise.
    pub m_AIVehicleWeaponAimTimeout: f32,
    _field_4d4c: [u8; 132],
    /// The vehicle's physics body (`CPfxVehicle*`), whose breakable base, with the vehicle's
    /// parts, is at offset zero. [`IsMech`](crate::vehicle::vehicle::Vehicle::IsMech) tests its strafing wheel-steering
    /// controller.
    pub m_PfxVehicle: *mut crate::vehicle::parts::PfxBreakable,
    _field_4dd8: [u8; 1480],
    /// The hash of the vehicle's type name (`HashString` of names such as
    /// `v1706_boat_na_rocketboat`), compared by [`IsRocketBoat`](crate::vehicle::vehicle::Vehicle::IsRocketBoat).
    pub m_VehicleTypeNameHash: u32,
    _field_53a4: [u8; 324],
    /// Positive while the vehicle runs a parallel update phase. Calls that change the vehicle's
    /// state, such as the explosion, run at once only while it is zero or below, and are queued
    /// for later otherwise.
    pub m_InParallelUpdatePhaseCounter: i32,
    _field_54ec: [u8; 4],
}
fn _Vehicle_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0x54F0], Vehicle>([0u8; 0x54F0]);
    }
    unreachable!()
}
impl Vehicle {
    pub const TYPE_ID_ADDRESS: usize = 0x14060F3F0;
    /// `CVehicle::TYPE_ID`: the run-time type id of `CVehicle`, for
    /// [`GameObject::IsType`](crate::game::GameObject::IsType). Registers it on first use.
    pub unsafe fn TYPE_ID() -> *const u32 {
        unsafe {
            let f: unsafe extern "system" fn() -> *const u32 = ::std::mem::transmute(
                Self::TYPE_ID_ADDRESS,
            );
            f()
        }
    }
    pub const OpenDoor_ADDRESS: usize = 0x140FC7320;
    /// Asks every door of `slot` to open: makes sure the vehicle's physics body is in the world
    /// and the vehicle is in the update, then sets each [`DoorInfo`](crate::vehicle::vehicle::DoorInfo) of the slot's
    /// [`m_PendingState`](crate::vehicle::vehicle::DoorInfo::m_PendingState) to [`DoorState::DOOR_OPENING`](crate::vehicle::vehicle::DoorState::DOOR_OPENING) and clears its
    /// [`m_Flags`](crate::vehicle::vehicle::DoorInfo::m_Flags). With `keep_open`, the door is held open at least
    /// `keep_open_angle_deg` below its hinge's largest angle and reopens when pushed back
    /// ([`DoorInfo::FLAG_KEEP_OPEN`](crate::vehicle::vehicle::DoorInfo::FLAG_KEEP_OPEN)). The door controller acts on the request in the vehicle's
    /// post-simulation update (`CVehicle::UpdatePostSim_Doors`), which loosens the part onto its
    /// hinge ([`PfxBreakable::EnablePart`](crate::vehicle::parts::PfxBreakable::EnablePart)) and turns
    /// the hinge with a motor to the open angle.
    pub unsafe fn OpenDoor(
        &mut self,
        slot: crate::vehicle::vehicle::DoorSlot,
        keep_open: bool,
        keep_open_angle_deg: f32,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *mut Self,
                slot: crate::vehicle::vehicle::DoorSlot,
                keep_open: bool,
                keep_open_angle_deg: f32,
            ) = ::std::mem::transmute(Self::OpenDoor_ADDRESS);
            f(self as *mut Self as _, slot, keep_open, keep_open_angle_deg)
        }
    }
    pub const QuickOpenDoor_ADDRESS: usize = 0x140FC7430;
    /// Opens every door of `slot` with the same arguments and preparation as
    /// [`OpenDoor`](crate::vehicle::vehicle::Vehicle::OpenDoor), for the callers that want the door open quickly: the character
    /// animations' `quick_open_door` message and the hijacking explosive.
    pub unsafe fn QuickOpenDoor(
        &mut self,
        slot: crate::vehicle::vehicle::DoorSlot,
        keep_open: bool,
        keep_open_angle_deg: f32,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *mut Self,
                slot: crate::vehicle::vehicle::DoorSlot,
                keep_open: bool,
                keep_open_angle_deg: f32,
            ) = ::std::mem::transmute(Self::QuickOpenDoor_ADDRESS);
            f(self as *mut Self as _, slot, keep_open, keep_open_angle_deg)
        }
    }
    pub const CloseDoor_ADDRESS: usize = 0x140FC72B0;
    /// Asks every door of `slot` to close, the same way [`OpenDoor`](crate::vehicle::vehicle::Vehicle::OpenDoor) asks it to
    /// open: the door controller turns the hinge's motor back to its smallest angle and merges the
    /// part into the body there.
    pub unsafe fn CloseDoor(&mut self, slot: crate::vehicle::vehicle::DoorSlot) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *mut Self,
                slot: crate::vehicle::vehicle::DoorSlot,
            ) = ::std::mem::transmute(Self::CloseDoor_ADDRESS);
            f(self as *mut Self as _, slot)
        }
    }
    pub const IsDoorClosed_ADDRESS: usize = 0x140FC7510;
    /// Whether any door of `slot` is [`DoorState::DOOR_CLOSED`](crate::vehicle::vehicle::DoorState::DOOR_CLOSED): merged into the vehicle's body.
    /// False for a slot without doors, and for one whose doors hang open, are opening or closing,
    /// or broke off.
    pub unsafe fn IsDoorClosed(&self, slot: crate::vehicle::vehicle::DoorSlot) -> bool {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *const Self,
                slot: crate::vehicle::vehicle::DoorSlot,
            ) -> bool = ::std::mem::transmute(Self::IsDoorClosed_ADDRESS);
            f(self as *const Self as _, slot)
        }
    }
    pub const DoorExists_ADDRESS: usize = 0x140FC7540;
    /// Whether `slot` has a door that has not broken off: one of its [`DoorInfo`](crate::vehicle::vehicle::DoorInfo)s is not
    /// [`DoorState::DOOR_MISSING`](crate::vehicle::vehicle::DoorState::DOOR_MISSING).
    pub unsafe fn DoorExists(&self, slot: crate::vehicle::vehicle::DoorSlot) -> bool {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *const Self,
                slot: crate::vehicle::vehicle::DoorSlot,
            ) -> bool = ::std::mem::transmute(Self::DoorExists_ADDRESS);
            f(self as *const Self as _, slot)
        }
    }
    pub const OnFinishedClosingDoor_ADDRESS: usize = 0x14101A020;
    /// Notes that the doors of `slot` finished closing: queues the slot's door-closed effect usage
    /// (the folding wing, the cargo bay door, and the missile hatch have their own), and for the
    /// folding wing refreshes the stunt area edges. The door controller calls it after merging a
    /// door, from its latch and at the end of a motor close.
    pub unsafe fn OnFinishedClosingDoor(
        &mut self,
        slot: crate::vehicle::vehicle::DoorSlot,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *mut Self,
                slot: crate::vehicle::vehicle::DoorSlot,
            ) = ::std::mem::transmute(Self::OnFinishedClosingDoor_ADDRESS);
            f(self as *mut Self as _, slot)
        }
    }
    pub const SetAimTargetPosition_ADDRESS: usize = 0x140F24B00;
    /// Sets [`m_AimingTargetPosition`](crate::vehicle::vehicle::Vehicle::m_AimingTargetPosition) and refreshes
    /// [`m_AIVehicleWeaponAimTimeout`](crate::vehicle::vehicle::Vehicle::m_AIVehicleWeaponAimTimeout).
    pub unsafe fn SetAimTargetPosition(
        &mut self,
        position: *const crate::types::math::Vector3,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *mut Self,
                position: *const crate::types::math::Vector3,
            ) = ::std::mem::transmute(Self::SetAimTargetPosition_ADDRESS);
            f(self as *mut Self as _, position)
        }
    }
    pub const GetSeat_ADDRESS: usize = 0x140F24FB0;
    /// Returns the seat `character` occupies: the index of the seat whose graph node is the
    /// character's current interaction-graph node, or [`Seat::ENoSeatIdentifier`](crate::vehicle::vehicle::Seat::ENoSeatIdentifier).
    pub unsafe fn GetSeat(
        &self,
        character: *const crate::character::character::Character,
    ) -> crate::vehicle::vehicle::Seat {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *const Self,
                character: *const crate::character::character::Character,
            ) -> crate::vehicle::vehicle::Seat = ::std::mem::transmute(
                Self::GetSeat_ADDRESS,
            );
            f(self as *const Self as _, character)
        }
    }
    pub const GetOccupant_ADDRESS: usize = 0x140F24490;
    /// The character on `seat`'s graph node, dead or alive, or null for an empty seat and for one
    /// the vehicle does not have. A character still playing its entry is on no node yet, and one
    /// whose state left the graph is on its node until its user proxy's next update.
    pub unsafe fn GetOccupant(
        &self,
        seat: crate::vehicle::vehicle::Seat,
    ) -> *mut crate::character::character::Character {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *const Self,
                seat: crate::vehicle::vehicle::Seat,
            ) -> *mut crate::character::character::Character = ::std::mem::transmute(
                Self::GetOccupant_ADDRESS,
            );
            f(self as *const Self as _, seat)
        }
    }
    pub const GetGroundRelativePointVelocity_ADDRESS: usize = 0x140F26270;
    /// Writes to `velocity` the world velocity of the vehicle's physics body
    /// ([`m_PfxVehicle`](crate::vehicle::vehicle::Vehicle::m_PfxVehicle)) at the world point `point`, less the velocity of
    /// what its wheels stand on at that point, so a vehicle carried on a moving body reads its
    /// speed over that body. With no wheel on the ground, a physics body that keeps its last
    /// ground velocity (behind a flag of the body that is not mapped) takes that off instead. Always returns `true`. The animation graph's parent-vehicle
    /// speed condition (`CGraphParentVehicleSpeedCondition`) compares the squared length of the
    /// result at the seated character's position (the translation of
    /// [`Character::m_WorldMatrixT1`](crate::character::character::Character::m_WorldMatrixT1)) against
    /// its squared minimum and maximum speeds.
    pub unsafe fn GetGroundRelativePointVelocity(
        &self,
        point: *const crate::types::math::Vector3,
        velocity: *mut crate::types::math::Vector3,
    ) -> bool {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *const Self,
                point: *const crate::types::math::Vector3,
                velocity: *mut crate::types::math::Vector3,
            ) -> bool = ::std::mem::transmute(
                Self::GetGroundRelativePointVelocity_ADDRESS,
            );
            f(self as *const Self as _, point, velocity)
        }
    }
    pub const IsMech_ADDRESS: usize = 0x140F23990;
    /// Whether the vehicle is a mech: its physics body has a strafing wheel-steering controller.
    pub unsafe fn IsMech(&self) -> bool {
        unsafe {
            let f: unsafe extern "system" fn(this: *const Self) -> bool = ::std::mem::transmute(
                Self::IsMech_ADDRESS,
            );
            f(self as *const Self as _)
        }
    }
    pub const TeleportVehicle_ADDRESS: usize = 0x140F4FC60;
    /// Moves the vehicle to `transform` directly (through the `CGameObject` transform setter),
    /// invalidates its collision caches, and detaches any player grapple wire attached to it.
    /// Seated characters follow through their attachment.
    pub unsafe fn TeleportVehicle(
        &mut self,
        transform: *const crate::types::math::Matrix4,
        p2: f32,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *mut Self,
                transform: *const crate::types::math::Matrix4,
                p2: f32,
            ) = ::std::mem::transmute(Self::TeleportVehicle_ADDRESS);
            f(self as *mut Self as _, transform, p2)
        }
    }
    pub const UpdatePostParts_WeaponsAttachment_Parallel_ADDRESS: usize = 0x140F92FD0;
    /// Places each of the vehicle's weapons on it: calls each built-in weapon's
    /// attachment-transform virtual, and each non-null entry of
    /// [`m_MountedWeapon`](crate::vehicle::vehicle::Vehicle::m_MountedWeapon)'s, every update after the parts move.
    pub unsafe fn UpdatePostParts_WeaponsAttachment_Parallel(
        &mut self,
        context: *mut crate::game::GameObjectUpdateContext,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *mut Self,
                context: *mut crate::game::GameObjectUpdateContext,
            ) = ::std::mem::transmute(
                Self::UpdatePostParts_WeaponsAttachment_Parallel_ADDRESS,
            );
            f(self as *mut Self as _, context)
        }
    }
    pub const GetWeaponTurretCurrentYawAngle_ADDRESS: usize = 0x140F90FC0;
    /// The current yaw angle of the vehicle's weapon turret, read from the powered hinge controller
    /// of the turret part; `0` when the vehicle has no turret.
    pub unsafe fn GetWeaponTurretCurrentYawAngle(&self) -> f32 {
        unsafe {
            let f: unsafe extern "system" fn(this: *const Self) -> f32 = ::std::mem::transmute(
                Self::GetWeaponTurretCurrentYawAngle_ADDRESS,
            );
            f(self as *const Self as _)
        }
    }
    pub const UpdateRender_ModelMatrices_ADDRESS: usize = 0x140F90740;
    /// Sets the model matrix of every valid, unbroken part with a model to the part's
    /// [`m_RootSpaceTransform`](crate::vehicle::parts::PartInstance::m_RootSpaceTransform) times
    /// `transform` (through `NPfxBreakable::ForEachValidRenderablePart`), then copies the root-space
    /// transforms of the parts that attached objects hang from into those attachments. A zero
    /// `dtf`, or a vehicle flagged to snap, initialises each model matrix instead of updating it.
    /// Called from
    /// `CVehicle::UpdateRender_Parallel` with
    /// [`m_InterpolatedWorldMatrix`](crate::vehicle::vehicle::Vehicle::m_InterpolatedWorldMatrix) on the parallel render update,
    /// and from `CVehicle::InitTransform`.
    pub unsafe fn UpdateRender_ModelMatrices(
        &mut self,
        transform: *const crate::types::math::Matrix4,
        dtf: f32,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *mut Self,
                transform: *const crate::types::math::Matrix4,
                dtf: f32,
            ) = ::std::mem::transmute(Self::UpdateRender_ModelMatrices_ADDRESS);
            f(self as *mut Self as _, transform, dtf)
        }
    }
    pub const IsRocketBoat_ADDRESS: usize = 0x140F6F8F0;
    /// Whether the vehicle is the rocket boat: [`m_VehicleTypeNameHash`](crate::vehicle::vehicle::Vehicle::m_VehicleTypeNameHash)
    /// equals the hash of `v1706_boat_na_rocketboat` (computed once and cached). The sea-vehicle
    /// input, water-contact, and player action contexts use it. IDA labels this address
    /// `CWeaponBase::MarkNextWeaponComponentForFire`, but every caller passes a vehicle; the name
    /// here is descriptive.
    pub unsafe fn IsRocketBoat(&self) -> bool {
        unsafe {
            let f: unsafe extern "system" fn(this: *const Self) -> bool = ::std::mem::transmute(
                Self::IsRocketBoat_ADDRESS,
            );
            f(self as *const Self as _)
        }
    }
    pub const GetCurrentEffectiveNitrousUpgradeLevel_ADDRESS: usize = 0x140F25AA0;
    /// The vehicle's effective nitrous upgrade level (`NVehicle::EVehicleModUpgradeLevel`): `-1`
    /// when it has no nitrous, `0` for the base nitrous, and `1` for the improved one. A vehicle
    /// that can use mods and whose physics body has the nitrous physical action takes its level
    /// from the player profile's upgrades for its class (land for cars, motorcycles, and trains;
    /// sea for boats and submarines; air for helicopters and planes): the unlock upgrade gives the
    /// base level and the better upgrade the improved one. The vehicle's own minimum nitrous
    /// upgrade raises the result. The HUD shows the nitrous meter only above `-1`, and the
    /// vehicle's nitrous update burns nitrous only then.
    pub unsafe fn GetCurrentEffectiveNitrousUpgradeLevel(&self) -> i32 {
        unsafe {
            let f: unsafe extern "system" fn(this: *const Self) -> i32 = ::std::mem::transmute(
                Self::GetCurrentEffectiveNitrousUpgradeLevel_ADDRESS,
            );
            f(self as *const Self as _)
        }
    }
    pub const UpdateLandingGearVariables_ADDRESS: usize = 0x140F6F1D0;
    /// Moves the landing gear and its hatches toward
    /// [`m_DesiredLandingGearState`](crate::vehicle::vehicle::Vehicle::m_DesiredLandingGearState), and plays the gear's attached
    /// effects as they open, close, and lock. While the local player drives, it first chooses the
    /// desired state itself: down while the vehicle is low over the ground, slower than a deploy
    /// speed that the throttle in [`m_SteeringAcceleration`](crate::vehicle::vehicle::Vehicle::m_SteeringAcceleration) moves
    /// between the vehicle's take-off and landing speeds, and not tilted past the vehicle's landing
    /// tilt in the air; up otherwise while airborne. There is no player input for the gear.
    pub unsafe fn UpdateLandingGearVariables(
        &mut self,
        context: *const crate::game::GameObjectUpdateContext,
    ) {
        unsafe {
            let f: unsafe extern "system" fn(
                this: *mut Self,
                context: *const crate::game::GameObjectUpdateContext,
            ) = ::std::mem::transmute(Self::UpdateLandingGearVariables_ADDRESS);
            f(self as *mut Self as _, context)
        }
    }
}
impl Vehicle {
    /// The number of entries in [`m_Seats`](crate::vehicle::vehicle::Vehicle::m_Seats).
    pub const MAX_SEATS: u64 = 42;
}
impl std::convert::AsRef<Vehicle> for Vehicle {
    fn as_ref(&self) -> &Vehicle {
        self
    }
}
impl std::convert::AsMut<Vehicle> for Vehicle {
    fn as_mut(&mut self) -> &mut Vehicle {
        self
    }
}
#[repr(C, align(8))]
/// `CVehicleDoorController`: a vehicle's doors ([`DoorInfo`](crate::vehicle::vehicle::DoorInfo)), kept in a
/// `std::map<NVehicle::EDoorSlot, std::vector<CDoorInfo>>` keyed by [`DoorSlot`](crate::vehicle::vehicle::DoorSlot), and updated from
/// the vehicle's post-simulation update. Only some members are bound.
pub struct VehicleDoorController {
    _field_0: [u8; 8],
    /// The map's head node (`_Myhead`): its [`m_Parent`](crate::vehicle::vehicle::DoorMapNode::m_Parent) is the tree's
    /// root, and the tree's leaf links point back at it.
    pub m_DoorMapHead: *mut crate::vehicle::vehicle::DoorMapNode,
    _field_10: [u8; 16],
    /// The vehicle the doors belong to.
    pub m_Vehicle: *mut crate::vehicle::vehicle::Vehicle,
}
fn _VehicleDoorController_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0x28], VehicleDoorController>([0u8; 0x28]);
    }
    unreachable!()
}
impl VehicleDoorController {}
impl std::convert::AsRef<VehicleDoorController> for VehicleDoorController {
    fn as_ref(&self) -> &VehicleDoorController {
        self
    }
}
impl std::convert::AsMut<VehicleDoorController> for VehicleDoorController {
    fn as_mut(&mut self) -> &mut VehicleDoorController {
        self
    }
}
#[repr(C, align(8))]
/// One seat of a vehicle (`CVehicle::CSeat`). It is interaction-graph metadata (the graph node the
/// seated character occupies, the door slot, the window part, and whether the player may use it)
/// and carries no transform: a seated character's pose comes from its own attach bone and offset.
pub struct VehicleSeat {
    /// The interaction-graph node a character occupies while in this seat.
    /// [`Vehicle::GetSeat`](crate::vehicle::vehicle::Vehicle::GetSeat) matches a character's current node against it.
    pub m_GraphNode: *mut u8,
    _field_8: [u8; 40],
}
fn _VehicleSeat_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0x30], VehicleSeat>([0u8; 0x30]);
    }
    unreachable!()
}
impl VehicleSeat {}
impl std::convert::AsRef<VehicleSeat> for VehicleSeat {
    fn as_ref(&self) -> &VehicleSeat {
        self
    }
}
impl std::convert::AsMut<VehicleSeat> for VehicleSeat {
    fn as_mut(&mut self) -> &mut VehicleSeat {
        self
    }
}
#[repr(i32)]
#[derive(PartialEq, Eq, PartialOrd, Ord, Debug)]
/// The engine's vehicle classification (`NVehicle::EVehicleType`), stored on a vehicle as
/// `CVehicle::m_VehicleType` and returned by `CVehicle::GetVehicleType`, which is inlined at every
/// use in this build. Jetskis classify as [`EBOAT`](crate::vehicle::vehicle::VehicleType::EBOAT). The field's offset is not mapped.
pub enum VehicleType {
    ECAR = 0isize as _,
    EHELICOPTER = 1isize as _,
    EBOAT = 2isize as _,
    EAIRPLANE = 3isize as _,
    EMOTORCYCLE = 4isize as _,
    ESUB = 5isize as _,
    ETRAIN = 6isize as _,
}
fn _VehicleType_size_check() {
    unsafe {
        ::std::mem::transmute::<[u8; 0x4], VehicleType>([0u8; 0x4]);
    }
    unreachable!()
}
pub const NStateTask_InputVehicleExitTask_TeleportUpwards_ADDRESS: usize = 0x14081A3C0;
/// `NStateTask_InputVehicleExitTask::TeleportUpwards`, run from the vehicle-exit animation event
/// callback: probes upward from the character with a raycast and a sphere collision test for clear
/// space, forces the neutral state, and relocates the character there directly rather than through
/// the physics proxy (the placement itself is inferred from the call shape).
pub unsafe fn NStateTask_InputVehicleExitTask_TeleportUpwards(
    character: *mut crate::character::character::Character,
) {
    unsafe {
        let f: unsafe extern "system" fn(
            character: *mut crate::character::character::Character,
        ) = ::std::mem::transmute(
            NStateTask_InputVehicleExitTask_TeleportUpwards_ADDRESS,
        );
        f(character)
    }
}
