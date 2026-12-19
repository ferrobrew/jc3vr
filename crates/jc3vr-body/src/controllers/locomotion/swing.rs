//! The view's swing with Rico under the canopy.
//!
//! Under the canopy the game tilts Rico's model about its root, his feet, by tens of degrees as the
//! canopy swings and banks into a turn. A neutral head held straight above his feet in the world
//! would leave the swinging body: its hips stand far off the view's vertical, and the procedural
//! torso bends toward a neck pivot it cannot reach. So the held head stands along the root's own
//! up, and the eyes ride the body's swing ([`swung_up`]), by a share of the turn from the world's
//! up to the root's.
//!
//! The view's frame does not take the tilt: its pitch, heading, and roll stay the player's own, as
//! everywhere the view is held. The tilt is mostly the canopy's bank into a turn, which the view
//! does not roll with, and the pitch ride ([`crate::controllers::locomotion::ride`]) turns the view
//! only where the body's own pitch would put it in front of the eyes or the eyes inside it. With
//! the head on the root's up, the procedural torso reaches the camera's neck pivot, so the eyes are
//! at the head with nothing to clear, and a swing that rocks to and fro never turns the view.
//!
//! [`CanopySwing`] eases the share in as the canopy opens and out as it closes, and changes it at
//! once where the view does not hang from the held head over the root, so the head it hangs from
//! never jumps.

use glam::{Quat, Vec3};

use crate::controllers::{body::procedural::authority::Case, locomotion::view::Handover};

/// The direction the held head stands along from the root: the world's up turned toward the
/// root's own up, `root_up`, by `weight` from 0 (straight up) to 1 (the root's up). The world's up
/// where either is not finite.
pub(crate) fn swung_up(root_up: Vec3, weight: f32) -> Vec3 {
    let Some(root_up) = root_up.try_normalize() else {
        return Vec3::Y;
    };
    if !weight.is_finite() || weight <= 0.0 {
        return Vec3::Y;
    }
    let up =
        Quat::IDENTITY.slerp(Quat::from_rotation_arc(Vec3::Y, root_up), weight.min(1.0)) * Vec3::Y;
    if up.is_finite() { up } else { Vec3::Y }
}

/// Whether the view swings with the canopy in the hand-over table's `case`: under the parachute,
/// outside its openings, which hold the view on the followed head (`opening`).
pub(crate) fn swings(case: Option<Case>, opening: bool) -> bool {
    case == Some(Case::Parachute) && !opening
}

/// The swing's weight, eased in and out.
#[derive(Debug, Copy, Clone, PartialEq, Default)]
pub(crate) struct CanopySwing {
    handover: Handover,
}

impl CanopySwing {
    pub(crate) const fn new() -> Self {
        Self {
            handover: Handover::new(),
        }
    }

    /// Fold in one tick of `dt` seconds and return the swing's weight, from 0 to `share`. `under`
    /// says the view swings in the case ([`swings`]), and `eases` that the view hangs from the held
    /// head over the root on this tick and the last, so a change of the weight would move the view;
    /// otherwise the weight goes straight to its target, unseen. `ease_s` is the time to come in or
    /// go.
    pub(crate) fn step(
        &mut self,
        under: bool,
        eases: bool,
        dt: f32,
        share: f32,
        ease_s: f32,
    ) -> f32 {
        let share = if share.is_finite() {
            share.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let ease_s = if eases { ease_s } else { 0.0 };
        share * self.handover.step(under, dt, ease_s)
    }
}

/// How far the held head stands from straight above the root, metres, for a head `height` above
/// the root along `up` ([`swung_up`]).
pub(crate) fn offset(up: Vec3, height: f32) -> f32 {
    let offset = (up - Vec3::Y).length() * height;
    if offset.is_finite() { offset } else { 0.0 }
}

/// The root's tilt from upright, radians, for its up `root_up`.
pub(crate) fn tilt(root_up: Vec3) -> f32 {
    root_up
        .try_normalize()
        .map_or(0.0, |up| up.y.clamp(-1.0, 1.0).acos())
}

#[cfg(test)]
mod tests {
    use std::f32::consts::FRAC_PI_6;

    use super::*;

    const DT: f32 = 1.0 / 30.0;

    #[test]
    fn the_head_stands_along_the_roots_up_by_the_weight() {
        let tilted = Quat::from_rotation_z(FRAC_PI_6) * Vec3::Y;
        assert!((swung_up(tilted, 1.0) - tilted).length() < 1e-5);
        assert!((swung_up(tilted, 0.0) - Vec3::Y).length() < 1e-6);
        let half = swung_up(tilted, 0.5);
        assert!((tilt(half) - FRAC_PI_6 * 0.5).abs() < 1e-4, "{half}");
        assert!((half.length() - 1.0).abs() < 1e-5);
        // A bad root or weight stands the head straight up.
        assert_eq!(swung_up(Vec3::ZERO, 1.0), Vec3::Y);
        assert_eq!(swung_up(Vec3::NAN, 1.0), Vec3::Y);
        assert_eq!(swung_up(tilted, f32::NAN), Vec3::Y);
        assert!((swung_up(tilted, 3.0) - tilted).length() < 1e-5);
    }

    #[test]
    fn a_thirty_degree_swing_moves_a_head_one_and_a_half_metres_up_by_most_of_a_metre() {
        let tilted = Quat::from_rotation_x(FRAC_PI_6) * Vec3::Y;
        let moved = offset(swung_up(tilted, 1.0), 1.6);
        assert!(
            (moved - 2.0 * 1.6 * (FRAC_PI_6 * 0.5).sin()).abs() < 1e-4,
            "{moved}"
        );
        assert_eq!(offset(Vec3::Y, 1.6), 0.0);
    }

    #[test]
    fn the_swing_comes_in_eased_where_the_view_hangs_over_the_root() {
        let mut swing = CanopySwing::new();
        let mut last = 0.0;
        let mut steps = 0;
        while last < 1.0 {
            let weight = swing.step(true, true, DT, 1.0, 0.25);
            assert!(weight >= last && weight - last < 0.25, "{last} to {weight}");
            last = weight;
            steps += 1;
            assert!(steps < 100);
        }
        assert!(
            (7..=9).contains(&steps),
            "{steps} ticks for a quarter second"
        );
        let going = swing.step(false, true, DT, 1.0, 0.25);
        assert!(going < 1.0 && going > 0.9, "it eases out too: {going}");
    }

    #[test]
    fn the_swing_changes_at_once_where_the_view_follows_the_head() {
        let mut swing = CanopySwing::new();
        assert_eq!(swing.step(true, false, DT, 1.0, 0.25), 1.0);
        assert_eq!(swing.step(false, false, DT, 1.0, 0.25), 0.0);
    }

    #[test]
    fn the_share_scales_the_swing() {
        let mut swing = CanopySwing::new();
        assert_eq!(swing.step(true, false, DT, 0.4, 0.25), 0.4);
        assert_eq!(swing.step(true, false, DT, f32::NAN, 0.25), 0.0);
        assert_eq!(
            swing.step(true, true, DT, 2.0, 0.25),
            1.0,
            "the share is clamped"
        );
    }

    #[test]
    fn only_the_canopys_steady_glide_swings() {
        assert!(swings(Some(Case::Parachute), false));
        assert!(
            !swings(Some(Case::Parachute), true),
            "an opening follows the head"
        );
        assert!(!swings(Some(Case::Flight), false));
        assert!(!swings(Some(Case::Wingsuit), false));
        assert!(!swings(None, false));
    }

    #[test]
    fn the_tilt_is_the_angle_from_upright() {
        assert!((tilt(Quat::from_rotation_z(0.4) * Vec3::Y) - 0.4).abs() < 1e-5);
        assert_eq!(tilt(Vec3::ZERO), 0.0);
    }
}
