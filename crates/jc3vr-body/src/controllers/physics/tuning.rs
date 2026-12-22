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
        self.release.assist.validate()?;
        self.release.weight.validate()?;
        self.release.aim.validate()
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
    /// How much of a throw's help an object takes by its weight.
    pub(crate) weight: ThrowWeight,
    /// How a deliberate throw is bent toward what the player was looking at, so that it lands near
    /// it. Angles are degrees.
    pub(crate) aim: ThrowAim,
}

/// How much a deliberate throw is helped along: a hand in VR feels no weight to throw against and
/// swings slower than an arm throwing a real object, so a throw at the hand's own speed falls short
/// of where the player aimed. A toss, a hand-over, or a drop is left as it is.
///
/// The factor on the hand's share of a release, from one at [`from_mps`](Self::from_mps) to
/// [`gain`](Self::gain) at [`full_mps`](Self::full_mps), before the cap on the hand's share. The
/// speeds are the grip's own, per real second: a long object's middle swings far faster than the
/// hand on its end, and a door barely pushed is no throw.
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
    /// How much of a throw a release from a hand moving at `speed_mps`, per real second, is: zero
    /// for a toss, one for a full throw.
    pub fn effort(&self, speed_mps: f32) -> f32 {
        if !speed_mps.is_finite() || speed_mps <= self.from_mps {
            return 0.0;
        }
        let span = self.full_mps - self.from_mps;
        if span > f32::EPSILON {
            ((speed_mps - self.from_mps) / span).clamp(0.0, 1.0)
        } else {
            1.0
        }
    }

    /// The factor on the hand's share of a release from a hand moving at `speed_mps`, per real
    /// second.
    pub fn factor(&self, speed_mps: f32) -> f32 {
        1.0 + (self.gain - 1.0) * self.effort(speed_mps)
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

/// How much of a throw's help an object takes by its weight.
///
/// An arm throws a grenade far faster than a hand in VR moves with nothing in it, and the help
/// gives that back. It cannot do so with a heavy object, which leaves at the hand's own speed. The
/// help falls between the two weights by their ratio, since a throw's speed does.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ThrowWeight {
    /// The heaviest object that takes all of a throw's help, kilograms: a grenade or a charge.
    pub(crate) light_kg: f32,
    /// The weight from which an object takes none of it, kilograms.
    pub(crate) heavy_kg: f32,
    /// What a gun counts as weighing, kilograms.
    pub(crate) gun_kg: f32,
}

impl ThrowWeight {
    /// The share of a throw's help an object of `mass_kg` takes: one up to
    /// [`light_kg`](Self::light_kg), none from [`heavy_kg`](Self::heavy_kg) or for a mass that is
    /// not a positive number.
    pub(crate) fn share(&self, mass_kg: f32) -> f32 {
        if !mass_kg.is_finite() || mass_kg <= 0.0 {
            return 0.0;
        }
        falling(mass_kg.ln(), self.light_kg.ln(), self.heavy_kg.ln())
    }

    fn validate(&self) -> Result<(), Invalid> {
        positive("release.weight.light_kg", self.light_kg, 1000.0)?;
        range(
            "release.weight.heavy_kg",
            self.heavy_kg,
            self.light_kg,
            1000.0,
        )?;
        positive("release.weight.gun_kg", self.gun_kg, 100.0)
    }
}

/// How a deliberate throw is bent toward what the player was looking at, so that it lands near it.
/// Angles are degrees.
///
/// See [`crate::controllers::physics::release`]. The switch is
/// [`ThrowsConfig::aim_at_gaze`](crate::controllers::physics::release::ThrowsConfig::aim_at_gaze).
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ThrowAim {
    /// The fastest an aimed throw may leave the hand, as a multiple of the hand's own speed, for an
    /// object light enough to take all of a throw's help.
    pub(crate) gain: f32,
    /// How long before the release the player's look is taken from, seconds: before the swing, which
    /// tips the head up and turns it.
    pub(crate) gaze_before_s: f32,
    /// How far to the side of what the player looked at a throw may go and still be bent all the
    /// way to it. An arm crossing the body throws well to the other side of what it aims at.
    pub(crate) aside_full_deg: f32,
    /// How far to the side of it a throw must go to be left alone.
    pub(crate) aside_none_deg: f32,
    /// The furthest target a throw is bent all the way to, metres.
    pub(crate) far_full_m: f32,
    /// The target distance from which a throw is left alone, metres.
    pub(crate) far_none_m: f32,
    /// The nearest target a throw is bent to, metres.
    pub(crate) near_m: f32,
    /// How far from the eyes the look starts, metres: past the hands and what they hold.
    pub(crate) look_from_m: f32,
    /// How far to either side of where the head points the look is searched for a target.
    pub(crate) fan_side_deg: f32,
    /// How far above where the head points it is searched.
    pub(crate) fan_up_deg: f32,
    /// How far below where the head points it is searched.
    pub(crate) fan_down_deg: f32,
    /// How far apart the look is searched. Each halving casts four times the rays.
    pub(crate) fan_step_deg: f32,
    /// How much a degree below where the head points counts against a target, as a share of a degree
    /// to its side, `0..=1`.
    pub(crate) below_share: f32,
    /// How much a degree between a target and the way the hand threw counts against it, as a share
    /// of a degree between it and where the head points, `0..=1`.
    pub(crate) aside_share: f32,
    /// How many degrees off where the head points a target counts as further off for each metre the
    /// throw would miss it by.
    pub(crate) miss_deg_per_m: f32,
    /// How many degrees off where the head points the bare ground there counts as, so that something
    /// standing within that is the target instead.
    pub(crate) ground_deg: f32,
    /// How level a surface may face and still stand up from the ground, as the most upward share of
    /// its normal, `0..=1`.
    pub(crate) upright_max_normal_y: f32,
}

impl ThrowAim {
    /// The share of the bend a throw `aside_deg` to the side of its target takes.
    pub(crate) fn toward(&self, aside_deg: f32) -> f32 {
        falling(aside_deg, self.aside_full_deg, self.aside_none_deg)
    }

    /// The share of the bend a throw at a target `distance_m` away takes.
    pub(crate) fn near(&self, distance_m: f32) -> f32 {
        falling(distance_m, self.far_full_m, self.far_none_m)
    }

    fn validate(&self) -> Result<(), Invalid> {
        range("release.aim.gain", self.gain, 1.0, 5.0)?;
        range("release.aim.gaze_before_s", self.gaze_before_s, 0.0, 2.0)?;
        range(
            "release.aim.aside_full_deg",
            self.aside_full_deg,
            0.0,
            180.0,
        )?;
        range(
            "release.aim.aside_none_deg",
            self.aside_none_deg,
            self.aside_full_deg,
            180.0,
        )?;
        positive("release.aim.far_full_m", self.far_full_m, 100.0)?;
        range(
            "release.aim.far_none_m",
            self.far_none_m,
            self.far_full_m,
            100.0,
        )?;
        nonnegative("release.aim.near_m", self.near_m, 100.0)?;
        nonnegative("release.aim.look_from_m", self.look_from_m, 10.0)?;
        range("release.aim.fan_side_deg", self.fan_side_deg, 0.0, 45.0)?;
        range("release.aim.fan_up_deg", self.fan_up_deg, 0.0, 45.0)?;
        range("release.aim.fan_down_deg", self.fan_down_deg, 0.0, 45.0)?;
        range("release.aim.fan_step_deg", self.fan_step_deg, 1.0, 45.0)?;
        range("release.aim.below_share", self.below_share, 0.0, 1.0)?;
        range("release.aim.aside_share", self.aside_share, 0.0, 1.0)?;
        nonnegative("release.aim.miss_deg_per_m", self.miss_deg_per_m, 90.0)?;
        nonnegative("release.aim.ground_deg", self.ground_deg, 90.0)?;
        range(
            "release.aim.upright_max_normal_y",
            self.upright_max_normal_y,
            0.0,
            1.0,
        )
    }
}

/// One up to `full`, zero from `none`, and between them in proportion.
fn falling(value: f32, full: f32, none: f32) -> f32 {
    if !value.is_finite() || value >= none {
        0.0
    } else if value <= full {
        1.0
    } else {
        (none - value) / (none - full)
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
