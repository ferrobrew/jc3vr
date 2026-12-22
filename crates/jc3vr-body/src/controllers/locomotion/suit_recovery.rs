//! How the view comes out of the boost wingsuit's recovery from a tumble. Pure.
//!
//! The recovery throws Rico over once and lays him prone along the flight. The view rides the
//! throw, but the pose it ends in is far past prone against the horizon, since the suit dives, while
//! the flight's view has the attitude of the suit's root. A view that rode the body to the
//! recovery's end would hang upside down there, facing back along the flight, and whip level at the
//! hand-over to it.
//!
//! So the tumble has only the recovery's start. After [`SuitRecoveryTuning::tumble_s`] the view
//! leaves the body and eases from the pitch it has there to the root's, bringing the root's bank
//! in, over [`SuitRecoveryTuning::settle_s`]: whatever the clip does with the body meanwhile, and
//! though the root itself still swings onto the flight's heading at first, the view only closes on
//! the flight. From there it keeps the root's attitude, which is the flight's own, until Rico
//! leaves the suit, so the hand-over changes nothing.
//!
//! [`SuitRecoveryTuning::tumble_s`]: crate::controllers::locomotion::tuning::SuitRecoveryTuning
//! [`SuitRecoveryTuning::settle_s`]: crate::controllers::locomotion::tuning::SuitRecoveryTuning

use body_rig::math::{
    angle::{heading, wrap},
    rotation::twist_angle,
    smooth::smoothstep,
};
use glam::{Quat, Vec3};

use crate::controllers::locomotion::{ride::PitchRide, tuning::SuitRecoveryTuning};

/// The recovery's hold on the view.
#[derive(Debug, Copy, Clone, PartialEq, Default)]
pub(crate) struct SuitRecovery {
    phase: Phase,
    /// The bank the view had when the settle was cut short, by a crash out of the recovery say, and
    /// how long ago that was, seconds, while it still eases away.
    left: Option<(Quat, f32)>,
    /// The bank the view has.
    bank: Quat,
}

#[derive(Debug, Copy, Clone, PartialEq, Default)]
enum Phase {
    /// Not recovering.
    #[default]
    Idle,
    /// The view rides the throw, for this long so far, seconds.
    Tumbling { elapsed: f32 },
    /// The view closes on the root's attitude, for this long so far, seconds; and once closed,
    /// holds it.
    Settling { elapsed: f32, from: Option<From> },
}

/// Where the view closes on the root's attitude from.
#[derive(Debug, Copy, Clone, PartialEq)]
struct From {
    /// The pitch the view had as the settle began, radians.
    pitch: f32,
    /// How far that is from the root's pitch, radians, run on from tick to tick so the view does
    /// not change the way it goes round as the root moves.
    gap: f32,
}

impl SuitRecovery {
    pub(crate) const fn new() -> Self {
        Self {
            phase: Phase::Idle,
            left: None,
            bank: Quat::IDENTITY,
        }
    }

    /// Fold in one tick of `dt` real seconds: whether the suit is `recovering`, and whether Rico is
    /// `in_suit` at all. Returns whether the view settles onto the root's attitude, or has: the
    /// recovery no longer holds the view then, and the flight's comes in.
    pub(crate) fn step(
        &mut self,
        recovering: bool,
        in_suit: bool,
        dt: f32,
        tuning: &SuitRecoveryTuning,
    ) -> bool {
        let dt = if dt.is_finite() { dt.max(0.0) } else { 0.0 };
        self.phase = match self.phase {
            _ if !in_suit => Phase::Idle,
            Phase::Idle if recovering => Phase::Tumbling { elapsed: dt },
            Phase::Idle => Phase::Idle,
            Phase::Tumbling { elapsed } => Phase::Tumbling {
                elapsed: elapsed + dt,
            },
            Phase::Settling { elapsed, from } => Phase::Settling {
                elapsed: elapsed + dt,
                from,
            },
        };
        // A recovery that ends early leaves the view to settle in the flight.
        if let Phase::Tumbling { elapsed } = self.phase
            && (elapsed >= tuning.tumble_s || !recovering)
        {
            self.phase = Phase::Settling {
                elapsed: 0.0,
                from: None,
            };
        }
        self.settling()
    }

    pub(crate) fn settling(&self) -> bool {
        matches!(self.phase, Phase::Settling { .. })
    }

    /// While settling, turn `ride` to its place on the way to the pitch of the suit's `root` and
    /// return the view's turn, world space, for a view heading `view_yaw` radians.
    pub(crate) fn turn(
        &mut self,
        ride: &mut PitchRide,
        root: Quat,
        view_yaw: f32,
        tuning: &SuitRecoveryTuning,
    ) -> Option<Quat> {
        let Phase::Settling { elapsed, from } = &mut self.phase else {
            return None;
        };
        let right = Quat::from_rotation_y(view_yaw) * Vec3::X;
        let attitude = attitude(root);
        let pitch = -twist_angle(attitude, right);
        let from = from.get_or_insert_with(|| From {
            pitch: ride.angle(),
            gap: wrap(ride.angle() - pitch),
        });
        from.gap += wrap(from.pitch - pitch - from.gap);
        let closed = if tuning.settle_s > 0.0 {
            smoothstep(*elapsed / tuning.settle_s)
        } else {
            1.0
        };
        let bank = attitude * pitched(right, pitch).inverse();
        self.bank = Quat::IDENTITY.slerp(bank, closed);
        self.left = None;
        ride.set(pitch + from.gap * (1.0 - closed));
        Some((self.bank * pitched(right, ride.angle())).normalize())
    }

    /// What is left of the bank the view had when a settle was cut short, easing away over
    /// `ease_s` seconds from there: the view's roll does not jump level as Rico is thrown again.
    pub(crate) fn left_bank(&mut self, dt: f32, ease_s: f32) -> Quat {
        let bank = std::mem::replace(&mut self.bank, Quat::IDENTITY);
        if bank != Quat::IDENTITY {
            self.left = Some((bank, 0.0));
        }
        let Some((bank, since)) = self.left.as_mut() else {
            return Quat::IDENTITY;
        };
        *since += if dt.is_finite() { dt.max(0.0) } else { 0.0 };
        if !(ease_s > 0.0 && *since < ease_s) {
            self.left = None;
            return Quat::IDENTITY;
        }
        Quat::IDENTITY.slerp(*bank, 1.0 - smoothstep(*since / ease_s))
    }
}

/// The turn that takes the upright frame of `root`'s heading to `root` itself: its pitch and its
/// bank, world space. The held frame turned by it is the root's own, which is the flight's view.
fn attitude(root: Quat) -> Quat {
    root * Quat::from_rotation_y(heading(root)).inverse()
}

/// The turn of a view pitched `angle` radians down about its level right axis `right`.
pub(crate) fn pitched(right: Vec3, angle: f32) -> Quat {
    Quat::from_axis_angle(right, -angle)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::controllers::locomotion::tuning::LOCOMOTION;

    const DT: f32 = 1.0 / 30.0;

    /// The suit diving at 48 degrees with a 20 degree bank, heading `heading` degrees.
    fn diving(heading: f32) -> Quat {
        Quat::from_rotation_y(heading.to_radians())
            * Quat::from_rotation_x(-48f32.to_radians())
            * Quat::from_rotation_z(20f32.to_radians())
    }

    /// The view's frame for a ride `turn` and a heading: the held frame.
    fn frame(turn: Quat, view_yaw: f32) -> Quat {
        turn * Quat::from_rotation_y(view_yaw)
    }

    #[test]
    fn the_view_closes_on_the_roots_attitude_without_a_jump_and_stays_there() {
        let tuning = LOCOMOTION.get().suit_recovery;
        for from in [-170.0f32, -80.0, 0.0, 115.0, 179.0] {
            let mut recovery = SuitRecovery::new();
            let mut ride = PitchRide::new();
            ride.set(from.to_radians());
            let root = diving(110.0);
            let yaw = heading(root);
            let right = Quat::from_rotation_y(yaw) * Vec3::X;
            let mut last = frame(pitched(right, ride.angle()), yaw);
            let mut fastest = 0.0f32;
            for _ in 0..60 {
                recovery.step(true, true, DT, &tuning);
                let turn = recovery
                    .turn(&mut ride, root, yaw, &tuning)
                    .unwrap_or_else(|| pitched(right, ride.angle()));
                let now = frame(turn, yaw);
                fastest = fastest.max(last.angle_between(now));
                last = now;
            }
            // Nearly a half turn in the settle's time, at a smoothstep's fastest.
            let limit = 1.6 * std::f32::consts::PI * DT / tuning.settle_s + 0.05;
            assert!(fastest <= limit, "{from}: {}", fastest.to_degrees());
            assert!(
                last.angle_between(root) < 1e-2,
                "{from}: the view ends {} degrees off the flight's",
                last.angle_between(root).to_degrees()
            );
        }
    }

    #[test]
    fn a_root_that_still_swings_as_the_settle_begins_does_not_swing_the_view_with_it() {
        let tuning = LOCOMOTION.get().suit_recovery;
        let mut recovery = SuitRecovery::new();
        let mut ride = PitchRide::new();
        ride.set(130f32.to_radians());
        let yaw = heading(diving(110.0));
        // The root turns from across the view onto its heading in the settle's first ticks, by
        // which its pitch against the view goes from none to all of the dive's.
        let mut last = 130f32;
        let mut turned = 20.0f32;
        while !recovery.settling() {
            recovery.step(true, true, DT, &tuning);
        }
        for tick in 0..40 {
            recovery.turn(&mut ride, diving(turned), yaw, &tuning);
            let pitch = ride.angle().to_degrees();
            assert!(pitch <= last + 1.0, "tick {tick}: {last} to {pitch}");
            last = pitch;
            turned = (turned + 20.0).min(110.0);
            recovery.step(true, true, DT, &tuning);
        }
        assert!((40.0..55.0).contains(&last), "{last}");
    }

    #[test]
    fn a_recovery_that_ends_early_still_settles_in_the_flight() {
        let tuning = LOCOMOTION.get().suit_recovery;
        let mut recovery = SuitRecovery::new();
        assert!(!recovery.step(true, true, DT, &tuning));
        assert!(recovery.step(false, true, DT, &tuning));
        assert!(recovery.step(false, true, DT, &tuning));
        assert!(!recovery.step(false, false, DT, &tuning));
        // Flight that no recovery led into is left alone.
        assert!(!recovery.step(false, true, DT, &tuning));
    }

    #[test]
    fn a_settle_cut_short_by_a_crash_eases_its_bank_away() {
        let tuning = LOCOMOTION.get().suit_recovery;
        let mut recovery = SuitRecovery::new();
        let mut ride = PitchRide::new();
        let root = diving(0.0);
        for _ in 0..40 {
            recovery.step(true, true, DT, &tuning);
            recovery.turn(&mut ride, root, heading(root), &tuning);
        }
        let held = recovery.bank;
        assert!(held.angle_between(Quat::IDENTITY) > 0.1);
        recovery.step(false, false, DT, &tuning);
        assert!(
            recovery
                .turn(&mut ride, root, heading(root), &tuning)
                .is_none()
        );
        let mut last = held;
        for _ in 0..12 {
            let bank = recovery.left_bank(DT, 0.25);
            assert!(last.angle_between(bank) < 0.12, "{last} to {bank}");
            last = bank;
        }
        assert_eq!(last, Quat::IDENTITY);
    }
}
