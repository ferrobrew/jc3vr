//! The view's swing and tilt with Rico under the canopy.
//!
//! Under the canopy the game tilts Rico's model about its root, his feet, by tens of degrees as the
//! canopy swings and banks into a turn. A neutral head held straight above his feet in the world
//! would leave the swinging body: its hips stand far off the view's vertical, and the procedural
//! torso bends toward a neck pivot it cannot reach. So the held head stands along the root's own
//! up, and the eyes ride the body's swing ([`swung_up`]), by a share of the turn from the world's
//! up to the root's.
//!
//! The view's frame takes the tilt too, by its own share ([`tilt_rotation`]): the rotation that
//! turns the world's up to the root's, with no change of heading, so the canopy's bank and its
//! pitch fore and aft are felt in the view as they are seen in the body. The player's own head
//! turns on top of it. Everywhere else a held view keeps the player's roll and takes only the
//! body's pitch ([`crate::controllers::locomotion::ride`]); under the canopy the body's movement
//! is carried into the view on purpose, as the least detachment from the body, and the shares cut
//! it back.
//!
//! [`CanopySwing`] eases each share in as the canopy opens and out as it closes. The head's share
//! changes at once where the view does not hang from the held head over the root, so the head it
//! hangs from never jumps; the frame's changes at once only where the view's frame is not held at
//! all, since a held frame shows every change of its tilt.

use glam::{Quat, Vec3};

use crate::controllers::{body::procedural::authority::Case, locomotion::view::Handover};

/// The direction the held head stands along from the root: the world's up turned toward the
/// root's own up, `root_up`, by `weight` from 0 (straight up) to 1 (the root's up). The world's up
/// where either is not finite.
pub(crate) fn swung_up(root_up: Vec3, weight: f32) -> Vec3 {
    let up = tilt_rotation(root_up, weight) * Vec3::Y;
    if up.is_finite() { up } else { Vec3::Y }
}

/// The world-space rotation that turns the world's up toward the root's own up, `root_up`, by
/// `weight` from 0 (none) to 1 (onto the root's up), about the horizontal axis across the two, so
/// it changes no heading. The identity where either is not finite.
pub(crate) fn tilt_rotation(root_up: Vec3, weight: f32) -> Quat {
    let Some(root_up) = root_up.try_normalize() else {
        return Quat::IDENTITY;
    };
    if !weight.is_finite() || weight <= 0.0 {
        return Quat::IDENTITY;
    }
    let rotation = Quat::IDENTITY.slerp(Quat::from_rotation_arc(Vec3::Y, root_up), weight.min(1.0));
    if rotation.is_finite() {
        rotation.normalize()
    } else {
        Quat::IDENTITY
    }
}

/// A tilt of the view's frame against the view's heading, radians.
#[derive(Debug, Copy, Clone, PartialEq, Default)]
pub(crate) struct BankPitch {
    /// The frame's up leaning to the view's right, positive banking right.
    pub(crate) bank: f32,
    /// The frame's up leaning toward the view's forward, positive pitching down.
    pub(crate) pitch: f32,
}

/// The bank and the pitch the world-space `tilt` gives a view heading `view_yaw` radians (about the
/// world's up, zero facing -Z).
pub(crate) fn bank_and_pitch(tilt: Quat, view_yaw: f32) -> BankPitch {
    let up = tilt * Vec3::Y;
    let heading = Quat::from_rotation_y(if view_yaw.is_finite() { view_yaw } else { 0.0 });
    let lean = |axis: Vec3| up.dot(heading * axis).clamp(-1.0, 1.0).asin();
    let tilt = BankPitch {
        bank: lean(Vec3::X),
        pitch: lean(Vec3::NEG_Z),
    };
    if tilt.bank.is_finite() && tilt.pitch.is_finite() {
        tilt
    } else {
        BankPitch::default()
    }
}

/// How fast the view's frame turns from the tilt `previous` to `current` over `dt` seconds, radians
/// per second; zero without a step of time.
pub(crate) fn turn_rate(previous: Quat, current: Quat, dt: f32) -> f32 {
    if !(dt.is_finite() && dt > 0.0) {
        return 0.0;
    }
    let rate = previous.angle_between(current) / dt;
    if rate.is_finite() { rate } else { 0.0 }
}

/// Whether the view swings with the canopy in the hand-over table's `case`: under the parachute,
/// outside its openings, which hold the view on the followed head (`opening`).
pub(crate) fn swings(case: Option<Case>, opening: bool) -> bool {
    case == Some(Case::Parachute) && !opening
}

/// The weight of a share of the canopy's tilt, the head's swing or the view's frame's, eased in
/// and out.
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

    /// Fold in one tick of `dt` seconds and return the weight, from 0 to `share`. `under` says the
    /// view swings in the case ([`swings`]), and `eases` that a change of the weight would be seen
    /// (the view hangs from the held head over the root, for the head's swing, or the view's frame
    /// is held, for its tilt); otherwise the weight goes straight to its target. `ease_s` is the
    /// time to come in or go.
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
    fn the_frames_tilt_turns_the_up_onto_the_roots_and_keeps_the_heading() {
        let root =
            Quat::from_rotation_y(0.8) * Quat::from_rotation_x(0.3) * Quat::from_rotation_z(-0.4);
        let root_up = root * Vec3::Y;
        let full = tilt_rotation(root_up, 1.0);
        assert!((full * Vec3::Y - root_up).length() < 1e-5);
        // The axis is horizontal, so a level heading stays level in heading.
        let (axis, angle) = full.to_axis_angle();
        assert!(axis.y.abs() < 1e-4 && angle > 0.0, "{axis} {angle}");
        assert!((full.angle_between(Quat::IDENTITY) - tilt(root_up)).abs() < 1e-4);
        let half = tilt_rotation(root_up, 0.5);
        assert!((half.angle_between(Quat::IDENTITY) - tilt(root_up) * 0.5).abs() < 1e-4);
        assert_eq!(tilt_rotation(root_up, 0.0), Quat::IDENTITY);
        assert_eq!(tilt_rotation(Vec3::NAN, 1.0), Quat::IDENTITY);
        assert_eq!(tilt_rotation(root_up, f32::NAN), Quat::IDENTITY);
        // The head's swing stands along the same up.
        assert!((swung_up(root_up, 0.5) - half * Vec3::Y).length() < 1e-5);
    }

    #[test]
    fn a_bank_and_a_pitch_read_against_the_views_heading() {
        // Facing -Z, the up leaning to +X is a bank right; leaning to -Z, a pitch down.
        let right = bank_and_pitch(Quat::from_rotation_z(-0.3), 0.0);
        assert!(
            (right.bank - 0.3).abs() < 1e-5 && right.pitch.abs() < 1e-5,
            "{right:?}"
        );
        let down = bank_and_pitch(Quat::from_rotation_x(-0.2), 0.0);
        assert!(
            (down.pitch - 0.2).abs() < 1e-5 && down.bank.abs() < 1e-5,
            "{down:?}"
        );
        // Turned a quarter to the left (facing -X), the same lean toward +X is a pitch back.
        let turned = bank_and_pitch(Quat::from_rotation_z(-0.3), std::f32::consts::FRAC_PI_2);
        assert!(
            (turned.pitch + 0.3).abs() < 1e-5 && turned.bank.abs() < 1e-5,
            "{turned:?}"
        );
        assert_eq!(bank_and_pitch(Quat::NAN, 0.0), BankPitch::default());
    }

    #[test]
    fn the_turn_rate_is_the_angle_over_the_step() {
        let rate = turn_rate(Quat::IDENTITY, Quat::from_rotation_x(0.1), 0.05);
        assert!((rate - 2.0).abs() < 1e-3, "{rate}");
        assert_eq!(
            turn_rate(Quat::IDENTITY, Quat::from_rotation_x(0.1), 0.0),
            0.0
        );
        assert_eq!(
            turn_rate(Quat::IDENTITY, Quat::from_rotation_x(0.1), f32::NAN),
            0.0
        );
    }

    #[test]
    fn the_tilt_is_the_angle_from_upright() {
        assert!((tilt(Quat::from_rotation_z(0.4) * Vec3::Y) - 0.4).abs() < 1e-5);
        assert_eq!(tilt(Vec3::ZERO), 0.0);
    }
}
