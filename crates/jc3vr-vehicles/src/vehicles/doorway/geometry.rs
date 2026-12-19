//! A side door's doorway and whether Rico walks into it. Pure.
//!
//! Everything is in the vehicle's own space (+X right, +Y up, -Z forward), so a doorway found once
//! stays put on a vehicle that moves.

use glam::{Mat4, Vec2, Vec3};

use crate::vehicles::tuning::DoorwayTuning;

/// A side door's opening, from the door's box as it sat latched.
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

/// Why Rico, standing in a doorway, does not walk into it.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub(crate) enum Refusal {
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
            Self::FacingAway => "the view looks away from the doorway",
            Self::NotPushing => "the stick is not pushed",
            Self::PushingAside => "the stick pushes past the doorway",
        }
    }
}

impl Doorway {
    /// The doorway of a side door whose box `min`..`max` in its own space sits at `to_vehicle` in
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

/// How long Rico has walked into a doorway, and whether the entry was asked for on this visit.
#[derive(Debug, Copy, Clone, PartialEq, Default)]
pub(crate) struct Dwell {
    held_s: f32,
    spent: bool,
}

impl Dwell {
    pub(crate) const fn new() -> Self {
        Self {
            held_s: 0.0,
            spent: false,
        }
    }

    /// Advance by `dt` seconds: `inside` whether Rico stands in a doorway at all, `walking_in`
    /// whether he walks into it. True on the one tick the entry is asked for, once he has walked
    /// in for `dwell_s`; a visit asks once, and the next visit begins when he leaves the doorway.
    pub(crate) fn step(&mut self, inside: bool, walking_in: bool, dt: f32, dwell_s: f32) -> bool {
        if !inside {
            *self = Self::default();
            return false;
        }
        if !walking_in || self.spent {
            self.held_s = 0.0;
            return false;
        }
        if dt.is_finite() {
            self.held_s += dt.max(0.0);
        }
        if self.held_s >= dwell_s {
            self.spent = true;
            return true;
        }
        false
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

    #[test]
    fn a_visit_asks_once_after_the_dwell_and_again_only_after_leaving() {
        let dwell_s = 0.2;
        let dt = 0.05;
        let mut dwell = Dwell::default();
        let asks = |dwell: &mut Dwell, inside, walking| dwell.step(inside, walking, dt, dwell_s);
        assert!(!asks(&mut dwell, true, true));
        assert!(!asks(&mut dwell, true, true));
        assert!(!asks(&mut dwell, true, true));
        assert!(asks(&mut dwell, true, true));
        // Standing on in the doorway asks no more.
        for _ in 0..20 {
            assert!(!asks(&mut dwell, true, true));
        }
        // Turning away resets the walk, and leaving begins a new visit.
        assert!(!asks(&mut dwell, false, false));
        for _ in 0..3 {
            assert!(!asks(&mut dwell, true, true));
        }
        assert!(!asks(&mut dwell, true, false));
        for _ in 0..3 {
            assert!(!asks(&mut dwell, true, true));
        }
        assert!(asks(&mut dwell, true, true));
        // A time step that is not finite counts as none.
        let mut dwell = Dwell::default();
        assert!(!dwell.step(true, true, f32::NAN, dwell_s));
    }
}
