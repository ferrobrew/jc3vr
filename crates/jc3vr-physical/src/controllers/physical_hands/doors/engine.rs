//! The vehicle doors' engine side: a vehicle's door controller, each door's part and box, and the
//! latch (`docs/engine/gameplay/vehicle-doors.md`).
//!
//! A vehicle's doors are the [`DoorInfo`]s of its door controller
//! ([`VehicleDoorController`](jc3gi::vehicle::vehicle::VehicleDoorController)), kept in a
//! red-black tree keyed by [`DoorSlot`]. A closed door is merged into the vehicle's body; an open
//! one hangs on its hinge as a body of its own ([`PartInstance::GetPfxVehiclePartIfAny`]) owned by
//! a [`VehiclePartGameObject`](jc3gi::vehicle::parts::VehiclePartGameObject). The latch is undone
//! the way the door controller undoes it, without the hinge's motor: [`Vehicle::OpenDoor`] puts
//! the vehicle's body in the world and the vehicle in the update, so that the controller's own
//! latch runs on the door afterwards, and its opening request is withdrawn before the controller
//! acts on it;
//! [`PfxBreakable::EnablePart`](jc3gi::vehicle::parts::PfxBreakable::EnablePart) then loosens the
//! part onto its hinge.
//!
//! Every function here runs on the game thread outside the physics step.

use std::{ffi::CStr, fmt, mem::MaybeUninit, ptr};

use glam::{Mat4, Vec3};
use jc3gi::{
    physics::{CustomGroupCollisionFilter, PhysicsGameObject, hknpBody},
    types::math::Vector3,
    vehicle::{
        parts::{ConstraintInfo, PartEventReason, PartInstance},
        vehicle::{DoorInfo, DoorMapNode, DoorSlot, DoorState, Vehicle},
    },
};
use jc3vr_body::controllers::{
    grab::models::ModelSet,
    physics::{
        bodies::{owner_of, slot},
        vehicles,
    },
};
use jc3vr_core::game_ptr::GamePtr;

use crate::controllers::physical_hands::{
    doors::{geometry::DoorBox, hinge},
    world::World,
};

/// Why a door could not be worked.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum DoorError {
    /// The vehicle is gone: its body no longer belongs to it.
    VehicleGone,
    /// The vehicle has no physics body or no such part.
    NoPart,
    /// The part broke off, or has no door entry.
    NoDoor,
    /// The part did not come loose onto its hinge.
    StayedLatched,
    /// The hinge is active, but its owned body is not readable yet.
    NoLooseBody,
}

impl fmt::Display for DoorError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let what = match self {
            DoorError::VehicleGone => "the vehicle is gone",
            DoorError::NoPart => "the vehicle has no such part",
            DoorError::NoDoor => "the part is no door, or broke off",
            DoorError::StayedLatched => "the door did not come loose onto its hinge",
            DoorError::NoLooseBody => {
                "the door's hinge is active, but its owned body is unavailable"
            }
        };
        write!(f, "physical hands: doors: {what}")
    }
}

impl std::error::Error for DoorError {}

/// One of a vehicle's doors as a hand sees it.
#[derive(Debug, Copy, Clone, PartialEq)]
pub struct DoorRead {
    pub slot: DoorSlot,
    pub part_index: u32,
    /// Whether the door is merged into the vehicle's body rather than hanging on its hinge.
    pub latched: bool,
    /// The door's box, from the part's root-space transform; `None` for a part without a model.
    pub door_box: Option<DoorBox>,
    /// The door's own body and its owner, while it hangs on its hinge.
    pub body: Option<(GamePtr<PhysicsGameObject>, u32)>,
    /// The door part's name hash, from its entry in the vehicle's parts resource; `None` for a
    /// part without one.
    pub(crate) part_hash: Option<u32>,
}

/// Whether the physics game object at `object`, owning its body `body`, is a vehicle part that has
/// come off its vehicle: no part of the vehicle still hangs from it by that body, such as a door or
/// hood torn off, or the vehicle is gone. A part hanging by its own constraint is still on the
/// vehicle, whatever it is: a door open on its hinge, a turret, or a hood or trunk lid loosened in
/// an explosion. A part owns two bodies on one motion, its world-collision body and the raycast
/// body a ray hits, and either is the part's ([`part_owns`]).
///
/// # Safety
///
/// `object` must be a live physics game object, on the game thread outside the physics step.
pub unsafe fn broken_off(object: GamePtr<PhysicsGameObject>, body: u32) -> bool {
    matches!(unsafe { attachment(object, body) }, Attachment::Off(_))
}

/// How a vehicle part's body stands to its vehicle, and why, for the reach's log.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Attachment {
    /// The object is no vehicle part.
    NotAPart,
    /// The part at this index hangs from its vehicle by its own constraint.
    Hangs(u32),
    /// The part is off its vehicle.
    Off(OffReason),
}

/// Why a vehicle part's body counts as off its vehicle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum OffReason {
    /// The vehicle is gone, or has no physics body or parts.
    NoVehicle,
    /// No part of the vehicle owns the body; these are the bodies the parts do own, one for a
    /// part with a body of its own.
    NoPartOwns(Vec<u32>),
    /// The part at this index owns the body but no longer hangs by a constraint: it broke off, or
    /// was merged back.
    NotHanging(u32),
}

impl fmt::Display for OffReason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            OffReason::NoVehicle => f.write_str("its vehicle is gone"),
            OffReason::NoPartOwns(bodies) => {
                write!(
                    f,
                    "no part of the vehicle owns the body (the parts' bodies: "
                )?;
                for (k, body) in bodies.iter().enumerate() {
                    write!(f, "{}{body}", if k == 0 { "" } else { ", " })?;
                }
                f.write_str(")")
            }
            OffReason::NotHanging(part) => {
                write!(
                    f,
                    "the part {part} that owns the body no longer hangs by a constraint"
                )
            }
        }
    }
}

/// How the vehicle part at `object`, owning its body `body`, stands to its vehicle.
///
/// # Safety
///
/// As [`broken_off`].
pub(crate) unsafe fn attachment(object: GamePtr<PhysicsGameObject>, body: u32) -> Attachment {
    if !unsafe { vehicles::is_vehicle_part(object) } {
        return Attachment::NotAPart;
    }
    let Some(vehicle) = (unsafe { vehicles::vehicle_of(object) }) else {
        return Attachment::Off(OffReason::NoVehicle);
    };
    let vehicle = unsafe { &mut *vehicle.as_ptr() };
    let Some(pfx) = (unsafe { vehicle.m_PfxVehicle.as_mut() }) else {
        return Attachment::Off(OffReason::NoVehicle);
    };
    if pfx.m_PartInstances.is_null() || pfx.m_ValidPartIndices.is_null() {
        return Attachment::Off(OffReason::NoVehicle);
    }
    let parts = (0..pfx.m_NumberOfValidParts as usize).map(|k| {
        let index = unsafe { *pfx.m_ValidPartIndices.add(k) };
        let part = unsafe { &mut *pfx.m_PartInstances.add(index as usize) };
        let part_body = unsafe { part.GetPfxVehiclePartIfAny().as_ref() }.map(|pfx| pfx.m_BodyId);
        PartAttachment {
            index,
            body: part_body,
            owns: part_body.is_some_and(|own| unsafe { part_owns(own, body) }),
            hangs: unsafe { part.IsConstraintActive() && !part.BrokeOffOrAncestorBrokeOff() },
        }
    });
    detached(parts)
}

/// Whether `body` is a body of the part whose own (world-collision) body is `part_body`: that one,
/// or the raycast body the part keeps beside it, which shares its motion.
///
/// # Safety
///
/// The game thread, outside the physics step.
pub(crate) unsafe fn part_owns(part_body: u32, body: u32) -> bool {
    if part_body == body {
        return true;
    }
    let Some(world) = (unsafe { World::get() }) else {
        return false;
    };
    let (Some(own), Some(other)) = (unsafe { slot(world.world(), part_body) }, unsafe {
        slot(world.world(), body)
    }) else {
        return false;
    };
    shares_motion(
        (own.m_motionId, own.m_flags),
        (other.m_motionId, other.m_flags),
    )
}

/// Every door of `vehicle` that has not broken off.
///
/// # Safety
///
/// `vehicle` must be a live vehicle.
pub unsafe fn doors(vehicle: GamePtr<Vehicle>) -> Vec<DoorRead> {
    let world = unsafe { vehicles::vehicle_frame(vehicle) };
    let mut doors = Vec::new();
    unsafe {
        each_door(vehicle, |_, slot, part| {
            doors.push(DoorRead {
                slot,
                part_index: part.m_PartInstanceIndex,
                latched: !part.IsConstraintActive(),
                door_box: door_box(world, part),
                body: loose_body(part),
                part_hash: part.m_PartProperties.as_ref().map(|p| p.m_name.m_hash),
            });
        })
    };
    doors
}

/// The door of `vehicle` at part index `part_index`, read now.
///
/// # Safety
///
/// `vehicle` must be a live vehicle.
pub(crate) unsafe fn door(vehicle: GamePtr<Vehicle>, part_index: u32) -> Option<DoorRead> {
    unsafe { doors(vehicle) }
        .into_iter()
        .find(|d| d.part_index == part_index)
}

/// Undo the latch of the door at part index `part_index` of `vehicle`, and return the door's own
/// body and its owner, now hanging on its hinge.
///
/// # Safety
///
/// The game thread, outside the physics step; `vehicle` must be a live vehicle.
pub(crate) unsafe fn unlatch(
    vehicle: GamePtr<Vehicle>,
    part_index: u32,
) -> Result<(GamePtr<PhysicsGameObject>, u32), DoorError> {
    let read = unsafe { door(vehicle, part_index) }.ok_or(DoorError::NoDoor)?;
    let vehicle_ref = unsafe { &mut *vehicle.as_ptr() };
    let pfx = unsafe { vehicle_ref.m_PfxVehicle.as_mut() }.ok_or(DoorError::NoPart)?;
    let part = unsafe { pfx.GetPartByIndex(part_index) };
    if part.is_null() {
        return Err(DoorError::NoPart);
    }
    if read.latched {
        // The vehicle's body joins the world and the vehicle the update, as for any opening, so
        // that the door controller's own latch acts on the loose door; the motor that request would
        // start is withdrawn before the controller's next update reads it.
        unsafe { vehicle_ref.OpenDoor(read.slot, false, 0.0) };
        unsafe {
            each_door(vehicle, |info, slot, _| {
                if slot == read.slot
                    && state_of(ptr::addr_of!(info.m_PendingState))
                        == DoorState::DOOR_OPENING as i32
                {
                    info.m_PendingState = DoorState::DOOR_CLOSED;
                }
            })
        };
        unsafe { pfx.EnablePart(part, PartEventReason::EPER_PartOperated, true) };
    }
    let part_ref = unsafe { &mut *part };
    if !unsafe { part_ref.IsConstraintActive() } {
        return Err(DoorError::StayedLatched);
    }
    let body = unsafe { loose_body(part_ref) }.ok_or(DoorError::NoLooseBody)?;
    // The state the controller gives a door whose part it spawns, as an opened door's.
    unsafe {
        each_door(vehicle, |info, _, p| {
            if p.m_PartInstanceIndex == part_index {
                info.m_State = DoorState::DOOR_OPEN;
            }
        })
    };
    if let Some(vehicle_body) = unsafe { vehicles::vehicle_body(vehicle) } {
        hinge::opened(vehicle, vehicle_body, part_index, read.slot);
    }
    Ok(body)
}

/// A loose door's hinge as its door entry keeps it.
#[derive(Debug, Copy, Clone, PartialEq)]
pub struct HingeRead {
    /// Whether the door is open and nothing is asked of it: no motor turns it, and no opening or
    /// closing request is pending.
    pub(crate) resting_open: bool,
    /// The hinge's travel from its smallest angle to its largest, radians.
    pub range_rad: f32,
    /// The door's own body and its owner.
    pub body: Option<(GamePtr<PhysicsGameObject>, u32)>,
}

/// The hinge of the loose door at part index `part_index` of `vehicle`; `None` for a door that is
/// latched, gone, or broken off.
///
/// # Safety
///
/// The game thread, outside the physics step; `vehicle` must be a live vehicle.
pub unsafe fn hinge(vehicle: GamePtr<Vehicle>, part_index: u32) -> Option<HingeRead> {
    let mut read = None;
    unsafe {
        each_door(vehicle, |info, _, part| {
            if part.m_PartInstanceIndex != part_index || !part.IsConstraintActive() {
                return;
            }
            read = Some(HingeRead {
                resting_open: state_of(ptr::addr_of!(info.m_State)) == DoorState::DOOR_OPEN as i32
                    && state_of(ptr::addr_of!(info.m_PendingState))
                        == DoorState::DOOR_CLOSED as i32,
                range_rad: (info.m_HingeMaxAngle_Rad - info.m_HingeMinAngle_Rad).abs(),
                body: loose_body(part),
            });
        })
    };
    read
}

/// Move the own body of the loose door at part index `part_index` of `vehicle` to the collision
/// layer `layer` (a [`PfxLayer`](jc3gi::physics::PfxLayer)), and return the layer it was in. `None`
/// for a door without a body of its own. The raycast body beside it keeps its layer, so a hand still
/// finds the door.
///
/// # Safety
///
/// The game thread, outside the physics step; `vehicle` must be a live vehicle.
pub(crate) unsafe fn set_layer(
    vehicle: GamePtr<Vehicle>,
    part_index: u32,
    layer: u32,
) -> Option<u32> {
    let mut before = None;
    unsafe {
        each_door(vehicle, |_, _, part| {
            if part.m_PartInstanceIndex != part_index || !part.IsConstraintActive() {
                return;
            }
            let Some(wrapper) = part.GetPfxVehiclePartIfAny().as_mut() else {
                return;
            };
            // The world is lent for the read alone: the wrapper takes it again to refresh the
            // body's collision.
            before = World::get()
                .and_then(|world| {
                    Some(slot(world.world(), wrapper.m_BodyId)?.m_collisionFilterInfo)
                })
                .map(|filter| filter & CustomGroupCollisionFilter::LAYER_MASK);
            if before.is_some() {
                wrapper.SetCollisionLayer(layer);
            }
        })
    };
    before
}

/// A door's hinge limits, from the door controller's entry and from the part's physics prototype.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(crate) struct HingeLimits {
    /// The door entry's smallest and largest hinge angles, radians.
    pub(crate) door_rad: (f32, f32),
    /// The prototype's limited hinge's signed angular limits, radians, when it reads as one.
    pub(crate) prototype_rad: Option<(f32, f32)>,
}

/// The hinge limits of the door at part index `part_index` of `vehicle`; `None` for a part that is
/// no door, or broke off.
///
/// # Safety
///
/// `vehicle` must be a live vehicle, on the game thread outside the physics step.
pub(crate) unsafe fn hinge_limits(
    vehicle: GamePtr<Vehicle>,
    part_index: u32,
) -> Option<HingeLimits> {
    let mut read = None;
    unsafe {
        each_door(vehicle, |info, _, part| {
            if part.m_PartInstanceIndex == part_index {
                read = Some((
                    (info.m_HingeMinAngle_Rad, info.m_HingeMaxAngle_Rad),
                    part.m_PartProperties.as_ref().map(|p| p.m_name.m_hash),
                ));
            }
        })
    };
    let (door_rad, hash) = read?;
    let prototype_rad = hash.and_then(|hash| {
        let vehicle = unsafe { &mut *vehicle.as_ptr() };
        let pfx = unsafe { vehicle.m_PfxVehicle.as_mut() }?;
        // SAFETY: the constraint info is plain numbers the call fills in.
        let mut info: ConstraintInfo = unsafe { MaybeUninit::zeroed().assume_init() };
        unsafe { pfx.GetConstraintInfoFromPrototype(hash, &mut info) }
            .then_some((info.m_MinAngle, info.m_MaxAngle))
    });
    Some(HingeLimits {
        door_rad,
        prototype_rad,
    })
}

/// A door's hinge as the log reads it: the part's name, its limits, and the angle it stands open at.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct HingeReadout {
    pub(crate) name: Option<String>,
    pub(crate) limits: Option<HingeLimits>,
    /// The angle above the hinge's smallest, radians.
    pub(crate) open_rad: f32,
}

impl HingeReadout {
    /// Read the hinge of the door at part index `part_index` of `vehicle` now.
    ///
    /// # Safety
    ///
    /// `vehicle` must be a live vehicle, on the game thread outside the physics step.
    pub(crate) unsafe fn of(vehicle: GamePtr<Vehicle>, part_index: u32) -> Self {
        Self {
            name: unsafe { part_name(vehicle, part_index) },
            limits: unsafe { hinge_limits(vehicle, part_index) },
            open_rad: unsafe { open_angle(vehicle, part_index) },
        }
    }
}

impl fmt::Display for HingeReadout {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let degrees =
            |(min, max): (f32, f32)| format!("{:.1} to {:.1}", min.to_degrees(), max.to_degrees());
        match self.limits {
            Some(limits) => write!(
                f,
                "door entry {} deg, prototype {} deg",
                degrees(limits.door_rad),
                limits
                    .prototype_rad
                    .map_or_else(|| "unreadable".to_owned(), degrees),
            )?,
            None => f.write_str("no door entry")?,
        }
        write!(f, ", open {:.1} deg", self.open_rad.to_degrees())
    }
}

/// Whether the door controller's own latch acts on the door at part index `part_index` of
/// `vehicle`. Off, the door is kept open at its hinge's largest angle
/// ([`DoorInfo::FLAG_KEEP_OPEN`] with [`DoorInfo::m_KeepOpenMinAngle_Rad`] at the largest), which
/// skips the latch and never asks the motor to reopen it, so the door swings freely and never
/// latches. On restores an opened door's kept angle, the hinge's smallest.
///
/// # Safety
///
/// The game thread, outside the physics step; `vehicle` must be a live vehicle.
pub(crate) unsafe fn set_native_latch(vehicle: GamePtr<Vehicle>, part_index: u32, on: bool) {
    unsafe {
        each_door(vehicle, |info, _, part| {
            if part.m_PartInstanceIndex != part_index {
                return;
            }
            if on {
                info.m_Flags &= !DoorInfo::FLAG_KEEP_OPEN;
                info.m_KeepOpenMinAngle_Rad = info.m_HingeMinAngle_Rad;
            } else {
                info.m_Flags |= DoorInfo::FLAG_KEEP_OPEN;
                info.m_KeepOpenMinAngle_Rad = info.m_HingeMaxAngle_Rad;
            }
        })
    };
}

/// Latch the loose door at part index `part_index` of `vehicle` as the door controller's latch
/// does: merge its part into the vehicle's body ([`PartInstance::MergePart`]) and note the slot
/// finished closing ([`Vehicle::OnFinishedClosingDoor`]), with the controller's own latch restored
/// first.
///
/// # Safety
///
/// The game thread, outside the physics step; `vehicle` must be a live vehicle.
pub(crate) unsafe fn latch(vehicle: GamePtr<Vehicle>, part_index: u32) {
    let mut found = None;
    unsafe {
        each_door(vehicle, |info, slot, part| {
            if part.m_PartInstanceIndex != part_index || !part.IsConstraintActive() {
                return;
            }
            info.m_Flags &= !DoorInfo::FLAG_KEEP_OPEN;
            info.m_KeepOpenMinAngle_Rad = info.m_HingeMinAngle_Rad;
            found = Some((ptr::from_mut(part), slot));
        })
    };
    // Merged after the walk of the door map, whose entries the merge's notifications update.
    if let Some((part, slot)) = found {
        unsafe { (*part).MergePart() };
        let vehicle = unsafe { &mut *vehicle.as_ptr() };
        unsafe { vehicle.OnFinishedClosingDoor(slot) };
    }
}

/// The angle the door at part index `part_index` of `vehicle` stands open, radians: its hinge's
/// angle above the hinge's smallest. Zero for a latched door.
///
/// # Safety
///
/// `vehicle` must be a live vehicle.
pub unsafe fn open_angle(vehicle: GamePtr<Vehicle>, part_index: u32) -> f32 {
    let vehicle = unsafe { &mut *vehicle.as_ptr() };
    let Some(pfx) = (unsafe { vehicle.m_PfxVehicle.as_mut() }) else {
        return 0.0;
    };
    let Ok(index) = i32::try_from(part_index) else {
        return 0.0;
    };
    let angle = unsafe { pfx.GetHingeAngleAboveMin(index) };
    if angle.is_finite() { angle.abs() } else { 0.0 }
}

/// The name of the door part at part index `part_index` of `vehicle`, from the vehicle's parts
/// resource; `None` for a part without one.
///
/// # Safety
///
/// `vehicle` must be a live vehicle.
pub(crate) unsafe fn part_name(vehicle: GamePtr<Vehicle>, part_index: u32) -> Option<String> {
    let vehicle = unsafe { &mut *vehicle.as_ptr() };
    let pfx = unsafe { vehicle.m_PfxVehicle.as_mut() }?;
    let part = unsafe { pfx.GetPartByIndex(part_index).as_ref() }?;
    let properties = unsafe { part.m_PartProperties.as_ref() }?;
    let name = properties.m_name.m_string;
    if name.is_null() {
        return None;
    }
    // SAFETY: the resource's NUL-terminated name, resolved when the resource was loaded.
    Some(
        unsafe { CStr::from_ptr(name.cast()) }
            .to_string_lossy()
            .into_owned(),
    )
}

/// The model of the part at part index `part_index` of `vehicle`.
///
/// # Safety
///
/// `vehicle` must be a live vehicle, on the game thread outside the physics step.
pub unsafe fn part_models(vehicle: GamePtr<Vehicle>, part_index: u32) -> ModelSet {
    let vehicle = unsafe { &mut *vehicle.as_ptr() };
    unsafe { vehicle.m_PfxVehicle.as_mut() }
        .and_then(|pfx| unsafe { pfx.GetPartByIndex(part_index).as_ref() })
        // SAFETY: the live vehicle's own part.
        .map_or(ModelSet::EMPTY, |part| unsafe { ModelSet::of_part(part) })
}

/// The most doors a vehicle's door map is walked for, against a corrupt tree.
const MAX_DOORS: usize = 64;

/// Call `f` with each door of `vehicle`, its slot, and its part, for the doors of a known slot whose
/// part has not broken off.
///
/// # Safety
///
/// `vehicle` must be a live vehicle.
unsafe fn each_door(
    vehicle: GamePtr<Vehicle>,
    mut f: impl FnMut(&mut DoorInfo, DoorSlot, &mut PartInstance),
) {
    let vehicle = unsafe { &mut *vehicle.as_ptr() };
    let head = vehicle.m_VehicleDoorController.m_DoorMapHead;
    let Some(head_ref) = (unsafe { head.as_ref() }) else {
        return;
    };
    let mut stack = vec![head_ref.m_Parent];
    let mut visited = 0;
    while let Some(node) = stack.pop() {
        if node.is_null() || node == head || visited >= MAX_DOORS {
            continue;
        }
        let node: &DoorMapNode = unsafe { &*node };
        if node.m_IsNil {
            continue;
        }
        visited += 1;
        stack.push(node.m_Left);
        stack.push(node.m_Right);
        let (begin, end) = (node.m_DoorsBegin, node.m_DoorsEnd);
        if begin.is_null() || end < begin {
            continue;
        }
        let count = (end as usize - begin as usize) / size_of::<DoorInfo>();
        for k in 0..count.min(MAX_DOORS) {
            let info = unsafe { &mut *begin.add(k) };
            if state_of(ptr::addr_of!(info.m_State)) == DoorState::DOOR_MISSING as i32 {
                continue;
            }
            let Some(slot) = slot_of(info) else {
                continue;
            };
            let Some(part) = (unsafe { info.m_PartInstance.as_mut() }) else {
                continue;
            };
            if unsafe { part.BrokeOffOrAncestorBrokeOff() } {
                continue;
            }
            f(info, slot, part);
        }
    }
}

/// One of a vehicle's parts, as it stands to a body asked about: whether the part owns the body,
/// and whether it still hangs from the vehicle.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
struct PartAttachment {
    index: u32,
    /// The part's own (world-collision) body, if it has one.
    body: Option<u32>,
    owns: bool,
    hangs: bool,
}

/// How the body asked about stands to its vehicle, given each of the vehicle's parts: the part
/// that owns it decides, and a body no part owns any more has left with its part.
fn detached(parts: impl IntoIterator<Item = PartAttachment>) -> Attachment {
    let parts: Vec<PartAttachment> = parts.into_iter().collect();
    match parts.iter().find(|part| part.owns) {
        Some(part) if part.hangs => Attachment::Hangs(part.index),
        Some(part) => Attachment::Off(OffReason::NotHanging(part.index)),
        None => Attachment::Off(OffReason::NoPartOwns(
            parts.iter().filter_map(|part| part.body).collect(),
        )),
    }
}

/// Whether two bodies, each given as its motion and flags, are one part's: they share a dynamic
/// motion. The engine makes a part's raycast body on the motion of its world-collision body, so
/// the two move as one.
fn shares_motion(a: (u32, u32), b: (u32, u32)) -> bool {
    let ((motion, flags), (other, _)) = (a, b);
    motion == other && motion != hknpBody::INVALID_MOTION_ID && flags & hknpBody::IS_DYNAMIC != 0
}

/// A door state's raw value, read without assuming the engine wrote a known one.
fn state_of(state: *const DoorState) -> i32 {
    // SAFETY: the field of a live door entry, read as the integer it is stored as.
    unsafe { state.cast::<i32>().read() }
}

/// The door's slot, read as its raw value; `None` for a value that is no known slot.
fn slot_of(info: &DoorInfo) -> Option<DoorSlot> {
    // SAFETY: the field of a live door entry, read as the integer it is stored as.
    let raw = unsafe { ptr::addr_of!(info.m_DoorSlot).cast::<i32>().read() };
    DOOR_SLOTS.into_iter().find(|s| *s as i32 == raw)
}

const DOOR_SLOTS: [DoorSlot; 13] = [
    DoorSlot::FRONT_LEFT,
    DoorSlot::FRONT_RIGHT,
    DoorSlot::REAR_LEFT,
    DoorSlot::REAR_RIGHT,
    DoorSlot::CENTER_LEFT,
    DoorSlot::CENTER_RIGHT,
    DoorSlot::TURRET_DOOR,
    DoorSlot::TRUNK,
    DoorSlot::HOOD,
    DoorSlot::REAR_DOOR,
    DoorSlot::CARGO_BAY_DOOR,
    DoorSlot::FOLDING_WING,
    DoorSlot::MISSILE_HATCH,
];

/// The part's box in the world on a vehicle at `world`.
///
/// # Safety
///
/// `part` must be a live part instance.
unsafe fn door_box(world: Mat4, part: &PartInstance) -> Option<DoorBox> {
    let model = unsafe { part.m_PartModelInstance.as_ref() }?;
    let mut min = Vector3 { data: [0.0; 3] };
    let mut max = Vector3 { data: [0.0; 3] };
    unsafe { model.GetModelSpaceBoundingBox(&mut min, &mut max) };
    DoorBox::new(
        world,
        Mat4::from(part.m_RootSpaceTransform),
        Vec3::from_array(min.data),
        Vec3::from_array(max.data),
    )
}

/// The loosened part's own body and the object that owns it.
///
/// # Safety
///
/// `part` must be a live part instance, on the game thread outside the physics step.
unsafe fn loose_body(part: &mut PartInstance) -> Option<(GamePtr<PhysicsGameObject>, u32)> {
    let body = unsafe { part.GetPfxVehiclePartIfAny().as_ref() }?.m_BodyId;
    let owner = unsafe { owner_of(body) }?;
    Some((owner, body))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn part(index: u32, body: Option<u32>, owns: bool, hangs: bool) -> PartAttachment {
        PartAttachment {
            index,
            body,
            owns,
            hangs,
        }
    }

    #[test]
    fn a_hanging_part_is_on_its_vehicle_whether_or_not_it_is_a_door() {
        // A hood loosened onto its hinge in an explosion: no door owns its body, but it hangs.
        let parts = [part(3, None, false, false), part(24, Some(7), true, true)];
        assert_eq!(detached(parts), Attachment::Hangs(24));
    }

    #[test]
    fn a_part_off_its_constraint_or_owned_by_no_part_is_detached() {
        let torn = [part(24, Some(7), true, false)];
        assert_eq!(detached(torn), Attachment::Off(OffReason::NotHanging(24)));
        // A body no part owns says which bodies the parts do own.
        let others = [part(24, Some(7), false, true), part(5, None, false, true)];
        assert_eq!(
            detached(others),
            Attachment::Off(OffReason::NoPartOwns(vec![7]))
        );
        assert_eq!(detached([]), Attachment::Off(OffReason::NoPartOwns(vec![])));
    }

    #[test]
    fn a_parts_raycast_body_is_the_parts_while_it_hangs() {
        // The ray hit the part's raycast body, a different body on the same motion: the part's
        // world-collision body is 1716 and the ray reports 1672.
        let dynamic = hknpBody::IS_DYNAMIC;
        assert!(shares_motion((40, dynamic), (40, dynamic)));
        assert!(shares_motion((40, dynamic), (40, 0)));
        assert!(!shares_motion((40, dynamic), (41, dynamic)));
        // Bodies on the world's static motion, or a freed slot's, are no part's.
        assert!(!shares_motion(
            (0, hknpBody::IS_STATIC),
            (0, hknpBody::IS_STATIC)
        ));
        assert!(!shares_motion(
            (hknpBody::INVALID_MOTION_ID, dynamic),
            (hknpBody::INVALID_MOTION_ID, dynamic)
        ));
        let hood = [part(24, Some(1716), true, true)];
        assert_eq!(detached(hood), Attachment::Hangs(24));
    }

    #[test]
    fn the_reason_a_part_is_off_reads_in_the_log() {
        assert_eq!(
            OffReason::NoPartOwns(vec![1716, 1191]).to_string(),
            "no part of the vehicle owns the body (the parts' bodies: 1716, 1191)"
        );
        assert_eq!(
            OffReason::NotHanging(24).to_string(),
            "the part 24 that owns the body no longer hangs by a constraint"
        );
    }

    #[test]
    fn a_hinge_reads_with_its_limits_and_its_open_angle() {
        let readout = HingeReadout {
            name: Some("oldmini_hood".to_owned()),
            limits: Some(HingeLimits {
                door_rad: (0.0, 1.0),
                prototype_rad: Some((-1.2, 0.0)),
            }),
            open_rad: 0.5,
        };
        assert_eq!(
            readout.to_string(),
            "door entry 0.0 to 57.3 deg, prototype -68.8 to 0.0 deg, open 28.6 deg"
        );
        let unread = HingeReadout {
            name: None,
            limits: None,
            open_rad: 0.0,
        };
        assert_eq!(unread.to_string(), "no door entry, open 0.0 deg");
    }

    #[test]
    fn every_slot_is_listed_once() {
        for (k, slot) in DOOR_SLOTS.iter().enumerate() {
            assert_eq!(*slot as i32, k as i32);
        }
    }
}
