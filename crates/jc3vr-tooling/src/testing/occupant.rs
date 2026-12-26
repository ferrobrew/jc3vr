//! Pulling an occupant out of a vehicle's seat in a visual stage, without a headset: the check that
//! a hand's yank empties the seat, that the body comes clear of the cabin, and that nothing goes on
//! driving the vehicle.
//!
//! During the settle, at the times the request names before it ends, the stage opens the seat's
//! door, seats a character on foot in the nearest vehicle when asked to
//! ([`Character::EnterVehicleInstantly`]), and takes the seat's occupant out as a hand's yank does
//! ([`take_out`]). The body is then drawn out through the door by the pull a hand holding it gives
//! ([`staged_drag`]), along a path out from the seat. What becomes of the seat, the character, and
//! the vehicle is sampled to the end and goes into the stage's result.

use std::time::Duration;

use glam::Vec3;
use jc3gi::{
    character::character::Character,
    vehicle::vehicle::{DoorSlot, Seat, Vehicle},
};
use jc3vr_body::controllers::physics::{
    bodies, characters::character_position, refs::Weak, scan, vehicles,
};
use jc3vr_core::game_ptr::GamePtr;
use jc3vr_physical::controllers::physical_hands::{
    characters::{SeatOut, StagedGrip, leaving, staged_drag, take_out},
    doors::engine as door_engine,
};
use serde::{Deserialize, Serialize};

/// The `[stage.occupant]` table of a request file, before validation.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct OccupantTable {
    /// Where to look for the vehicle.
    near: [f32; 3],
    /// How far from there the vehicle, and a character to seat in it, may be, metres.
    within_m: f32,
    /// The seat, the front ones only: "driver" or "passenger".
    seat: StagedSeat,
    /// How long before the settle ends to seat the nearest character on foot there, as soon as both
    /// are there, seconds. Without it, the nearest vehicle whose seat is taken already is used, and
    /// one with a door by that seat when `door_before_out_s` is given.
    seat_before_end_s: Option<f32>,
    /// How long before the settle ends to take the occupant out, seconds.
    out_before_end_s: f32,
    /// How long before the taking out to open the seat's door, seconds, so that it stands open by
    /// then as it does for a hand that yanks. Without it, the door is asked to open as the occupant
    /// is taken out.
    door_before_out_s: Option<f32>,
    /// How many hands draw the body out: none, one, or two.
    hands: u8,
    /// How long after the taking out the hands let go, seconds. Without it they hold on to the end.
    let_go_after_s: Option<f32>,
}

/// A checked occupant request.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct OccupantRequest {
    near: Vec3,
    within_m: f32,
    seat: StagedSeat,
    seat_before_end: Option<Duration>,
    out_before_end: Duration,
    /// When the door opens; at the taking out or before it.
    door_before_end: Duration,
    hands: u8,
    let_go_after: Option<Duration>,
}

/// Why an occupant request is invalid.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum OccupantError {
    NonFinite,
    WithinOutOfRange(f32),
    TooManyHands(u8),
    /// The times are negative, longer than the settle, or seat the character after taking them out.
    Times,
}

impl std::fmt::Display for OccupantError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NonFinite => write!(f, "occupant: a value is not finite"),
            Self::WithinOutOfRange(metres) => write!(
                f,
                "occupant: within_m {metres} is outside (0, {MAX_WITHIN_M}]"
            ),
            Self::TooManyHands(hands) => write!(f, "occupant: {hands} hands are more than two"),
            Self::Times => write!(
                f,
                "occupant: the times must be within the settle, and the seating before the taking \
                 out"
            ),
        }
    }
}

impl OccupantRequest {
    pub(crate) fn new(table: OccupantTable, settle: Duration) -> Result<Self, OccupantError> {
        let near = Vec3::from_array(table.near);
        if !near.is_finite() || !table.within_m.is_finite() {
            return Err(OccupantError::NonFinite);
        }
        if !(table.within_m > 0.0 && table.within_m <= MAX_WITHIN_M) {
            return Err(OccupantError::WithinOutOfRange(table.within_m));
        }
        if table.hands > 2 {
            return Err(OccupantError::TooManyHands(table.hands));
        }
        let within_settle = |seconds: f32| {
            Duration::try_from_secs_f32(seconds)
                .ok()
                .filter(|d| *d <= settle)
                .ok_or(OccupantError::Times)
        };
        let out_before_end = within_settle(table.out_before_end_s)?;
        let seat_before_end = table.seat_before_end_s.map(within_settle).transpose()?;
        if seat_before_end.is_some_and(|seat| seat <= out_before_end) {
            return Err(OccupantError::Times);
        }
        let door_before_end =
            within_settle(table.out_before_end_s + table.door_before_out_s.unwrap_or(0.0))?;
        if door_before_end < out_before_end
            || seat_before_end.is_some_and(|seat| seat <= door_before_end)
        {
            return Err(OccupantError::Times);
        }
        Ok(Self {
            near,
            within_m: table.within_m,
            seat: table.seat,
            seat_before_end,
            out_before_end,
            door_before_end,
            hands: table.hands,
            let_go_after: table.let_go_after_s.map(within_settle).transpose()?,
        })
    }
}

/// A front seat.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum StagedSeat {
    Driver,
    Passenger,
}

impl StagedSeat {
    pub(super) const fn seat(self) -> Seat {
        match self {
            Self::Driver => Seat::EDriverSeat,
            Self::Passenger => Seat::EPassengerSeat,
        }
    }

    const fn door(self) -> DoorSlot {
        match self {
            Self::Driver => DoorSlot::FRONT_LEFT,
            Self::Passenger => DoorSlot::FRONT_RIGHT,
        }
    }

    /// Out through the seat's door, in the vehicle's space.
    const fn outward(self) -> Vec3 {
        match self {
            Self::Driver => Vec3::NEG_X,
            Self::Passenger => Vec3::X,
        }
    }
}

/// What the stage's result says of the occupant.
#[derive(Debug, Clone, Serialize)]
pub(crate) struct OccupantReport {
    /// The hash of the vehicle's type name.
    vehicle_type: u32,
    seat: StagedSeat,
    /// Whether the stage seated the character.
    seated_by_stage: bool,
    /// What the seat made of the ragdoll.
    out: &'static str,
    hands: u8,
    /// Whether the game had removed the character by the end; the samples stop there.
    character_removed: bool,
    samples: Vec<Sample>,
}

/// The seat, the character, and the vehicle at one moment.
#[derive(Debug, Clone, Copy, Serialize)]
struct Sample {
    /// Seconds since the occupant was taken out; negative before.
    after_s: f32,
    /// Whether anyone is on the seat's node.
    seat_taken: bool,
    /// Whether the character is attached to a vehicle.
    attached: bool,
    ragdolling: bool,
    /// How far the seat's door stands open on its hinge, degrees; `None` once it has broken off, or
    /// where the vehicle has no such door.
    door_open_deg: Option<f32>,
    /// How far the character has got past the vehicle; `None` once they have left it.
    leaving: Option<leaving::Phase>,
    /// The middle of the character's ragdoll, or its root, in the vehicle's space.
    body_in_vehicle_m: [f32; 3],
    /// How fast that moves past the vehicle, metres per second, over the last sample.
    body_past_vehicle_mps: Option<f32>,
    /// Where the pull would have the body, in the vehicle's space.
    pulled_to_m: Option<[f32; 3]>,
    vehicle_position: [f32; 3],
    vehicle_speed_mps: f32,
    /// The throttle and the brake the vehicle was last given.
    throttle: f32,
    brake: f32,
}

/// The occupant's part of a running stage.
pub(crate) struct OccupantRun {
    request: OccupantRequest,
    chosen: Option<Chosen>,
    /// The game thread's last update of the run, into the settle.
    last: Duration,
    sampled: Option<Duration>,
    samples: Vec<Sample>,
}

/// The vehicle and the character the run works on.
struct Chosen {
    vehicle: GamePtr<Vehicle>,
    /// The vehicle's body, which proves it alive.
    vehicle_body: u32,
    character: GamePtr<Character>,
    /// The character's own weak reference, which proves it alive: the game may remove a body.
    character_life: Weak,
    door_opened: bool,
    out: Option<(Duration, SeatOut)>,
    grip: Option<StagedGrip>,
    /// Where the pull took hold, in the vehicle's space.
    from: Vec3,
}

impl OccupantRun {
    pub(crate) fn new(request: OccupantRequest) -> Self {
        Self {
            request,
            chosen: None,
            last: Duration::ZERO,
            sampled: None,
            samples: Vec::new(),
        }
    }

    /// Advance to `elapsed` into a settle of `settle`, or say why the occupant's part fails.
    ///
    /// # Safety
    ///
    /// The game thread, outside the physics step and the game's update.
    pub(crate) unsafe fn update(
        &mut self,
        elapsed: Duration,
        settle: Duration,
    ) -> Result<(), String> {
        let dt = elapsed.saturating_sub(self.last).as_secs_f32();
        self.last = elapsed;
        let due = |before_end: Duration| elapsed + before_end >= settle;
        let request = self.request;
        if self.chosen.is_none()
            && let Some(before_end) = request.seat_before_end
            && due(before_end)
        {
            // The spawns take a while to appear, so it tries until the door is due.
            match unsafe { self.seat() } {
                Ok(chosen) => self.chosen = Some(chosen),
                Err(_) if !due(request.door_before_end) => return Ok(()),
                Err(error) => return Err(error),
            }
        }
        if self.chosen.is_none() && due(request.door_before_end) {
            self.chosen = Some(unsafe { self.find_occupied() }?);
        }
        let Some(chosen) = self.chosen.as_mut() else {
            return Ok(());
        };
        if !unsafe { vehicles::owns_body(chosen.vehicle, chosen.vehicle_body) } {
            return if chosen.out.is_some() {
                Ok(())
            } else {
                Err("occupant: the vehicle is gone".to_owned())
            };
        }
        // Held through the update, so the character cannot go under it.
        let Some(_alive) = chosen.character_life.lock() else {
            return if chosen.out.is_some() {
                Ok(())
            } else {
                Err("occupant: the character is gone".to_owned())
            };
        };
        if !chosen.door_opened && due(request.door_before_end) {
            unsafe { chosen.open_door(request.seat) };
        }
        if chosen.out.is_none() && due(request.out_before_end) {
            unsafe { chosen.take_out(request.seat, elapsed) }?;
        }
        let mut pulled_to = None;
        if let Some((at, SeatOut::Queued)) = chosen.out
            && request.hands > 0
            && request
                .let_go_after
                .is_none_or(|after| elapsed.saturating_sub(at) < after)
        {
            pulled_to = unsafe { chosen.pull(&request, elapsed.saturating_sub(at), dt) };
        }
        if self
            .sampled
            .is_none_or(|at| elapsed.saturating_sub(at) >= SAMPLE_EVERY)
        {
            self.sampled = Some(elapsed);
            if let Some(mut sample) = unsafe { chosen.sample(request.seat, elapsed, pulled_to) } {
                sample.body_past_vehicle_mps = self.samples.last().and_then(|last| {
                    let seconds = sample.after_s - last.after_s;
                    let moved = Vec3::from_array(sample.body_in_vehicle_m)
                        .distance(Vec3::from_array(last.body_in_vehicle_m));
                    (last.after_s >= 0.0 && seconds > 0.0).then(|| moved / seconds)
                });
                self.samples.push(sample);
            }
        }
        Ok(())
    }

    /// The run's report, once the settle has ended.
    pub(crate) fn report(self) -> Option<OccupantReport> {
        let chosen = self.chosen?;
        let vehicle_type = if unsafe { vehicles::owns_body(chosen.vehicle, chosen.vehicle_body) } {
            // SAFETY: the vehicle's body proves it live.
            unsafe { vehicle(chosen.vehicle) }.m_VehicleTypeNameHash
        } else {
            0
        };
        Some(OccupantReport {
            vehicle_type,
            seat: self.request.seat,
            seated_by_stage: self.request.seat_before_end.is_some(),
            out: chosen.out.map_or("not taken out", |(_, out)| out.label()),
            hands: self.request.hands,
            character_removed: chosen.character_life.lock().is_none(),
            samples: self.samples,
        })
    }

    /// Seat the nearest character on foot in the nearest vehicle.
    unsafe fn seat(&self) -> Result<Chosen, String> {
        let near = unsafe { nearby(self.request.near, self.request.within_m) }?;
        let (vehicle_at, vehicle_body, _) = near
            .vehicles
            .first()
            .copied()
            .ok_or("occupant: no vehicle is near")?;
        let (character, _, _) = near
            .characters
            .iter()
            .copied()
            .find(|&(character, _, _)| {
                // SAFETY: the character owned a body this tick.
                !unsafe { character_at(character).IsAttachedToVehicle() }
            })
            .ok_or("occupant: no character on foot is near")?;
        // SAFETY: both owned bodies this tick, on the game thread.
        let entered = unsafe {
            (*character.as_ptr())
                .EnterVehicleInstantly(vehicle_at.as_ptr(), self.request.seat.seat())
        };
        if !entered {
            return Err("occupant: the vehicle has no such seat".to_owned());
        }
        tracing::info!("visual stage: seated a character in a vehicle");
        Ok(unsafe { Chosen::new(vehicle_at, vehicle_body, character) })
    }

    /// The nearest vehicle whose seat is taken, and who sits there.
    unsafe fn find_occupied(&self) -> Result<Chosen, String> {
        let near = unsafe { nearby(self.request.near, self.request.within_m) }?;
        near.vehicles
            .iter()
            .find_map(|&(at, body, _)| {
                // SAFETY: the vehicle owned a body this tick.
                let occupant = unsafe { vehicle(at).GetOccupant(self.request.seat.seat()) };
                let occupant = GamePtr::new(occupant)?;
                if unsafe { character_at(occupant) }.m_IsPlayer {
                    return None;
                }
                if self.request.door_before_end > self.request.out_before_end
                    && unsafe { door_open_deg(at, self.request.seat) }.is_none()
                {
                    return None;
                }
                Some(unsafe { Chosen::new(at, body, occupant) })
            })
            .ok_or_else(|| "occupant: no vehicle near has that seat taken".to_owned())
    }
}

impl Chosen {
    /// # Safety
    ///
    /// The game thread; `character` must be a live character.
    unsafe fn new(
        vehicle: GamePtr<Vehicle>,
        vehicle_body: u32,
        character: GamePtr<Character>,
    ) -> Self {
        // SAFETY: forwarded from the caller.
        let character_life = unsafe { Weak::of(&(*character.game_object().as_ptr()).m_WeakThis) };
        Self {
            vehicle,
            vehicle_body,
            character,
            character_life,
            door_opened: false,
            out: None,
            grip: None,
            from: Vec3::ZERO,
        }
    }

    /// Ask the seat's door to open and stay open.
    unsafe fn open_door(&mut self, seat: StagedSeat) {
        unsafe { (*self.vehicle.as_ptr()).OpenDoor(seat.door(), true, 5.0) };
        self.door_opened = true;
    }

    /// Take the seat's occupant out.
    unsafe fn take_out(&mut self, seat: StagedSeat, at: Duration) -> Result<(), String> {
        let occupant = unsafe { vehicle(self.vehicle).GetOccupant(seat.seat()) };
        if occupant != self.character.as_ptr() {
            return Err("occupant: the character is not in the seat".to_owned());
        }
        // SAFETY: the seat's node holds the live character, and the vehicle's body proves it live.
        let out = unsafe { take_out(self.character, self.vehicle) };
        tracing::info!(
            seat = ?seat,
            out = out.label(),
            "visual stage: took a vehicle's occupant out of the seat"
        );
        self.out = Some((at, out));
        Ok(())
    }

    /// Draw the ragdolling body out through the seat's door, `since` after the taking out, and
    /// return where the pull would have it, in the vehicle's space.
    unsafe fn pull(&mut self, request: &OccupantRequest, since: Duration, dt: f32) -> Option<Vec3> {
        let since_s = since.as_secs_f32() - PULL_AFTER_S;
        if since_s < 0.0 {
            return None;
        }
        let frame = unsafe { vehicles::vehicle_frame(self.vehicle) };
        let outward = request.seat.outward();
        let travelled = (since_s * PULL_MPS).min(PULL_M);
        let moving = if travelled < PULL_M { PULL_MPS } else { 0.0 };
        if self.grip.is_none() {
            // SAFETY: the update holds the character alive.
            let grip = unsafe { StagedGrip::take(self.character) }?;
            self.from = frame.inverse().transform_point3(grip.point());
            self.grip = Some(grip);
        }
        let target = self.from + outward * travelled;
        // SAFETY: as above.
        unsafe {
            staged_drag(
                self.character,
                self.grip.as_ref()?,
                frame.transform_point3(target),
                frame.transform_vector3(outward * moving),
                request.hands,
                dt,
            )
        };
        Some(target)
    }

    unsafe fn sample(
        &self,
        seat: StagedSeat,
        elapsed: Duration,
        pulled_to: Option<Vec3>,
    ) -> Option<Sample> {
        let ride = unsafe { vehicle(self.vehicle) };
        let character = unsafe { character_at(self.character) };
        let frame = unsafe { vehicles::vehicle_frame(self.vehicle) };
        let ragdolling = unsafe { character.IsRagdolling() };
        let middle = unsafe { StagedGrip::middle(self.character) }
            .filter(|_| ragdolling)
            .unwrap_or_else(|| character_position(character));
        let state =
            unsafe { bodies::read(self.vehicle_body, self.vehicle.physics_object()) }.ok()?;
        Some(Sample {
            after_s: self
                .out
                .map_or(-1.0, |(at, _)| elapsed.saturating_sub(at).as_secs_f32()),
            seat_taken: !unsafe { ride.GetOccupant(seat.seat()) }.is_null(),
            attached: unsafe { character.IsAttachedToVehicle() },
            ragdolling,
            door_open_deg: unsafe { door_open_deg(self.vehicle, seat) },
            leaving: leaving::phase(self.character),
            body_in_vehicle_m: frame.inverse().transform_point3(middle).to_array(),
            body_past_vehicle_mps: None,
            pulled_to_m: pulled_to.map(|p| p.to_array()),
            vehicle_position: frame.w_axis.truncate().to_array(),
            vehicle_speed_mps: state.velocities.linear.length(),
            throttle: ride.m_SteeringAcceleration,
            brake: ride.m_SteeringBrake,
        })
    }
}

/// The vehicles and the characters near a place, each with one of its bodies and how far
/// it is, the nearest first.
struct Nearby {
    vehicles: Vec<(GamePtr<Vehicle>, u32, f32)>,
    characters: Vec<(GamePtr<Character>, u32, f32)>,
}

/// # Safety
///
/// The game thread, outside the physics step.
unsafe fn nearby(near_to: Vec3, within_m: f32) -> Result<Nearby, String> {
    let mut near = Nearby {
        vehicles: Vec::new(),
        characters: Vec::new(),
    };
    let mut found = Vec::new();
    // SAFETY: forwarded from the caller.
    unsafe {
        scan::walk_dynamic(0, u32::MAX, |body, bounds| {
            let distance = bounds.distance(near_to);
            if distance <= within_m {
                found.push((body, distance));
            }
        })
    }
    .map_err(|error| format!("occupant: {error}"))?;
    for (body, distance) in found {
        // SAFETY: as above.
        let Some(owner) = (unsafe { bodies::owner_of(body) }) else {
            continue;
        };
        if let Some(vehicle) = unsafe { vehicles::vehicle_owning(body) } {
            note(&mut near.vehicles, vehicle, body, distance);
        } else if let Some(character) = unsafe { owner.downcast::<Character>() }
            && !unsafe { character_at(character) }.m_IsPlayer
        {
            note(&mut near.characters, character, body, distance);
        }
    }
    near.vehicles.sort_by(|a, b| a.2.total_cmp(&b.2));
    near.characters.sort_by(|a, b| a.2.total_cmp(&b.2));
    Ok(near)
}

/// Add `object` to `list` by its body `body`, `distance` away, unless another of its bodies did.
fn note<T>(list: &mut Vec<(GamePtr<T>, u32, f32)>, object: GamePtr<T>, body: u32, distance: f32) {
    if !list.iter().any(|&(known, _, _)| known == object) {
        list.push((object, body, distance));
    }
}

/// The vehicle nearest `to`, within `within_m` metres.
///
/// # Safety
///
/// The game thread, outside the physics step.
pub(super) unsafe fn nearest_vehicle(to: Vec3, within_m: f32) -> Result<GamePtr<Vehicle>, String> {
    // SAFETY: forwarded from the caller.
    unsafe { nearby(to, within_m) }?
        .vehicles
        .first()
        .map(|&(vehicle, _, _)| vehicle)
        .ok_or_else(|| "no vehicle is near".to_owned())
}

/// # Safety
///
/// `at` must be a live vehicle.
unsafe fn vehicle<'a>(at: GamePtr<Vehicle>) -> &'a Vehicle {
    unsafe { &*at.as_ptr() }
}

/// # Safety
///
/// `at` must be a live character.
unsafe fn character_at<'a>(at: GamePtr<Character>) -> &'a Character {
    unsafe { &*at.as_ptr() }
}

/// How far the door by `seat` stands open on its hinge, degrees; `None` once it has broken off, or
/// where the vehicle has no such door.
///
/// # Safety
///
/// `vehicle` must be a live vehicle.
unsafe fn door_open_deg(vehicle: GamePtr<Vehicle>, seat: StagedSeat) -> Option<f32> {
    // SAFETY: forwarded from the caller.
    unsafe { door_engine::doors(vehicle) }
        .into_iter()
        .find(|d| d.slot == seat.door())
        .map(|d| unsafe { door_engine::open_angle(vehicle, d.part_index) }.to_degrees())
}

/// The farthest a request may look, metres.
const MAX_WITHIN_M: f32 = 300.0;
/// How often the outcome is sampled.
const SAMPLE_EVERY: Duration = Duration::from_millis(100);
/// How long after the taking out the pull begins: a hand's regrip waits for the ragdoll as long.
const PULL_AFTER_S: f32 = 0.15;
/// How fast and how far the pull draws the body out: an arm's pull and a step back.
const PULL_MPS: f32 = 1.2;
const PULL_M: f32 = 1.8;

#[cfg(test)]
mod tests {
    use super::*;

    const SETTLE: Duration = Duration::from_secs(20);

    fn request(text: &str) -> Result<OccupantRequest, String> {
        let table: OccupantTable = toml::from_str(text).map_err(|e| e.to_string())?;
        OccupantRequest::new(table, SETTLE).map_err(|e| e.to_string())
    }

    #[test]
    fn an_occupant_request_parses() {
        let parsed = request(
            "near = [1.0, 2.0, 3.0]\nwithin_m = 30.0\nseat = 'driver'\nseat_before_end_s = 12.0\n\
             out_before_end_s = 8.0\ndoor_before_out_s = 1.5\nhands = 1\n",
        )
        .unwrap();
        assert_eq!(parsed.seat.seat() as i32, Seat::EDriverSeat as i32);
        assert_eq!(parsed.seat_before_end, Some(Duration::from_secs(12)));
        assert_eq!(parsed.out_before_end, Duration::from_secs(8));
        assert_eq!(parsed.door_before_end, Duration::from_millis(9500));
    }

    #[test]
    fn invalid_occupant_requests_are_rejected() {
        for text in [
            "near = [nan, 2.0, 3.0]\nwithin_m = 30.0\nseat = 'driver'\nout_before_end_s = 8.0\nhands = 1",
            "near = [1.0, 2.0, 3.0]\nwithin_m = 0.0\nseat = 'driver'\nout_before_end_s = 8.0\nhands = 1",
            "near = [1.0, 2.0, 3.0]\nwithin_m = 30.0\nseat = 'gunner'\nout_before_end_s = 8.0\nhands = 1",
            "near = [1.0, 2.0, 3.0]\nwithin_m = 30.0\nseat = 'driver'\nout_before_end_s = 21.0\nhands = 1",
            "near = [1.0, 2.0, 3.0]\nwithin_m = 30.0\nseat = 'driver'\nout_before_end_s = -1.0\nhands = 1",
            "near = [1.0, 2.0, 3.0]\nwithin_m = 30.0\nseat = 'driver'\nout_before_end_s = 8.0\nhands = 3",
            "near = [1.0, 2.0, 3.0]\nwithin_m = 30.0\nseat = 'driver'\nseat_before_end_s = 7.0\n\
             out_before_end_s = 8.0\nhands = 1",
            "near = [1.0, 2.0, 3.0]\nwithin_m = 30.0\nseat = 'driver'\nseat_before_end_s = 9.0\n\
             out_before_end_s = 8.0\ndoor_before_out_s = 1.5\nhands = 1",
            "near = [1.0, 2.0, 3.0]\nwithin_m = 30.0\nseat = 'driver'\nout_before_end_s = 8.0\n\
             door_before_out_s = -1.0\nhands = 1",
        ] {
            assert!(request(text).is_err(), "{text}");
        }
    }
}
