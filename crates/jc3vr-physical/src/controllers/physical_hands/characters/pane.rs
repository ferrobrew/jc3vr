//! Reaching a vehicle's occupant through one of its windows the glass brought down
//! ([`crate::controllers::glass`]). The glass has no collision with the hands, so the hand's way in
//! is judged by casting along it: from the player's eyes to the palm, which a hand reached in
//! through the opening crosses, and on from the palm to the point it reaches on the occupant, which
//! a hand still outside crosses. Where no part of the vehicle crosses that way at all, the cabin is
//! open there ([`open_to`]).

use glam::Vec3;
use jc3gi::vehicle::vehicle::Vehicle;
use jc3vr_body::controllers::{aim::raycast::CastOptions, physics::vehicles};
use jc3vr_core::game_ptr::GamePtr;

use crate::controllers::{
    glass::bullets,
    physical_hands::{characters::tuning::CHARACTERS, contact::Surface, query},
};

/// Whether a palm at `palm` that reaches `target` on an occupant of `vehicle` came in through one
/// of the vehicle's panes the glass brought down ([`query::crosses_hidden_pane`]), with the
/// player's eyes at `eyes`.
///
/// # Safety
///
/// The game thread, outside the physics step; `vehicle` must be the live vehicle the occupant is
/// attached to.
pub(crate) unsafe fn reached_through(
    vehicle: GamePtr<Vehicle>,
    eyes: Vec3,
    palm: Vec3,
    target: Vec3,
) -> bool {
    if !bullets::any_hidden() {
        return false;
    }
    // SAFETY: forwarded from the caller.
    let options = unsafe { CastOptions::ignoring_player(None) };
    any_leg_crosses(&[eyes, palm, target], |from, to| {
        // A cast the engine refuses shows no way in, which leaves the occupant out of reach as it
        // was.
        unsafe { query::crosses_hidden_pane(from, to, vehicle.physics_object(), &options) }
            .unwrap_or(false)
    })
}

/// Whether nothing of `vehicle`, its intact glass included, is between the player's eyes at `eyes`
/// and a palm at `palm`, which reaches an occupant: the hand went in where the cabin is open. The
/// way on from the palm is the reach's own ray, which met the occupant first.
///
/// # Safety
///
/// The game thread, outside the physics step; `vehicle` must be the live vehicle the occupant is
/// attached to.
pub(crate) unsafe fn open_to(vehicle: GamePtr<Vehicle>, eyes: Vec3, palm: Vec3) -> bool {
    if !eyes.is_finite() || !palm.is_finite() {
        return false;
    }
    // SAFETY: forwarded from the caller.
    let options = unsafe { CastOptions::ignoring_player(None) };
    // A cast the engine refuses shows no way in.
    unsafe { query::cast(eyes, palm, &options) }.is_ok_and(|hit| {
        hit.is_none_or(|hit| match hit.surface {
            // The occupant's own arm is not the cabin's side.
            Surface::Character { .. } => true,
            Surface::Solid { object, .. } => object
                .is_some_and(|object| unsafe { vehicles::vehicle_of(object) } != Some(vehicle)),
        })
    })
}

/// The point the camera renders the player's eyes from, where the hand's way in starts.
pub(crate) fn eyes() -> Vec3 {
    jc3vr_view::hooks::camera::eye_point()
}

/// Whether any leg of the path through `points` crosses, by `crosses`, skipping a leg too short or
/// too broken to cast.
fn any_leg_crosses(points: &[Vec3], mut crosses: impl FnMut(Vec3, Vec3) -> bool) -> bool {
    let min_leg_m = CHARACTERS.get().characters.min_pane_leg_m;
    points
        .windows(2)
        .filter(|leg| {
            leg[0].is_finite()
                && leg[1].is_finite()
                && leg[0].distance_squared(leg[1]) >= min_leg_m * min_leg_m
        })
        .any(|leg| crosses(leg[0], leg[1]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_eyes_to_palm_leg_is_tried_before_the_palm_to_target_leg() {
        let path = [Vec3::ZERO, Vec3::X, Vec3::new(1.0, 0.0, 1.0)];
        let mut legs = Vec::new();
        assert!(!any_leg_crosses(&path, |from, to| {
            legs.push((from, to));
            false
        }));
        assert_eq!(legs, [(path[0], path[1]), (path[1], path[2])]);
        // The first leg that crosses settles it.
        legs.clear();
        assert!(any_leg_crosses(&path, |from, to| {
            legs.push((from, to));
            true
        }));
        assert_eq!(legs, [(path[0], path[1])]);
    }

    #[test]
    fn a_degenerate_leg_is_never_cast() {
        let cast = |from: Vec3, to: Vec3| -> bool { panic!("cast {from} to {to}") };
        assert!(!any_leg_crosses(&[Vec3::ZERO, Vec3::splat(0.001)], cast));
        assert!(!any_leg_crosses(&[Vec3::NAN, Vec3::X], cast));
        assert!(!any_leg_crosses(&[Vec3::ZERO, Vec3::INFINITY], cast));
        assert!(!any_leg_crosses(&[Vec3::ZERO], cast));
        // A hand with no gap to the target still has its way in from the eyes judged.
        let mut legs = 0;
        any_leg_crosses(&[Vec3::ZERO, Vec3::X, Vec3::X], |_, _| {
            legs += 1;
            false
        });
        assert_eq!(legs, 1);
    }
}
