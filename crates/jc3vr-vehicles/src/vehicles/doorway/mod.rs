//! Walking into an open doorway enters the vehicle.
//!
//! The game picks a vehicle's entry through the entry conditions of its interaction graph, and the
//! entries that play a door-opening clip ask that the slot's door exists and is closed
//! ([`EntryVehicleDoorIsClosedCondition::EvaluateEntry`](jc3gi::vehicle::vehicle::EntryVehicleDoorIsClosedCondition::EvaluateEntry)).
//! With the door open or gone, the game takes the slot's entry without a door, and Rico climbs
//! straight in (`docs/engine/gameplay/vehicle-doors.md`, "Entering through a doorway"). What a
//! player in the headset lacks is a way in without the entry's button: here, a player on foot who
//! stands in an open side door's doorway, looks in, and pushes the stick in for the tuning's
//! `doorway.dwell_s` clicks the entry's action, once per visit to the doorway ([`geometry`]).
//!
//! A doorway is where its door sat latched. While a side door of a vehicle near Rico is latched,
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
    input::input_action_map::Action,
    vehicle::vehicle::{DoorSlot, Vehicle},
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
use jc3vr_physical::controllers::physical_hands::doors::{engine, slot_label};
use jc3vr_view::controllers::cockpit::CockpitTransform;
use parking_lot::Mutex;

use crate::vehicles::{
    config::VehicleSettings,
    doorway::geometry::{Approach, Doorway, Dwell, Refusal, Stance, walks_in},
    tuning::{DoorwayTuning, VEHICLES},
};

/// One input tick of the doorway entry: find the open doorways near Rico, and click the game's
/// entry once he has walked into one for the dwell. `dt` is the tick's step, seconds.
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
    let on = config.vehicles.doorway_entry.enabled && mode == Mode::OnFoot(OnFootVariant::Ground);
    let Some(position) = on
        .then(|| LocalPlayer::get(game))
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
    let walking = found.map(|f| walks_in(&f.stance, tuning));
    let ask = state
        .dwell
        .step(found.is_some(), walking == Some(Ok(())), dt, tuning.dwell_s);
    let Some(found) = found else {
        state.leave();
        return;
    };
    let visit = match state.visit {
        Some(visit) if visit.vehicle == found.vehicle && visit.slot == found.slot => visit,
        _ => {
            state.leave();
            Visit {
                vehicle: found.vehicle,
                slot: found.slot,
                type_hash: found.type_hash,
                refusal: None,
                entered: false,
            }
        }
    };
    state.visit = Some(Visit {
        refusal: walking.and_then(Result::err).or(visit.refusal),
        entered: visit.entered || ask,
        ..visit
    });
    drop(state);
    if ask {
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
            outside_m = format_args!("{:.2}", s.outside_m),
            along_m = format_args!("{:.2}", s.along_m),
            facing_deg = format_args!("{:.0}", s.facing_deg),
            push_deg = format_args!("{:.0}", s.push_deg),
            push = format_args!("{:.2}", s.push),
            "vehicles: walked into an open doorway: entering the vehicle"
        );
    }
}

/// The open doorway Rico stands in, the nearest to its face when he stands in more than one.
#[derive(Debug, Copy, Clone, PartialEq)]
struct Found {
    vehicle: usize,
    slot: DoorSlot,
    type_hash: u32,
    stance: Stance,
}

/// A vehicle near Rico, by its body.
#[derive(Debug, Copy, Clone, PartialEq)]
struct Tracked {
    body: u32,
    /// Half the diagonal of its body's box when it was found, metres: how far its origin may be
    /// from its farthest corner.
    reach_m: f32,
}

/// A side door's box as it sat latched, in its vehicle's space.
#[derive(Debug, Copy, Clone, PartialEq)]
struct Closed {
    vehicle: usize,
    body: u32,
    part_index: u32,
    slot: DoorSlot,
    to_vehicle: Mat4,
    min: Vec3,
    max: Vec3,
}

/// One stay in a doorway, for its log line.
#[derive(Debug, Copy, Clone, PartialEq)]
struct Visit {
    vehicle: usize,
    slot: DoorSlot,
    type_hash: u32,
    /// The last reason Rico did not walk in.
    refusal: Option<Refusal>,
    /// Whether the entry was clicked.
    entered: bool,
}

struct State {
    /// The physics world the walk's cursor and the vehicles belong to.
    world: usize,
    /// The body slot the next walk starts at.
    next: u32,
    tracked: Vec<Tracked>,
    closed: Vec<Closed>,
    dwell: Dwell,
    visit: Option<Visit>,
}

impl State {
    /// Leave any doorway: the dwell starts over, and a visit that did not enter is logged with
    /// why.
    fn leave(&mut self) {
        self.dwell = Dwell::default();
        let Some(visit) = self.visit.take() else {
            return;
        };
        if !visit.entered {
            tracing::info!(
                target: "controllers",
                vehicle_type = format_args!("{:#010x}", visit.type_hash),
                slot = slot_label(visit.slot),
                why = visit.refusal.map_or("it was left at once", Refusal::label),
                "vehicles: stood in an open doorway without entering"
            );
        }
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

    /// Keep the vehicles still near `position` and their latched side doors' boxes, and return the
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
            for door in doors.iter().filter(|d| is_side(d.slot)) {
                let recorded = self.closed.iter().position(key(door.part_index));
                match (door.latched, door.door_box) {
                    (true, Some(latched)) => {
                        let closed = Closed {
                            vehicle: vehicle.get(),
                            body,
                            part_index: door.part_index,
                            slot: door.slot,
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
                    vehicle: vehicle.get(),
                    slot: closed.slot,
                    type_hash: unsafe { type_hash(vehicle) },
                    stance,
                });
            }
        }
        found
    }
}

/// Whether `slot` is a door in a vehicle's side, which a character walks through.
fn is_side(slot: DoorSlot) -> bool {
    matches!(
        slot,
        DoorSlot::FRONT_LEFT
            | DoorSlot::FRONT_RIGHT
            | DoorSlot::REAR_LEFT
            | DoorSlot::REAR_RIGHT
            | DoorSlot::CENTER_LEFT
            | DoorSlot::CENTER_RIGHT
    )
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
    dwell: Dwell::new(),
    visit: None,
});

#[cfg(test)]
mod tests {
    use glam::Vec2;

    use super::*;

    #[test]
    fn only_the_side_doors_are_doorways() {
        assert!(is_side(DoorSlot::FRONT_RIGHT));
        assert!(is_side(DoorSlot::CENTER_LEFT));
        assert!(!is_side(DoorSlot::HOOD));
        assert!(!is_side(DoorSlot::TRUNK));
        assert!(!is_side(DoorSlot::FOLDING_WING));
    }

    #[test]
    fn the_stick_pushes_along_the_view() {
        let push = geometry::stick_push(Vec3::new(0.0, -0.5, -1.0), Vec2::new(1.0, 0.0));
        assert!((push - Vec3::X).length() < 1e-5, "{push}");
        let push = geometry::stick_push(Vec3::X, Vec2::new(0.0, 0.5));
        assert!((push - Vec3::X * 0.5).length() < 1e-5, "{push}");
    }
}
