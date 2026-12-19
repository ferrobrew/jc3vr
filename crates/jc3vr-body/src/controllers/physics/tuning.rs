//! The physics substrate's tuning, read from the shipped `data/body/physics.toml` ([`PHYSICS`]).

use std::f32::consts::PI;

use jc3vr_core::{
    config::{Invalid, nonnegative, positive, range},
    data::Data,
};
use serde::Deserialize;

jc3vr_core::data_file! {
    /// The physics substrate's tuning file.
    pub static PHYSICS: PhysicsTuning = "body/physics.toml";
}

/// How the hands' physics follows the body, and how fast a thrown or dropped object may leave the
/// hand. Angles are radians, speeds metres per second, and times seconds.
///
/// The physics substrate's tuning file's root. Every key is required and no other is accepted.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PhysicsTuning {
    pub rig: RigTuning,
    pub release: ReleaseTuning,
}

impl Data for PhysicsTuning {
    fn validate(&self) -> Result<(), Invalid> {
        range(
            "rig.unannounced_turn_rad",
            self.rig.unannounced_turn_rad,
            0.0,
            PI,
        )?;
        positive("release.max_hand_mps", self.release.max_hand_mps, 100.0)?;
        positive(
            "release.max_carried_mps",
            self.release.max_carried_mps,
            1_000.0,
        )?;
        range("release.max_age_s", self.release.max_age_s, 0.001, 1.0)?;
        range(
            "release.lever_window_s",
            self.release.lever_window_s,
            0.0,
            1.0,
        )?;
        self.release.assist.validate()
    }
}

/// How the body that carries the hands' physics tells a turn of its own from one the game made.
///
/// The rig that carries the hands.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RigTuning {
    /// How far Rico's facing may turn in one update before it counts as the game turning or placing
    /// him rather than a turn of his own, radians. Wider than any smooth turn makes in an update.
    ///
    /// The turn of the body's facing between two of a reader's ticks, with no event of the mod's
    /// ([`crate::controllers::physics::rig`]).
    pub(crate) unannounced_turn_rad: f32,
}

/// How fast anything a hand lets go of, thrown or dropped, may leave the hand.
///
/// What everything a hand lets go of leaves with ([`crate::controllers::physics::release`]).
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReleaseTuning {
    /// The fastest a throw leaves the hand, not counting the player's own movement, metres per
    /// second. Guards against tracking glitches.
    ///
    /// Metres per real second: the hand's own share of a release. The player's movement it carries
    /// is not counted.
    pub max_hand_mps: f32,
    /// The fastest of the player's own movement a throw or a drop carries, metres per second: past
    /// the game's fastest jets, so only a bad reading is cut.
    pub(crate) max_carried_mps: f32,
    /// The oldest the body's and the hand's motion may be for a throw to use it, seconds.
    ///
    /// The oldest the rig's motion, the controller's publication, and the hand's latest sample may
    /// be for a release to use them.
    pub(crate) max_age_s: f32,
    /// How far back the hand's history is searched for where the hand held the released point,
    /// seconds. The point is read a few frames before the newest reading of the hand, and the hand
    /// moves on meanwhile.
    ///
    /// The grip the released point's lever is measured from is the history's reading nearest the
    /// point within this long of the newest. Taken from the newest reading instead, a swing at
    /// 5 m/s reads 0.2 to 0.35 m of travel as the lever, and the wrist's turn on it tilts the throw
    /// by tens of degrees.
    pub(crate) lever_window_s: f32,
    /// How much a deliberate throw is helped along.
    pub assist: ThrowAssist,
}

/// How much a deliberate throw is helped along: a hand in VR feels no weight to throw against and
/// swings slower than an arm throwing a real object, so a throw at the hand's own speed falls short
/// of where the player aimed. A toss, a hand-over, or a drop is left as it is.
///
/// The factor on the hand's share of a release, from one at [`from_mps`](Self::from_mps) to
/// [`gain`](Self::gain) at [`full_mps`](Self::full_mps), per real second, before the cap on the
/// hand's share.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ThrowAssist {
    /// How much faster a full throw leaves the hand than the hand moved.
    pub gain: f32,
    /// The hand's speed below which a release is not helped, metres per second: a toss or a drop.
    pub from_mps: f32,
    /// The hand's speed from which a release is helped in full, metres per second.
    pub full_mps: f32,
}

impl ThrowAssist {
    /// The factor on a hand's share moving at `speed_mps`, per real second.
    pub fn factor(&self, speed_mps: f32) -> f32 {
        if !speed_mps.is_finite() || speed_mps <= self.from_mps {
            return 1.0;
        }
        let span = self.full_mps - self.from_mps;
        let t = if span > f32::EPSILON {
            ((speed_mps - self.from_mps) / span).clamp(0.0, 1.0)
        } else {
            1.0
        };
        1.0 + (self.gain - 1.0) * t
    }

    fn validate(&self) -> Result<(), Invalid> {
        range("release.assist.gain", self.gain, 1.0, 3.0)?;
        nonnegative("release.assist.from_mps", self.from_mps, 100.0)?;
        range(
            "release.assist.full_mps",
            self.full_mps,
            self.from_mps,
            100.0,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shipped_file_loads_and_validates() {
        assert_eq!(PHYSICS.get().validate(), Ok(()));
    }

    #[test]
    fn a_toss_is_left_alone_and_a_throw_is_helped_up_to_the_gain() {
        let assist = ThrowAssist {
            gain: 1.4,
            from_mps: 2.0,
            full_mps: 4.0,
        };
        assert_eq!(assist.factor(1.0), 1.0);
        assert_eq!(assist.factor(2.0), 1.0);
        assert!((assist.factor(3.0) - 1.2).abs() < 1e-6);
        assert!((assist.factor(4.0) - 1.4).abs() < 1e-6);
        assert!((assist.factor(9.0) - 1.4).abs() < 1e-6);
        assert_eq!(assist.factor(f32::NAN), 1.0);
    }
}
