//! Walking into an open doorway enters the vehicle.
//!
//! The game picks a vehicle's entry through the entry conditions of its interaction graph, and the
//! entries that play a door-opening clip ask that the slot's door exists and is closed
//! ([`EntryVehicleDoorIsClosedCondition::EvaluateEntry`](jc3gi::vehicle::vehicle::EntryVehicleDoorIsClosedCondition::EvaluateEntry)).
//! With the door open or gone, the game takes the slot's entry without a door, and Rico climbs
//! straight in (`docs/engine/gameplay/vehicle-doors.md`, "Entering through a doorway"). What a
//! player in the headset lacks is a way in without the entry's button: here, a player on foot who
//! stands in an open front door's doorway, against the vehicle's side, looks in, and pushes the
//! stick in for the tuning's `doorway.dwell_s` clicks the entry's action, and again every
//! `doorway.retry_s` while the push goes on ([`geometry`]). Whether Rico got in is read from his own
//! body, not from the click.
//!
//! The door must stand open far enough, with no hand on a door of the vehicle and no climb
//! ([`Gates`]). Walking in never puts anyone out: a doorway to a taken seat refuses, and so does the
//! passenger's while someone drives, since the game's entry there puts the driver out and moves Rico
//! over. The entry's button still does both.
//!
//! Only the front doors are doorways ([`seat_of`]): the player's animation graph has an entry onto
//! the driver's node and one onto the front passenger's, and none onto a rear or centre seat, so a
//! press at a rear door climbs in at the front or not at all.
//!
//! A doorway is where its door sat latched. While a front door of a vehicle near Rico is latched,
//! its box is kept in the vehicle's own space; once the door hangs open on its hinge or breaks off,
//! that box is the doorway. A door never seen latched, opened before Rico came near, has no
//! doorway. The vehicles near Rico are found by walking a slice of the world's dynamic bodies each
//! tick ([`scan::walk_dynamic`]) and kept while their body stays near him, at most the tuning's
//! `doorway.max_vehicles` of them. The doors are read through the hands' door reads
//! ([`engine::doors`]).
//!
//! Everything runs on the input tick, on the game thread outside the physics step.

mod geometry;

use std::num::NonZeroUsize;

use glam::{Mat4, Vec3};
use jc3gi::{
    character::character::Character,
    input::input_action_map::Action,
    vehicle::vehicle::{DoorSlot, Seat, Vehicle},
};
use jc3vr_body::controllers::{
    hands::ActiveHands,
    intent::{
        controls::Controls,
        hold::{Desired, MapKind, Target, Want},
    },
    mode::{Mode, OnFootVariant},
    physics::{local_player::LocalPlayer, scan, vehicles, world::World},
};
use jc3vr_core::game_tick::GameTick;
use jc3vr_physical::controllers::physical_hands::{
    climb, doors,
    doors::{engine, slot_label},
    pickup,
};
use jc3vr_view::controllers::cockpit::CockpitTransform;
use parking_lot::Mutex;

use crate::vehicles::{
    config::VehicleSettings,
    doorway::geometry::{Approach, Doorway, Gates, Refusal, Stance, Walk, walks_in},
    tuning::{DoorwayTuning, VEHICLES},
};

/// One input tick of the doorway entry: find the open doorways near Rico, and click the game's
/// entry while he walks into one. `dt` is the tick's step, seconds.
pub(crate) fn tick(
    game: &GameTick<'_>,
    mode: Mode,
    active: &ActiveHands,
    controls: &Controls,
    config: &VehicleSettings,
    dt: f32,
    desired: &mut Vec<Desired>,
) {
    let mut state = STATE.lock();
    let player = LocalPlayer::get(game);
    if let Some(player) = &player {
        // SAFETY: the live local player, on the game thread.
        state.note_entry(unsafe { vehicle_of(player.character()) });
    }
    let on = config.vehicles.doorway_entry.enabled && mode == Mode::OnFoot(OnFootVariant::Ground);
    let Some(position) = on
        .then_some(player)
        .flatten()
        .map(|player| player.position())
        .filter(|p| p.is_finite())
    else {
        state.leave();
        return;
    };
    let tuning = &VEHICLES.get().doorway;
    let xf = CockpitTransform::current(active.head.position, active.world_scale);
    let facing = xf.direction_to_world(active.head.orientation * Vec3::NEG_Z);
    let push = geometry::stick_push(facing, controls.off().stick);
    // SAFETY: the input tick runs on the game thread outside the physics step.
    let found = unsafe {
        state.discover(position, tuning);
        state.nearest(position, facing, push, tuning)
    };
    let Some(found) = found else {
        state.leave();
        return;
    };
    if state
        .visit
        .is_none_or(|visit| visit.vehicle != found.vehicle || visit.slot != found.slot)
    {
        state.leave();
        state.visit = Some(Visit {
            vehicle: found.vehicle,
            slot: found.slot,
            type_hash: found.type_hash,
            refusal: None,
            asks: 0,
        });
    }
    // SAFETY: as above; the vehicle was found live this tick.
    let gates = unsafe { found.gates() };
    let walking = gates
        .check(tuning)
        .and_then(|()| walks_in(&found.stance, tuning));
    let ask = state.walk.step(walking.is_ok(), dt, tuning);
    let asks = state.visit.as_mut().map_or(0, |visit| {
        visit.refusal = walking.err().or(visit.refusal);
        visit.asks += u32::from(ask);
        visit.asks
    });
    drop(state);
    if ask {
        // The clip carries Rico through the door, which must not swing on him.
        // SAFETY: as above.
        unsafe { doors::hold_for_entry(found.vehicle) };
        desired.push(Desired {
            target: Target {
                map: MapKind::Player,
                action: Action::ENTER_VEHICLE,
            },
            want: Want::Click,
        });
        let s = found.stance;
        tracing::info!(
            target: "controllers",
            vehicle_type = format_args!("{:#010x}", found.type_hash),
            slot = slot_label(found.slot),
            asks,
            open_deg = gates.open_deg,
            outside_m = format_args!("{:.2}", s.outside_m),
            along_m = format_args!("{:.2}", s.along_m),
            facing_deg = format_args!("{:.0}", s.facing_deg),
            push_deg = format_args!("{:.0}", s.push_deg),
            push = format_args!("{:.2}", s.push),
            "vehicles: walking into an open doorway: asking the game to enter"
        );
    }
}

/// The open doorway Rico stands in, the nearest to its face when he stands in more than one.
#[derive(Debug, Copy, Clone, PartialEq)]
struct Found {
    vehicle: NonZeroUsize,
    slot: DoorSlot,
    part_index: u32,
    seat: DoorwaySeat,
    type_hash: u32,
    stance: Stance,
}

impl Found {
    /// What besides Rico's stance keeps the doorway from being walked into now.
    ///
    /// # Safety
    ///
    /// The game thread, outside the physics step; the vehicle must be live.
    unsafe fn gates(&self) -> Gates {
        let vehicle = unsafe { &*(self.vehicle.get() as *const Vehicle) };
        let hinge = unsafe { engine::hinge(self.vehicle, self.part_index) };
        let occupied = |seat| !unsafe { vehicle.GetOccupant(seat) }.is_null();
        Gates {
            open_deg: hinge
                .map(|_| unsafe { engine::open_angle(self.vehicle, self.part_index) }.to_degrees()),
            range_deg: hinge.map_or(0.0, |hinge| hinge.range_rad.to_degrees()),
            hand_on_door: unsafe { pickup::holds_door_of(self.vehicle) },
            climbing: climb::climbing(),
            seat_taken: occupied(self.seat.seat()),
            driver_seated: occupied(Seat::EDriverSeat),
        }
    }
}

/// A seat a doorway leads the player to.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
enum DoorwaySeat {
    Driver,
    Passenger,
}

impl DoorwaySeat {
    const fn seat(self) -> Seat {
        match self {
            DoorwaySeat::Driver => Seat::EDriverSeat,
            DoorwaySeat::Passenger => Seat::EPassengerSeat,
        }
    }
}

/// A vehicle near Rico, by its body.
#[derive(Debug, Copy, Clone, PartialEq)]
struct Tracked {
    body: u32,
    /// Half the diagonal of its body's box when it was found, metres: how far its origin may be
    /// from its farthest corner.
    reach_m: f32,
}

/// A front door's box as it sat latched, in its vehicle's space.
#[derive(Debug, Copy, Clone, PartialEq)]
struct Closed {
    vehicle: usize,
    body: u32,
    part_index: u32,
    slot: DoorSlot,
    seat: DoorwaySeat,
    to_vehicle: Mat4,
    min: Vec3,
    max: Vec3,
}

/// One stay in a doorway, for its log line.
#[derive(Debug, Copy, Clone, PartialEq)]
struct Visit {
    vehicle: NonZeroUsize,
    slot: DoorSlot,
    type_hash: u32,
    /// The last reason Rico did not walk in.
    refusal: Option<Refusal>,
    /// How often the entry was asked for.
    asks: u32,
}

struct State {
    /// The physics world the walk's cursor and the vehicles belong to.
    world: usize,
    /// The body slot the next walk starts at.
    next: u32,
    tracked: Vec<Tracked>,
    closed: Vec<Closed>,
    walk: Walk,
    visit: Option<Visit>,
}

impl State {
    /// Note the vehicle Rico is on or getting into, `in_vehicle`: a visit that asked for that one is
    /// over, and the walk got him in.
    fn note_entry(&mut self, in_vehicle: Option<NonZeroUsize>) {
        let Some(visit) = self
            .visit
            .filter(|visit| visit.asks > 0 && in_vehicle == Some(visit.vehicle))
        else {
            return;
        };
        self.visit = None;
        self.walk = Walk::default();
        tracing::info!(
            target: "controllers",
            vehicle_type = format_args!("{:#010x}", visit.type_hash),
            slot = slot_label(visit.slot),
            asks = visit.asks,
            "vehicles: Rico climbs in through the open doorway"
        );
    }

    /// Leave any doorway: the walk starts over, and a visit that did not get Rico in is logged with
    /// why.
    fn leave(&mut self) {
        self.walk = Walk::default();
        let Some(visit) = self.visit.take() else {
            return;
        };
        tracing::info!(
            target: "controllers",
            vehicle_type = format_args!("{:#010x}", visit.type_hash),
            slot = slot_label(visit.slot),
            asks = visit.asks,
            why = if visit.asks > 0 {
                "the game did not take the entry"
            } else {
                visit.refusal.map_or("it was left at once", Refusal::label)
            },
            "vehicles: left an open doorway without entering"
        );
    }

    /// Walk the next slice of the world's dynamic bodies for vehicles near `position`.
    ///
    /// # Safety
    ///
    /// The game thread, outside the physics step.
    unsafe fn discover(&mut self, position: Vec3, tuning: &DoorwayTuning) {
        let Ok(world) = (unsafe { World::require() }) else {
            return;
        };
        let id = std::ptr::from_ref(world.world()) as usize;
        if self.world != id {
            self.world = id;
            self.next = 0;
            self.tracked.clear();
            self.closed.clear();
        }
        let tracked = &mut self.tracked;
        let result = unsafe {
            scan::walk_dynamic(self.next, tuning.walk_budget, |body, bounds| {
                if tracked.len() < tuning.max_vehicles
                    && bounds.distance(position) <= tuning.discovery_m
                    && !tracked.iter().any(|t| t.body == body)
                    && vehicles::vehicle_owning(body).is_some()
                {
                    tracked.push(Tracked {
                        body,
                        reach_m: (bounds.max - bounds.min).length() * 0.5,
                    });
                }
            })
        };
        if let Ok(slice) = result {
            self.next = slice.next;
        }
    }

    /// Keep the vehicles still near `position` and their latched front doors' boxes, and return the
    /// open doorway Rico stands in, looking along `facing` and pushed along `push`, world space.
    ///
    /// # Safety
    ///
    /// The game thread, outside the physics step.
    unsafe fn nearest(
        &mut self,
        position: Vec3,
        facing: Vec3,
        push: Vec3,
        tuning: &DoorwayTuning,
    ) -> Option<Found> {
        let mut live = Vec::with_capacity(self.tracked.len());
        self.tracked.retain(|t| {
            let Some(vehicle) = (unsafe { vehicles::vehicle_owning(t.body) }) else {
                return false;
            };
            let frame = unsafe { vehicles::vehicle_frame(vehicle) };
            let near = frame.w_axis.truncate().distance(position) <= t.reach_m + tuning.discovery_m;
            if near && frame.is_finite() {
                live.push((vehicle, t.body, frame));
            }
            near
        });
        self.closed.retain(|c| {
            live.iter()
                .any(|&(vehicle, body, _)| c.vehicle == vehicle.get() && c.body == body)
        });
        let mut found: Option<Found> = None;
        for (vehicle, body, frame) in live {
            let to_vehicle = frame.inverse();
            let doors = unsafe { engine::doors(vehicle) };
            let key = |part_index: u32| {
                move |c: &Closed| {
                    c.vehicle == vehicle.get() && c.body == body && c.part_index == part_index
                }
            };
            for (door, seat) in doors.iter().filter_map(|d| Some((d, seat_of(d.slot)?))) {
                let recorded = self.closed.iter().position(key(door.part_index));
                match (door.latched, door.door_box) {
                    (true, Some(latched)) => {
                        let closed = Closed {
                            vehicle: vehicle.get(),
                            body,
                            part_index: door.part_index,
                            slot: door.slot,
                            seat,
                            to_vehicle: to_vehicle * latched.to_world,
                            min: latched.min,
                            max: latched.max,
                        };
                        match recorded {
                            Some(i) => self.closed[i] = closed,
                            None => self.closed.push(closed),
                        }
                    }
                    (true, None) => {
                        if let Some(i) = recorded {
                            self.closed.swap_remove(i);
                        }
                    }
                    (false, _) => {}
                }
            }
            // A recorded door that hangs open, or has broken off and is no longer listed.
            let open = self.closed.iter().filter(|c| {
                c.vehicle == vehicle.get()
                    && c.body == body
                    && !doors
                        .iter()
                        .any(|d| d.part_index == c.part_index && d.latched)
            });
            let approach = Approach {
                position: to_vehicle.transform_point3(position),
                facing: to_vehicle.transform_vector3(facing),
                push: to_vehicle.transform_vector3(push),
            };
            for closed in open {
                let Some(doorway) =
                    Doorway::of_closed_box(closed.to_vehicle, closed.min, closed.max)
                else {
                    continue;
                };
                let stance = doorway.stance(&approach);
                if !doorway.holds(&stance, tuning)
                    || found.is_some_and(|f| f.stance.outside_m.abs() <= stance.outside_m.abs())
                {
                    continue;
                }
                found = Some(Found {
                    vehicle,
                    slot: closed.slot,
                    part_index: closed.part_index,
                    seat: closed.seat,
                    type_hash: unsafe { type_hash(vehicle) },
                    stance,
                });
            }
        }
        found
    }
}

/// The seat the player's own entry through the door at `slot` leads to; `None` for a slot his
/// animation graph has no entry for.
const fn seat_of(slot: DoorSlot) -> Option<DoorwaySeat> {
    match slot {
        DoorSlot::FRONT_LEFT => Some(DoorwaySeat::Driver),
        DoorSlot::FRONT_RIGHT => Some(DoorwaySeat::Passenger),
        _ => None,
    }
}

/// The vehicle `character` is on or getting into, by its interaction graph.
///
/// # Safety
///
/// `character` must be a live character, on the game thread.
unsafe fn vehicle_of(character: &Character) -> Option<NonZeroUsize> {
    if !unsafe { character.IsAttachedToVehicle() } {
        return None;
    }
    NonZeroUsize::new(unsafe { character.GetVehiclePtr() } as usize)
}

/// The hash of the vehicle's type name ([`Vehicle::m_VehicleTypeNameHash`]), for the log.
///
/// # Safety
///
/// `vehicle` must be a live vehicle.
unsafe fn type_hash(vehicle: NonZeroUsize) -> u32 {
    unsafe { (*(vehicle.get() as *const Vehicle)).m_VehicleTypeNameHash }
}

static STATE: Mutex<State> = Mutex::new(State {
    world: 0,
    next: 0,
    tracked: Vec::new(),
    closed: Vec::new(),
    walk: Walk::new(),
    visit: None,
});

#[cfg(test)]
mod tests {
    use glam::Vec2;

    use super::*;

    #[test]
    fn a_doorway_leads_where_the_players_own_entry_does() {
        assert_eq!(seat_of(DoorSlot::FRONT_LEFT), Some(DoorwaySeat::Driver));
        assert_eq!(seat_of(DoorSlot::FRONT_RIGHT), Some(DoorwaySeat::Passenger));
        for slot in [
            DoorSlot::REAR_LEFT,
            DoorSlot::REAR_RIGHT,
            DoorSlot::CENTER_LEFT,
            DoorSlot::CENTER_RIGHT,
            DoorSlot::HOOD,
            DoorSlot::TRUNK,
            DoorSlot::FOLDING_WING,
        ] {
            assert_eq!(seat_of(slot), None, "{slot:?}");
        }
    }

    #[test]
    fn the_stick_pushes_along_the_view() {
        let push = geometry::stick_push(Vec3::new(0.0, -0.5, -1.0), Vec2::new(1.0, 0.0));
        assert!((push - Vec3::X).length() < 1e-5, "{push}");
        let push = geometry::stick_push(Vec3::X, Vec2::new(0.0, 0.5));
        assert!((push - Vec3::X * 0.5).length() < 1e-5, "{push}");
    }
}
