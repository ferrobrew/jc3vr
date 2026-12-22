//! A front door's doorway and whether Rico walks into it. Pure.
//!
//! Everything is in the vehicle's own space (+X right, +Y up, -Z forward), so a doorway found once
//! stays put on a vehicle that moves.

use glam::{Mat4, Vec2, Vec3};

use crate::vehicles::tuning::DoorwayTuning;

/// A door's opening, from the door's box as it sat latched.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(crate) struct Doorway {
    /// The middle of the closed door.
    pub(crate) centre: Vec3,
    /// Into the vehicle through the doorway: level, across the vehicle toward its middle.
    pub(crate) inward: Vec3,
    /// Half the doorway's length along the vehicle, metres.
    pub(crate) half_length: f32,
    /// How far the closed door's outer face stands out from its middle, metres.
    pub(crate) half_depth: f32,
}

/// Rico's approach to a doorway.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(crate) struct Approach {
    /// Rico's root, at his feet.
    pub(crate) position: Vec3,
    /// Where the view looks.
    pub(crate) facing: Vec3,
    /// Where the stick pushes Rico, as long as the stick is pushed, from 0 to 1.
    pub(crate) push: Vec3,
}

/// Where Rico stands to a doorway and which way he faces and pushes.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(crate) struct Stance {
    /// How far Rico stands outside the closed door's outer face, metres; negative inside it.
    pub(crate) outside_m: f32,
    /// How far along the vehicle from the doorway's middle Rico stands, metres.
    pub(crate) along_m: f32,
    /// How far above the doorway's middle Rico's feet are, metres.
    pub(crate) above_m: f32,
    /// How far from straight in the view looks, level, degrees.
    pub(crate) facing_deg: f32,
    /// How far from straight in the stick pushes, level, degrees.
    pub(crate) push_deg: f32,
    /// How far the stick is pushed, from 0 to 1.
    pub(crate) push: f32,
}

/// What besides Rico's stance keeps a doorway from being walked into.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(crate) struct Gates {
    /// How far the door stands open, degrees; `None` for one that broke off.
    pub(crate) open_deg: Option<f32>,
    /// The door hinge's travel, degrees.
    pub(crate) range_deg: f32,
    /// Whether a hand holds a door of the vehicle.
    pub(crate) hand_on_door: bool,
    /// Whether the hands climb.
    pub(crate) climbing: bool,
    /// Whether someone sits in the seat the doorway leads to.
    pub(crate) seat_taken: bool,
    /// Whether someone sits in the driver's seat.
    pub(crate) driver_seated: bool,
}

impl Gates {
    /// Whether the doorway may be walked into, or the first reason it may not.
    ///
    /// The door must stand open the tuning's `min_open_deg`, or as far as its hinge lets it. A
    /// doorway to a taken seat never enters, nor does the passenger's while someone drives: the
    /// game's entry there puts the driver out and moves Rico over to their seat.
    pub(crate) fn check(&self, tuning: &DoorwayTuning) -> Result<(), Refusal> {
        let enough = tuning
            .min_open_deg
            .min(self.range_deg - tuning.stop_margin_deg);
        if self
            .open_deg
            .is_some_and(|deg| deg.is_nan() || deg < enough)
        {
            return Err(Refusal::DoorNotOpen);
        }
        if self.hand_on_door {
            return Err(Refusal::HandOnDoor);
        }
        if self.climbing {
            return Err(Refusal::Climbing);
        }
        if self.seat_taken {
            return Err(Refusal::SeatTaken);
        }
        if self.driver_seated {
            return Err(Refusal::DriverSeated);
        }
        Ok(())
    }
}

/// Why Rico, standing in a doorway, does not walk into it.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub(crate) enum Refusal {
    /// The door does not stand open far enough.
    DoorNotOpen,
    /// A hand holds a door of the vehicle.
    HandOnDoor,
    /// The hands climb.
    Climbing,
    /// Someone sits in the seat the doorway leads to.
    SeatTaken,
    /// Someone drives, and the doorway is the passenger's.
    DriverSeated,
    /// The view looks too far from into the vehicle.
    FacingAway,
    /// The stick is not pushed far enough.
    NotPushing,
    /// The stick pushes too far from into the vehicle.
    PushingAside,
}

impl Refusal {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::DoorNotOpen => "the door is not open far enough",
            Self::HandOnDoor => "a hand holds a door of the vehicle",
            Self::Climbing => "the hands climb",
            Self::SeatTaken => "someone sits there",
            Self::DriverSeated => "someone drives",
            Self::FacingAway => "the view looks away from the doorway",
            Self::NotPushing => "the stick is not pushed",
            Self::PushingAside => "the stick pushes past the doorway",
        }
    }
}

impl Doorway {
    /// The doorway of a door whose box `min`..`max` in its own space sits at `to_vehicle` in
    /// the vehicle's space while latched. Into the vehicle is across it, away from the side the box
    /// is on. `None` for a box that is not finite or sits on the vehicle's middle.
    pub(crate) fn of_closed_box(to_vehicle: Mat4, min: Vec3, max: Vec3) -> Option<Self> {
        let (lo, hi) = (0..8)
            .map(|i| {
                let pick = |bit: u32, a: f32, b: f32| if i & bit == 0 { a } else { b };
                to_vehicle.transform_point3(Vec3::new(
                    pick(1, min.x, max.x),
                    pick(2, min.y, max.y),
                    pick(4, min.z, max.z),
                ))
            })
            .fold(
                (Vec3::splat(f32::INFINITY), Vec3::splat(f32::NEG_INFINITY)),
                |(lo, hi), corner| (lo.min(corner), hi.max(corner)),
            );
        if !lo.is_finite() || !hi.is_finite() {
            return None;
        }
        let centre = (lo + hi) * 0.5;
        if centre.x == 0.0 {
            return None;
        }
        Some(Self {
            centre,
            inward: Vec3::new(-centre.x.signum(), 0.0, 0.0),
            half_length: (hi.z - lo.z) * 0.5,
            half_depth: (hi.x - lo.x) * 0.5,
        })
    }

    /// Where Rico stands to the doorway on `approach`.
    pub(crate) fn stance(&self, approach: &Approach) -> Stance {
        let offset = approach.position - self.centre;
        let along = Vec3::Y.cross(self.inward);
        Stance {
            outside_m: -offset.dot(self.inward) - self.half_depth,
            along_m: offset.dot(along),
            above_m: offset.y,
            facing_deg: level_angle_deg(approach.facing, self.inward),
            push_deg: level_angle_deg(approach.push, self.inward),
            push: level(approach.push).length(),
        }
    }

    /// Whether Rico stands in the doorway, at its face, along it, and at its height, whichever way
    /// he faces.
    pub(crate) fn holds(&self, stance: &Stance, tuning: &DoorwayTuning) -> bool {
        stance.outside_m.abs() <= tuning.reach_m
            && stance.along_m.abs() <= self.half_length + tuning.margin_m
            && stance.above_m.abs() <= tuning.height_m
    }
}

/// Whether Rico, standing in a doorway at `stance`, walks into it: the view looks in and the stick
/// pushes in, each within the tuning's `facing_deg` of straight in.
pub(crate) fn walks_in(stance: &Stance, tuning: &DoorwayTuning) -> Result<(), Refusal> {
    let beyond = |deg: f32| deg.is_nan() || deg > tuning.facing_deg;
    if beyond(stance.facing_deg) {
        return Err(Refusal::FacingAway);
    }
    if stance.push.is_nan() || stance.push < tuning.push {
        return Err(Refusal::NotPushing);
    }
    if beyond(stance.push_deg) {
        return Err(Refusal::PushingAside);
    }
    Ok(())
}

/// Where the stick `stick` (+X right, +Y forward, each from -1 to 1) pushes Rico on foot, who
/// walks relative to the view looking along `facing`: level, as long as the stick is pushed.
pub(crate) fn stick_push(facing: Vec3, stick: Vec2) -> Vec3 {
    let forward = level(facing).normalize_or_zero();
    let right = forward.cross(Vec3::Y);
    forward * stick.y + right * stick.x
}

/// How long Rico has walked into a doorway, and when the entry was last asked for on this visit.
#[derive(Debug, Copy, Clone, PartialEq, Default)]
pub(crate) struct Walk {
    held_s: f32,
    since_ask_s: Option<f32>,
}

impl Walk {
    pub(crate) const fn new() -> Self {
        Self {
            held_s: 0.0,
            since_ask_s: None,
        }
    }

    /// Advance by `dt` seconds on a visit to a doorway, `walking_in` whether Rico walks into it.
    /// True on a tick the entry is asked for: once he has walked in for the tuning's `dwell_s`, and
    /// again every `retry_s` while he keeps on, since the game drops a press its entry conditions
    /// refuse.
    pub(crate) fn step(&mut self, walking_in: bool, dt: f32, tuning: &DoorwayTuning) -> bool {
        let dt = if dt.is_finite() { dt.max(0.0) } else { 0.0 };
        if let Some(since) = self.since_ask_s.as_mut() {
            *since += dt;
        }
        if !walking_in {
            self.held_s = 0.0;
            return false;
        }
        self.held_s += dt;
        let asks = self.held_s >= tuning.dwell_s
            && self.since_ask_s.is_none_or(|since| since >= tuning.retry_s);
        if asks {
            self.since_ask_s = Some(0.0);
        }
        asks
    }
}

/// `v` with its vertical part removed.
fn level(v: Vec3) -> Vec3 {
    Vec3::new(v.x, 0.0, v.z)
}

/// The level angle between `v` and the level unit `to`, degrees: 180 for a `v` with no level part.
fn level_angle_deg(v: Vec3, to: Vec3) -> f32 {
    let flat = level(v);
    if !flat.is_finite() || flat.length_squared() < 1e-8 {
        return 180.0;
    }
    flat.angle_between(to).to_degrees()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vehicles::tuning::VEHICLES;

    fn tuning() -> &'static DoorwayTuning {
        &VEHICLES.get().doorway
    }

    /// A front right door, 1.1 m long, 0.1 m thick, and 1 m tall, its middle 0.85 m right of the
    /// vehicle's middle and 0.9 m up, modelled in its own space about its hinge at the front.
    fn right_door() -> Doorway {
        let to_vehicle = Mat4::from_translation(Vec3::new(0.85, 0.9, -0.5));
        Doorway::of_closed_box(
            to_vehicle,
            Vec3::new(-0.05, -0.5, 0.0),
            Vec3::new(0.05, 0.5, 1.1),
        )
        .unwrap()
    }

    /// Rico at the door's outside, his feet on the ground, looking and pushing straight in.
    fn at_the_door(door: &Doorway) -> Approach {
        Approach {
            position: Vec3::new(door.centre.x + door.half_depth + 0.35, 0.0, door.centre.z),
            facing: door.inward,
            push: door.inward,
        }
    }

    #[test]
    fn a_side_door_s_doorway_leads_across_the_vehicle() {
        let door = right_door();
        assert_eq!(door.inward, Vec3::NEG_X);
        assert!((door.half_length - 0.55).abs() < 1e-5, "{door:?}");
        assert!((door.half_depth - 0.05).abs() < 1e-5, "{door:?}");
        let left = Doorway::of_closed_box(
            Mat4::from_translation(Vec3::new(-0.85, 0.9, -0.5)),
            Vec3::new(-0.05, -0.5, 0.0),
            Vec3::new(0.05, 0.5, 1.1),
        )
        .unwrap();
        assert_eq!(left.inward, Vec3::X);
        // A turned box still gives the doorway its level extent.
        let turned = Doorway::of_closed_box(
            Mat4::from_translation(Vec3::new(0.85, 0.9, 0.0))
                * Mat4::from_rotation_y(std::f32::consts::FRAC_PI_2),
            Vec3::new(-0.55, -0.5, -0.05),
            Vec3::new(0.55, 0.5, 0.05),
        )
        .unwrap();
        assert!((turned.half_length - 0.55).abs() < 1e-4, "{turned:?}");
        assert!(Doorway::of_closed_box(Mat4::IDENTITY, -Vec3::ONE, Vec3::ONE).is_none());
        assert!(Doorway::of_closed_box(Mat4::NAN, -Vec3::ONE, Vec3::ONE).is_none());
    }

    #[test]
    fn walking_into_the_doorway_facing_in_walks_in() {
        let door = right_door();
        let stance = door.stance(&at_the_door(&door));
        assert!((stance.outside_m - 0.35).abs() < 1e-5, "{stance:?}");
        assert!(door.holds(&stance, tuning()));
        assert_eq!(walks_in(&stance, tuning()), Ok(()));
    }

    #[test]
    fn standing_beside_or_away_from_the_doorway_is_not_in_it() {
        let door = right_door();
        let approach = at_the_door(&door);
        let away = Approach {
            position: approach.position + door.inward * -(tuning().reach_m + 0.2),
            ..approach
        };
        assert!(!door.holds(&door.stance(&away), tuning()));
        let beside = Approach {
            position: approach.position + Vec3::Z * (door.half_length + tuning().margin_m + 0.1),
            ..approach
        };
        assert!(!door.holds(&door.stance(&beside), tuning()));
        let below = Approach {
            position: approach.position - Vec3::Y * (tuning().height_m + door.centre.y),
            ..approach
        };
        assert!(!door.holds(&door.stance(&below), tuning()));
    }

    #[test]
    fn looking_or_pushing_past_the_doorway_does_not_walk_in() {
        let door = right_door();
        let approach = at_the_door(&door);
        let aside = Vec3::Z;
        let look_away = door.stance(&Approach {
            facing: aside,
            ..approach
        });
        assert!(door.holds(&look_away, tuning()));
        assert_eq!(walks_in(&look_away, tuning()), Err(Refusal::FacingAway));
        let light = door.stance(&Approach {
            push: door.inward * (tuning().push * 0.5),
            ..approach
        });
        assert_eq!(walks_in(&light, tuning()), Err(Refusal::NotPushing));
        let strafe = door.stance(&Approach {
            push: aside,
            ..approach
        });
        assert_eq!(walks_in(&strafe, tuning()), Err(Refusal::PushingAside));
        // Looking straight down has no level direction, and is not looking in.
        let down = door.stance(&Approach {
            facing: Vec3::NEG_Y,
            ..approach
        });
        assert_eq!(walks_in(&down, tuning()), Err(Refusal::FacingAway));
    }

    fn walk_for(walk: &mut Walk, walking_in: bool, seconds: f32) -> u32 {
        const DT: f32 = 1.0 / 60.0;
        (0..(seconds / DT).round() as u32)
            .map(|_| u32::from(walk.step(walking_in, DT, tuning())))
            .sum()
    }

    #[test]
    fn a_visit_asks_after_the_dwell_and_again_while_the_push_goes_on() {
        let t = tuning();
        let mut walk = Walk::default();
        assert_eq!(walk_for(&mut walk, true, t.dwell_s * 0.8), 0);
        assert_eq!(walk_for(&mut walk, true, t.dwell_s * 0.4), 1);
        // The game dropped the press: held on, the push asks again at the retry's pace.
        assert_eq!(walk_for(&mut walk, true, t.retry_s * 3.2), 3);
        // Letting go of the stick asks nothing more.
        assert_eq!(walk_for(&mut walk, false, t.retry_s * 3.0), 0);
        assert_eq!(walk_for(&mut walk, true, t.dwell_s * 0.8), 0);
        assert_eq!(walk_for(&mut walk, true, t.dwell_s * 0.4), 1);
        // A time step that is not finite counts as none.
        assert!(!Walk::default().step(true, f32::NAN, tuning()));
    }

    #[test]
    fn a_tap_of_the_stick_cannot_ask_faster_than_the_retry() {
        let t = tuning();
        let mut walk = Walk::default();
        assert_eq!(walk_for(&mut walk, true, t.dwell_s * 1.2), 1);
        walk.step(false, 1.0 / 60.0, t);
        assert_eq!(walk_for(&mut walk, true, t.retry_s - t.dwell_s * 0.5), 0);
    }

    fn open() -> Gates {
        Gates {
            open_deg: Some(70.0),
            range_deg: 80.0,
            hand_on_door: false,
            climbing: false,
            seat_taken: false,
            driver_seated: false,
        }
    }

    #[test]
    fn a_doorway_opens_once_its_door_stands_wide_enough() {
        let t = tuning();
        assert_eq!(open().check(t), Ok(()));
        let ajar = Gates {
            open_deg: Some(t.min_open_deg - 1.0),
            ..open()
        };
        assert_eq!(ajar.check(t), Err(Refusal::DoorNotOpen));
        // A door whose hinge stops short of that is open at its stop, and a door torn off always.
        let short = Gates {
            open_deg: Some(24.5),
            range_deg: 25.0,
            ..open()
        };
        assert_eq!(short.check(t), Ok(()));
        let gone = Gates {
            open_deg: None,
            range_deg: 0.0,
            ..open()
        };
        assert_eq!(gone.check(t), Ok(()));
        let unread = Gates {
            open_deg: Some(f32::NAN),
            ..open()
        };
        assert_eq!(unread.check(t), Err(Refusal::DoorNotOpen));
    }

    #[test]
    fn a_held_door_a_climb_and_a_taken_seat_keep_rico_out() {
        let t = tuning();
        for (gates, why) in [
            (
                Gates {
                    hand_on_door: true,
                    ..open()
                },
                Refusal::HandOnDoor,
            ),
            (
                Gates {
                    climbing: true,
                    ..open()
                },
                Refusal::Climbing,
            ),
            (
                Gates {
                    seat_taken: true,
                    ..open()
                },
                Refusal::SeatTaken,
            ),
            (
                Gates {
                    driver_seated: true,
                    ..open()
                },
                Refusal::DriverSeated,
            ),
        ] {
            assert_eq!(gates.check(t), Err(why));
        }
    }

    #[test]
    fn a_step_away_from_the_side_is_not_walking_in() {
        // Rico's capsule stops against a car's side about its own radius from the door's face. A
        // step back from that, where he stands to swing the door, is out of the doorway.
        let door = right_door();
        let at = |outside_m: f32| {
            door.stance(&Approach {
                position: Vec3::new(
                    door.centre.x + door.half_depth + outside_m,
                    0.0,
                    door.centre.z,
                ),
                ..at_the_door(&door)
            })
        };
        assert!(door.holds(&at(0.4), tuning()));
        assert!(!door.holds(&at(0.65), tuning()));
    }
}
