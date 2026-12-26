//! Holding a vehicle's open doors where they stand while Rico climbs in past them.
//!
//! An entry through an open doorway has the game carry Rico's capsule and then his ragdoll's bodies
//! along the clip, through whatever hangs in the way. A loose door is a body of its own and does:
//! the clip knocks it off its angle and it swings. The clip's own message then asks the door that
//! already stands open to open, and the door controller's motor turns it to its hinge's largest
//! angle.
//!
//! So from the entry's click ([`expect`]) or from the entry's start, whichever comes first, until
//! Rico is seated or the entry ends, the vehicle's side doors that stand open:
//!
//! - collide with nothing, as the door controller has a door it closes collide with nothing;
//! - are driven back to the pose they stood at on the vehicle, as a supported canopy is;
//! - are left out of the game's requests to open them ([`hook_library`]).
//!
//! A door the game closes, which the clip asks once Rico is in, is the game's again at once.

use detours_macro::detour;
use jc3gi::{
    character::character::Character,
    interaction::{GRAPH_USER_ENTERING, GRAPH_USER_IN_TRANSITION},
    physics::{PfxLayer, PhysicsGameObject},
    vehicle::vehicle::{DoorSlot, Vehicle},
};
use jc3vr_body::controllers::physics::{bodies, vehicles};
use jc3vr_core::game_ptr::GamePtr;
use parking_lot::Mutex;
use re_utilities::hook_library::HookLibrary;

use crate::controllers::physical_hands::doors::{
    engine,
    hinge::{CanopySupport, is_lid},
    slot_label,
    tuning::{DOORS, EntryHoldTuning, HingeTuning},
};

pub fn hook_library() -> HookLibrary {
    HookLibrary::new()
        .with_static_binder(&OPEN_DOOR_BINDER)
        .with_static_binder(&QUICK_OPEN_DOOR_BINDER)
}

/// Hold the open doors of `vehicle` from now on: the entry into it was just clicked. The hold ends
/// by itself when no entry follows.
///
/// # Safety
///
/// The game thread, outside the physics step; `vehicle` must be a live vehicle.
pub unsafe fn expect(vehicle: GamePtr<Vehicle>) {
    let tuning = &DOORS.get().hinge.entry;
    let asked = Phase::Asked {
        left_s: tuning.start_s,
    };
    let mut hold = HOLD.lock();
    if let Some(hold) = hold.as_mut().filter(|hold| hold.vehicle == vehicle) {
        if matches!(hold.phase, Phase::Asked { .. }) {
            hold.phase = asked;
        }
        return;
    }
    // SAFETY: forwarded from the caller; the old hold's vehicle is proven alive before it is
    // touched.
    unsafe {
        if let Some(old) = hold.take() {
            old.release("another vehicle's entry was clicked");
        }
        *hold = Hold::take(vehicle, asked, tuning);
    }
}

/// Keep the hold for a palm tick of `dt` game seconds, beginning one when Rico starts an entry and
/// ending it when he is seated, when the entry ends, and while the hands are not `active`.
///
/// # Safety
///
/// The game thread, outside the physics step.
pub(super) unsafe fn tick(dt: f32, active: bool, config: &HingeTuning, gravity_mps2: f32) {
    let mut slot = HOLD.lock();
    if !active {
        if let Some(hold) = slot.take() {
            unsafe { hold.release("the hands stood down") };
        }
        return;
    }
    let user = unsafe { local_user() };
    if let Some(hold) = slot.as_mut() {
        match hold.phase.step(user.on(hold.vehicle), dt, &config.entry) {
            Ok(phase) => hold.phase = phase,
            Err(why) => {
                if let Some(hold) = slot.take() {
                    unsafe { hold.release(why) };
                }
            }
        }
    }
    if slot.is_none()
        && let User::Entering(vehicle) = user
    {
        *slot = unsafe { Hold::take(vehicle, Phase::Entering { out_s: 0.0 }, &config.entry) };
    }
    if let Some(hold) = slot.as_mut() {
        unsafe { hold.drive(dt, config, gravity_mps2) };
    }
}

/// Whether the door at part index `part_index` of `vehicle` is held for an entry, and so not the
/// hinge's to swing or latch.
pub(super) fn holds(vehicle: GamePtr<Vehicle>, part_index: u32) -> bool {
    HOLD.lock().as_ref().is_some_and(|hold| {
        hold.vehicle == vehicle && hold.doors.iter().any(|d| d.part_index == part_index)
    })
}

/// What the local player does in an interaction graph.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
enum User {
    /// He climbs into this vehicle.
    Entering(GamePtr<Vehicle>),
    /// He moves from one place in or on this vehicle to another, as an entry in several parts has
    /// him do.
    Moving(GamePtr<Vehicle>),
    /// Neither.
    Elsewhere,
}

impl User {
    /// What he does to `vehicle`.
    fn on(self, vehicle: GamePtr<Vehicle>) -> On {
        match self {
            User::Entering(v) if v == vehicle => On::Entering,
            User::Moving(v) if v == vehicle => On::Moving,
            _ => On::Neither,
        }
    }
}

/// What the local player does to the held vehicle.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
enum On {
    Entering,
    Moving,
    Neither,
}

/// How far the entry a hold is for has come.
#[derive(Debug, Copy, Clone, PartialEq)]
enum Phase {
    /// The entry was clicked and has not begun, and may take this much longer to.
    Asked { left_s: f32 },
    /// The entry plays, or Rico has been out of it for this long.
    Entering { out_s: f32 },
}

impl Phase {
    /// The phase after a tick of `dt` seconds in which the local player does `on` to the vehicle, or
    /// why the hold ends.
    fn step(self, on: On, dt: f32, tuning: &EntryHoldTuning) -> Result<Self, &'static str> {
        let dt = if dt.is_finite() { dt.max(0.0) } else { 0.0 };
        match (self, on) {
            (_, On::Entering) | (Phase::Entering { .. }, On::Moving) => {
                Ok(Phase::Entering { out_s: 0.0 })
            }
            (Phase::Asked { left_s }, _) => {
                let left_s = left_s - dt;
                (left_s > 0.0)
                    .then_some(Phase::Asked { left_s })
                    .ok_or("no entry followed the click")
            }
            (Phase::Entering { out_s }, On::Neither) => {
                let out_s = out_s + dt;
                (out_s < tuning.settle_s)
                    .then_some(Phase::Entering { out_s })
                    .ok_or("Rico is seated, or the entry ended")
            }
        }
    }
}

/// A vehicle's open doors, held for an entry.
struct Hold {
    vehicle: GamePtr<Vehicle>,
    /// The vehicle's body, which proves it alive.
    vehicle_body: u32,
    phase: Phase,
    doors: Vec<HeldDoor>,
}

/// One held door.
struct HeldDoor {
    part_index: u32,
    slot: DoorSlot,
    /// The door's own body and its owner.
    body: (GamePtr<PhysicsGameObject>, u32),
    /// The collision layer to give the body back.
    layer: u32,
    /// The pose the door is kept at.
    support: CanopySupport,
}

impl Hold {
    /// Hold the side doors of `vehicle` that stand open at least the tuning's
    /// `hinge.entry.min_open_deg` with no motor turning them. `None` when there are none.
    ///
    /// # Safety
    ///
    /// The game thread, outside the physics step; `vehicle` must be a live vehicle.
    unsafe fn take(
        vehicle: GamePtr<Vehicle>,
        phase: Phase,
        tuning: &EntryHoldTuning,
    ) -> Option<Self> {
        let vehicle_body = unsafe { vehicles::vehicle_body(vehicle) }?;
        let doors: Vec<HeldDoor> = unsafe { engine::doors(vehicle) }
            .into_iter()
            .filter(|door| !door.latched && !is_lid(door.slot, door.part_hash))
            .filter_map(|door| {
                let hinge = unsafe { engine::hinge(vehicle, door.part_index) }?;
                let open_deg = unsafe { engine::open_angle(vehicle, door.part_index) }.to_degrees();
                if !hinge.resting_open || open_deg < tuning.min_open_deg {
                    return None;
                }
                let layer = unsafe {
                    engine::set_layer(vehicle, door.part_index, PfxLayer::NO_COLLISION as u32)
                }?;
                tracing::info!(
                    target: "controllers",
                    slot = slot_label(door.slot),
                    part = door.part_index,
                    open_deg,
                    "physical hands: doors: an open door is held where it stands for an entry"
                );
                Some(HeldDoor {
                    part_index: door.part_index,
                    slot: door.slot,
                    body: hinge.body?,
                    layer,
                    support: CanopySupport::Supported { pose: None },
                })
            })
            .collect();
        (!doors.is_empty()).then_some(Self {
            vehicle,
            vehicle_body,
            phase,
            doors,
        })
    }

    /// Drive every held door back to its pose, and let go of the ones the game turns.
    ///
    /// # Safety
    ///
    /// The game thread, outside the physics step.
    unsafe fn drive(&mut self, dt: f32, config: &HingeTuning, gravity_mps2: f32) {
        let vehicle = self.vehicle;
        if !unsafe { vehicles::owns_body(vehicle, self.vehicle_body) } {
            // The vehicle and its doors' wrappers went together.
            self.doors.clear();
            return;
        }
        let chassis = unsafe { bodies::read(self.vehicle_body, vehicle.physics_object()) }.ok();
        self.doors.retain_mut(|door| {
            let resting = unsafe { engine::hinge(vehicle, door.part_index) }
                .is_some_and(|hinge| hinge.resting_open && hinge.body == Some(door.body));
            if !resting {
                unsafe { door.release(vehicle, "the game turns it, or it came off") };
                return false;
            }
            let (owner, body) = door.body;
            let state = unsafe { bodies::read(body, owner) }.ok();
            if let Some(velocities) = door.support.velocities(
                state.as_ref(),
                chassis.as_ref(),
                dt,
                gravity_mps2,
                &config.canopy,
            ) && let Err(error) = unsafe { bodies::drive(body, owner, velocities) }
            {
                tracing::debug!(
                    target: "controllers",
                    slot = slot_label(door.slot),
                    body,
                    %error,
                    "physical hands: doors: a door held for an entry could not be driven"
                );
            }
            true
        });
    }

    /// Let every door go.
    ///
    /// # Safety
    ///
    /// The game thread, outside the physics step.
    unsafe fn release(self, why: &'static str) {
        if !unsafe { vehicles::owns_body(self.vehicle, self.vehicle_body) } {
            return;
        }
        for door in &self.doors {
            unsafe { door.release(self.vehicle, why) };
        }
    }
}

impl HeldDoor {
    /// Give the door its collision back, on its own body: a door that latched or was spawned again
    /// has the collision its part was made with.
    ///
    /// # Safety
    ///
    /// The game thread, outside the physics step; `vehicle` must be a live vehicle.
    unsafe fn release(&self, vehicle: GamePtr<Vehicle>, why: &'static str) {
        let open_deg = unsafe { engine::open_angle(vehicle, self.part_index) }.to_degrees();
        let (owner, body) = self.body;
        if unsafe { bodies::owner_of(body) } == Some(owner) {
            unsafe { engine::set_layer(vehicle, self.part_index, self.layer) };
        }
        tracing::info!(
            target: "controllers",
            slot = slot_label(self.slot),
            part = self.part_index,
            open_deg,
            why,
            "physical hands: doors: a door held for an entry was let go"
        );
    }
}

/// The vehicle the local player is entering, if he is.
static HOLD: Mutex<Option<Hold>> = Mutex::new(None);

/// What the local player does in an interaction graph now.
///
/// # Safety
///
/// The game thread, outside the physics step.
unsafe fn local_user() -> User {
    let Some(character) = (unsafe { Character::GetLocalPlayerCharacter().as_ref() }) else {
        return User::Elsewhere;
    };
    let as_user = match character.m_InteractionUserProxy.m_GraphUserState {
        GRAPH_USER_ENTERING => User::Entering,
        GRAPH_USER_IN_TRANSITION => User::Moving,
        _ => return User::Elsewhere,
    };
    GamePtr::new(unsafe { character.GetVehiclePtr() }).map_or(User::Elsewhere, as_user)
}

/// Whether the game's request to open the doors of `slot` of `vehicle` is dropped: Rico is climbing
/// into that vehicle, and a door of the slot already stands open enough to be held.
///
/// # Safety
///
/// `vehicle` is the live vehicle of the request, on the thread making it.
unsafe fn drops_opening(vehicle: *mut Vehicle, slot: i32) -> bool {
    let Some(vehicle) = GamePtr::new(vehicle) else {
        return false;
    };
    if unsafe { local_user() }.on(vehicle) == On::Neither {
        return false;
    }
    let min_open_deg = DOORS.get().hinge.entry.min_open_deg;
    let open = unsafe { engine::doors(vehicle) }
        .into_iter()
        .filter(|door| door.slot as i32 == slot && !door.latched)
        .find(|door| {
            unsafe { engine::open_angle(vehicle, door.part_index) }.to_degrees() >= min_open_deg
                && unsafe { engine::hinge(vehicle, door.part_index) }
                    .is_some_and(|hinge| hinge.resting_open)
        });
    if let Some(door) = open {
        tracing::info!(
            target: "controllers",
            slot = slot_label(door.slot),
            part = door.part_index,
            "physical hands: doors: the entry asked to open a door that stands open; it stays"
        );
    }
    open.is_some()
}

#[detour(address = jc3gi::vehicle::vehicle::Vehicle::OpenDoor_ADDRESS)]
fn open_door(vehicle: *mut Vehicle, slot: i32, keep_open: bool, keep_open_angle_deg: f32) {
    // SAFETY: the caller passes its live vehicle.
    if unsafe { drops_opening(vehicle, slot) } {
        return;
    }
    OPEN_DOOR
        .get()
        .unwrap()
        .call(vehicle, slot, keep_open, keep_open_angle_deg);
}

#[detour(address = jc3gi::vehicle::vehicle::Vehicle::QuickOpenDoor_ADDRESS)]
fn quick_open_door(vehicle: *mut Vehicle, slot: i32, keep_open: bool, keep_open_angle_deg: f32) {
    // SAFETY: the caller passes its live vehicle.
    if unsafe { drops_opening(vehicle, slot) } {
        return;
    }
    QUICK_OPEN_DOOR
        .get()
        .unwrap()
        .call(vehicle, slot, keep_open, keep_open_angle_deg);
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f32 = 1.0 / 30.0;

    fn tuning() -> &'static EntryHoldTuning {
        &DOORS.get().hinge.entry
    }

    /// Step `phase` through `on` for `seconds`.
    fn run(mut phase: Phase, on: On, seconds: f32) -> Result<Phase, &'static str> {
        for _ in 0..(seconds / DT).round() as u32 {
            phase = phase.step(on, DT, tuning())?;
        }
        Ok(phase)
    }

    #[test]
    fn a_click_no_entry_follows_holds_for_a_moment_only() {
        let asked = Phase::Asked {
            left_s: tuning().start_s,
        };
        assert!(run(asked, On::Neither, tuning().start_s * 0.5).is_ok());
        assert!(run(asked, On::Neither, tuning().start_s * 1.5).is_err());
        // Shuffling across the seats is no entry.
        assert!(run(asked, On::Moving, tuning().start_s * 1.5).is_err());
    }

    #[test]
    fn an_entry_is_held_through_its_parts_and_let_go_once_he_sits() {
        let asked = Phase::Asked {
            left_s: tuning().start_s,
        };
        // However long the clip is.
        let entering = run(asked, On::Entering, 5.0).unwrap();
        // Between the entry's parts the game leaves the graph's states for a tick.
        let between = entering.step(On::Neither, DT, tuning()).unwrap();
        let moving = run(between, On::Moving, 2.0).unwrap();
        assert_eq!(moving, Phase::Entering { out_s: 0.0 });
        assert!(run(moving, On::Neither, tuning().settle_s + 2.0 * DT).is_err());
    }

    #[test]
    fn an_entry_into_another_vehicle_is_not_this_ones() {
        let this = GamePtr::new(64 as *const _).unwrap();
        let other = GamePtr::new(128 as *const _).unwrap();
        assert_eq!(User::Entering(this).on(this), On::Entering);
        assert_eq!(User::Entering(other).on(this), On::Neither);
        assert_eq!(User::Moving(other).on(this), On::Neither);
        assert_eq!(User::Elsewhere.on(this), On::Neither);
    }
}
