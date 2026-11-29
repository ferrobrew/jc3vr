//! The physics substrate's tuning, read from the shipped `data/body/physics.toml` ([`PHYSICS`]).

use std::f32::consts::PI;

use jc3vr_core::{
    config::{Invalid, positive, range},
    tuning::Tuning,
};
use serde::Deserialize;

jc3vr_core::tuning_file! {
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

impl Tuning for PhysicsTuning {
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
        range("release.max_age_s", self.release.max_age_s, 0.001, 1.0)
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
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shipped_file_loads_and_validates() {
        assert_eq!(PHYSICS.get().validate(), Ok(()));
    }
}
