//! The grenade throw's and the catch's tuning, read from the shipped `data/weapons/grenade.toml`
//! ([`GRENADE`]): the hold, the fuse warning, the catch, the pin, and the locker's reach.

use glam::Vec3;
use jc3vr_body::tuning::Millis;
use jc3vr_core::{
    config::{Invalid, nonnegative, positive, range, vec3},
    data::Data,
};
use jc3vr_view::controllers::overlay::primitive::Rgba;
use serde::Deserialize;

use crate::controllers::weapons::in_hand::HoldPlacement;

jc3vr_core::data_file! {
    /// The grenades' tuning file.
    pub static GRENADE: GrenadeTuning = "weapons/grenade.toml";
}

/// How grenades are held, primed, thrown, and caught.
///
/// The root covers the physical grenade throw, its hold, its release, its fuse warning, its pin,
/// and the catch. Colours are red, green, blue, and alpha from zero to one.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GrenadeTuning {
    /// Where a held grenade sits in the hand: upright in the fist, the lever against the palm.
    ///
    /// The placement ([`HoldPlacement`]) is derived from the grenade's model (the grenade weapon's
    /// projectile model): the origin is the middle of the round body, the
    /// body runs along the model's +Y up to the fuse head, and the lever lies down the body's +Z
    /// side. Upright in the fist, the model's +Y runs up the finger tube (the grip's -Z) and its
    /// +Z, the lever, into the palm (the right grip's +X). The body's centre is a body radius
    /// (3.4 cm) and a little out of the palm, level with the middle of the palm
    /// along the hand, and a little toward the little finger so that the fuse head clears the top
    /// of the fist.
    pub hold: HoldPlacement,
    /// The ring and ticks that warn of a live grenade's fuse running down in the hand.
    pub warning: WarningTuning,
    /// How live grenades thrown near the player are caught.
    pub catch: CatchTuning,
    /// How the held grenade's pin is pulled, by the other hand or with the teeth.
    pub pin: PinTuning,
    /// How grenades are taken from a weapon locker.
    pub locker: LockerTuning,
    /// How the grenades and C4 charges in the hands are drawn.
    ///
    /// The render-time placement of the held explosives ([`crate::controllers::weapons::in_hand`]).
    pub held: HeldTuning,
    /// How long a grenade throw waits on the game before it is given up.
    ///
    /// The native throw's beacon: how long its gesture waits before it is dropped.
    pub(crate) beacon: BeaconTuning,
    /// How grenades lying in the world are replaced with ones a hand can pick up.
    pub(crate) world: WorldTuning,
}

impl Data for GrenadeTuning {
    fn validate(&self) -> Result<(), Invalid> {
        hold_placement("hold", &self.hold)?;
        self.warning.validate()?;
        self.catch.validate()?;
        self.pin.validate()?;
        positive("locker.reach_m", self.locker.reach_m, 1.0)?;
        self.held
            .registration_ms
            .validate("held.registration_ms", 10_000)?;
        self.beacon
            .grip_wait_ms
            .validate("beacon.grip_wait_ms", 60_000)?;
        self.beacon
            .body_wait_ms
            .validate("beacon.body_wait_ms", 60_000)?;
        if !(1..=1000).contains(&self.world.max_retry_ticks) {
            return Err(Invalid(format!(
                "world.max_retry_ticks must be in [1, 1000], got {}",
                self.world.max_retry_ticks
            )));
        }
        Ok(())
    }
}

/// How long a grenade throw waits on the game before it is given up.
///
/// The native throw's beacon (see [`crate::controllers::weapons::grenade`]).
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BeaconTuning {
    /// How long a throw waits for the hand to close on the grenade before it is given up.
    pub(crate) grip_wait_ms: Millis,
    /// How long a throw waits for the thrown grenade to appear in the world before it is given up.
    ///
    /// The wait is for the thrown actor's physics body.
    pub(crate) body_wait_ms: Millis,
}

/// How grenades lying in the world are replaced with ones a hand can pick up.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorldTuning {
    /// How many ticks a failed replacement is retried before the grenade is left as the game's
    /// ordinary pickup.
    pub(crate) max_retry_ticks: u32,
}

/// How the grenades and C4 charges in the hands are drawn.
///
/// The render-time placement of the explosives a hand holds
/// ([`crate::controllers::weapons::in_hand`]).
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HeldTuning {
    /// How long a held explosive keeps being drawn in the hand without an update. A little longer
    /// than a tick.
    ///
    /// This is how long the explosive's registration stays current without a refresh.
    pub(crate) registration_ms: Millis,
}

/// The fuse warning: a ring at the hand holding a live grenade that grows and turns urgent, and
/// ticks that speed up, as the fuse runs down.
///
/// Each value that changes with the fuse is given when the fuse is lit and grows by its growth as
/// the fuse runs out ([`crate::controllers::weapons::grenade::warning::fuse_urgency`]). The ticks start when
/// the pin is pulled.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WarningTuning {
    /// The gap between warning ticks when the fuse is lit and when it is about to run out, seconds.
    pub interval_s: [f32; 2],
    /// The ring's size in the world when the fuse is lit, metres.
    pub(crate) ring_size_m: f32,
    /// How much the ring grows by the time the fuse runs out, metres.
    pub(crate) ring_size_growth_m: f32,
    /// The ring's thickness when the fuse is lit, as a share of its radius.
    pub ring_thickness: f32,
    /// How much the ring thickens by the time the fuse runs out, as a share of its radius.
    pub(crate) ring_thickness_growth: f32,
    /// The ring's colour when the fuse is lit.
    pub(crate) calm_rgba: Rgba,
    /// The ring's colour when the fuse is about to run out.
    pub(crate) urgent_rgba: Rgba,
    /// The ring's opacity where something is in front of it, as a share of its colour's.
    pub occluded_alpha: f32,
    /// How long one tick's ring stays up when it is not drawn again.
    pub ttl_ms: u64,
}

impl WarningTuning {
    fn validate(&self) -> Result<(), Invalid> {
        let [lit, out] = self.interval_s;
        positive("warning.interval_s[0]", lit, 10.0)?;
        positive("warning.interval_s[1]", out, 10.0)?;
        positive("warning.ring_size_m", self.ring_size_m, 1.0)?;
        nonnegative("warning.ring_size_growth_m", self.ring_size_growth_m, 1.0)?;
        range("warning.ring_thickness", self.ring_thickness, 0.0, 1.0)?;
        range(
            "warning.ring_thickness_growth",
            self.ring_thickness_growth,
            0.0,
            1.0 - self.ring_thickness,
        )?;
        for (key, colour) in [
            ("warning.calm_rgba", self.calm_rgba),
            ("warning.urgent_rgba", self.urgent_rgba),
        ] {
            for (channel, value) in ["r", "g", "b", "a"].iter().zip(colour) {
                range(&format!("{key}.{channel}"), value, 0.0, 1.0)?;
            }
        }
        range("warning.occluded_alpha", self.occluded_alpha, 0.0, 1.0)?;
        if self.ttl_ms == 0 {
            return Err(Invalid("warning.ttl_ms must be positive, got 0".to_owned()));
        }
        Ok(())
    }
}

/// Catching a live grenade near the player and throwing it on.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CatchTuning {
    /// How near a live grenade a hand must come to catch it. Larger than a pouch's reach, because a
    /// flying grenade moves several centimetres between ticks.
    pub radius_m: f32,
    /// How far from the player a live grenade may be and still be caught.
    pub range_m: f32,
    /// How long after the player throws a grenade before it can be caught, so the throwing hand does
    /// not take it straight back.
    pub(crate) own_grace_s: f32,
    /// The fastest a caught grenade is pulled into the hand.
    pub(crate) max_carry_mps: f32,
}

impl CatchTuning {
    fn validate(&self) -> Result<(), Invalid> {
        positive("catch.radius_m", self.radius_m, 1.0)?;
        positive("catch.range_m", self.range_m, 50.0)?;
        nonnegative("catch.own_grace_s", self.own_grace_s, 10.0)?;
        positive("catch.max_carry_mps", self.max_carry_mps, 200.0)
    }
}

/// How the held grenade's pin is pulled, by the other hand or with the teeth.
///
/// See the grenade's `pin` module.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PinTuning {
    /// How near the pin the other hand must come to pull it, metres at the player's scale. Larger
    /// than the ring, so reaching for the top of the grenade is enough.
    ///
    /// It is larger than the ring so that a hand reaching for the top of the grenade takes the pin
    /// without aiming for it, and smaller than the grenade's own reach (the hold's
    /// [`handle_radius_m`](crate::controllers::weapons::hold::tuning::HoldTuning::handle_radius_m)),
    /// so that a hand closing on the grenade's body still takes the grenade.
    pub radius_m: f32,
    /// How long the pin must stay at the mouth before the teeth take it. Longer than a grenade
    /// passing the face takes.
    ///
    /// With the other hand occupied the teeth pull the pin then. With it free, they have the pin
    /// and wait for the grenade to be yanked away ([`yank_mps`](Self::yank_mps)).
    pub(crate) teeth_dwell_s: f32,
    /// How fast the grenade must be pulled away from the mouth, once the teeth have the pin, to
    /// pull it, metres per second at the player's scale.
    ///
    /// The speed is of the pin away from the mouth, relative to the head. A hand moves slowly
    /// while it holds still at the mouth, so a small value separates a held grenade from a yank.
    pub(crate) yank_mps: f32,
    /// How long after the pin leaves the mouth the teeth still take a yank, seconds. Past it the
    /// teeth let go of the pin.
    pub(crate) yank_window_s: f32,
    /// Where the mouth is relative to the eyes, metres: -Z forward and +Y up.
    ///
    /// The head's frame has its origin at the eye midpoint.
    pub(crate) mouth_in_head_m: Vec3,
    /// How near the mouth the pin must come for the teeth to take it.
    pub(crate) mouth_radius_m: f32,
    /// How near the mouth a pin that never reaches it must pass for the log to note the near miss,
    /// metres. It changes nothing the teeth do.
    ///
    /// A diagnostic: a grenade brought to the face but held too low or too far out shows in the
    /// log with the nearest its pin came ([`Approach`](crate::controllers::weapons::grenade::pin::Approach)).
    /// At least [`mouth_radius_m`](Self::mouth_radius_m).
    pub(crate) near_miss_m: f32,
}

impl PinTuning {
    fn validate(&self) -> Result<(), Invalid> {
        positive("pin.radius_m", self.radius_m, 1.0)?;
        positive("pin.teeth_dwell_s", self.teeth_dwell_s, 10.0)?;
        positive("pin.yank_mps", self.yank_mps, 50.0)?;
        positive("pin.yank_window_s", self.yank_window_s, 5.0)?;
        vec3("pin.mouth_in_head_m", self.mouth_in_head_m, 1.0)?;
        positive("pin.mouth_radius_m", self.mouth_radius_m, 1.0)?;
        range(
            "pin.near_miss_m",
            self.near_miss_m,
            self.mouth_radius_m,
            1.0,
        )
    }
}

/// How grenades are taken from a weapon locker.
///
/// See the grenade's `locker` module.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LockerTuning {
    /// How near a locker's grenade a hand must come to take it.
    pub reach_m: f32,
}

/// Check a hold placement read from a tuning file at `name`: its offset within a metre of the
/// grip, and its axes the columns of a rotation (unit length, at right angles, and right-handed).
pub(crate) fn hold_placement(name: &str, hold: &HoldPlacement) -> Result<(), Invalid> {
    vec3(&format!("{name}.offset_m"), hold.offset_m, 1.0)?;
    let [x, y, z] = hold.axes;
    for (index, axis) in hold.axes.iter().enumerate() {
        vec3(&format!("{name}.axes[{index}]"), *axis, 1.0)?;
    }
    let rotation = (x.length() - 1.0).abs() < AXIS_TOLERANCE
        && (y.length() - 1.0).abs() < AXIS_TOLERANCE
        && x.dot(y).abs() < AXIS_TOLERANCE
        && x.cross(y).distance(z) < AXIS_TOLERANCE;
    if !rotation {
        return Err(Invalid(format!(
            "{name}.axes must be the columns of a rotation (unit, at right angles, right-handed), \
             got {x}, {y}, {z}"
        )));
    }
    Ok(())
}

/// How far a hold's axes may be from a rotation's, for the rounding of a hand-written file.
const AXIS_TOLERANCE: f32 = 1e-3;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shipped_file_loads_and_validates() {
        assert_eq!(GRENADE.get().validate(), Ok(()));
    }

    #[test]
    fn a_hold_whose_axes_are_not_a_rotation_is_refused() {
        let mirrored = HoldPlacement {
            axes: [Vec3::X, Vec3::Y, Vec3::NEG_Z],
            ..GRENADE.get().hold
        };
        assert!(hold_placement("hold", &mirrored).is_err());
        assert_eq!(hold_placement("hold", &GRENADE.get().hold), Ok(()));
    }
}
