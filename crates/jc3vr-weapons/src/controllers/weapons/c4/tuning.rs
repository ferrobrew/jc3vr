//! The C4 throw's, the press's, and the detonator's tuning, read from the shipped `data/weapons/c4.toml`
//! ([`C4`]).

use glam::Vec3;
use jc3vr_core::{
    config::{Invalid, nonnegative, positive},
    data::Data,
};
use serde::Deserialize;

use crate::controllers::weapons::{grenade::tuning::hold_placement, in_hand::HoldPlacement};

jc3vr_core::data_file! {
    /// The C4's tuning file.
    pub static C4: C4Tuning = "weapons/c4.toml";
}

/// How C4 charges are held, stuck onto surfaces, taken back, and detonated.
///
/// The root covers the throw of a charge from the C4 pouch (see
/// [`crate::controllers::weapons::c4`]), the press onto a surface, the placed charges, the
/// detonation, and the detonator. The pouch itself is placed with the others
/// ([`PouchTuning`](crate::controllers::weapons::volumes::PouchTuning)).
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct C4Tuning {
    /// Where a held charge sits in the hand: flat on the palm, its sticky face looking out.
    ///
    /// The placement ([`HoldPlacement`]) is derived from the C4 weapon's in-hand model: a flat square brick lying in the model's XZ plane, centred on its
    /// origin there, whose origin is at the sticking (bottom) face and whose top face is
    /// [`CHARGE_TOP_M`] up the model's +Y. The top face lies on the palm, a little out of it, so
    /// the model's +Y points into the palm (the right grip's +X) and the sticking face looks out of
    /// the hand, at a surface the charge is pressed onto. The brick's sides run up the finger tube
    /// (the model's +Z along the grip's -Z) and along the hand; it is centred on the middle of the
    /// palm.
    pub hold: HoldPlacement,
    /// Where the detonator sits in the hand: upright in the fist, like a pistol grip.
    ///
    /// The placement ([`HoldPlacement`]) is derived from the trigger model's bounds: an upright cylinder about 3.3 cm across and
    /// 8.8 cm long, standing on its origin along the model's +Y. It stands up the fist as a pistol grip does,
    /// its +Y along the grip's -Z, toward the thumb, centred on the grip's origin, the middle of
    /// the closed hand.
    pub(crate) detonator_hold: HoldPlacement,
    /// How a held charge sticks when pressed onto a surface.
    pub stick: StickTuning,
    /// How a hand takes a placed charge back.
    pub placed: PlacedTuning,
    /// How a trigger press sets off the placed charges.
    pub(crate) detonation: DetonationTuning,
    /// How a charge chosen on the weapon wheel is handled.
    pub(crate) wheel: WheelTuning,
}

impl Data for C4Tuning {
    fn validate(&self) -> Result<(), Invalid> {
        hold_placement("hold", &self.hold)?;
        hold_placement("detonator_hold", &self.detonator_hold)?;
        self.stick.validate()?;
        self.placed.validate()?;
        self.detonation.validate()?;
        self.wheel.validate()
    }
}

/// How far the in-hand model's top face is from its origin along its +Y, metres.
pub(crate) const CHARGE_TOP_M: f32 = 0.029;

/// The middle of the charge in its in-hand model's frame, metres: where the surface probes start.
pub(crate) const CHARGE_CENTRE_M: Vec3 = Vec3::new(0.0, CHARGE_TOP_M / 2.0, 0.0);

/// How a held charge sticks when pressed onto a surface.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StickTuning {
    /// How close a surface must be to the held charge's centre to count as touching it. About half
    /// the charge's thickness.
    pub(crate) contact_m: f32,
    /// How far off the surface the charge is placed before it is pushed onto it, metres.
    pub(crate) standoff_m: f32,
    /// How fast the charge is pushed onto the surface to stick it.
    ///
    /// The charge's own collision is what sticks it there.
    pub(crate) push_mps: f32,
    /// How long after a charge comes out of the pouch before it can stick, so it does not stick to
    /// the player's own body on the way out.
    pub(crate) after_prime_s: f32,
    /// How close a surface must be for the held charge to preview where it would stick.
    pub(crate) preview_m: f32,
}

impl StickTuning {
    fn validate(&self) -> Result<(), Invalid> {
        positive("stick.contact_m", self.contact_m, 1.0)?;
        nonnegative("stick.standoff_m", self.standoff_m, 1.0)?;
        positive("stick.push_mps", self.push_mps, 50.0)?;
        nonnegative("stick.after_prime_s", self.after_prime_s, 10.0)?;
        positive("stick.preview_m", self.preview_m, 5.0)
    }
}

/// How a hand takes a placed charge back.
///
/// See [`placed`].
///
/// [`placed`]: mod@crate::controllers::weapons::c4::placed
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlacedTuning {
    /// How near a placed charge a hand must come to take it back. About the charge's size, with some
    /// slack for the drawn hand.
    pub radius_m: f32,
    /// How near the player a placed charge must be to be considered for taking back. Kept beyond any
    /// reach.
    ///
    /// Only the few charges a hand might take are carried into the cockpit frame.
    pub(crate) offer_range_m: f32,
}

impl PlacedTuning {
    fn validate(&self) -> Result<(), Invalid> {
        positive("placed.radius_m", self.radius_m, 1.0)?;
        positive("placed.offer_range_m", self.offer_range_m, 50.0)
    }
}

/// How a trigger press sets off the placed charges, from the detonator or from a hand holding a
/// charge.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct DetonationTuning {
    /// How long a trigger press waits for the detonation to start before giving up. Long enough for
    /// Rico to finish whatever he is doing that blocks it.
    pub timeout_s: f32,
    /// How long after the weapon accepts a detonation the game has to start playing the detonate
    /// act before it is given up.
    ///
    /// An accepted act keeps its pressing hand and hides the game's own detonator model while it
    /// waits; past this the act is dropped even though it never played.
    pub(crate) act_start_s: f32,
    /// How long charges count as already going off after a detonation starts. A charge still there
    /// afterwards can be set off again with another press.
    ///
    /// It covers the detonate act's lead-in and the charges' own timers.
    pub(crate) in_flight_s: f32,
}

impl DetonationTuning {
    fn validate(&self) -> Result<(), Invalid> {
        positive("detonation.timeout_s", self.timeout_s, 10.0)?;
        positive("detonation.act_start_s", self.act_start_s, 10.0)?;
        positive("detonation.in_flight_s", self.in_flight_s, 30.0)
    }
}

/// How a charge chosen on the weapon wheel is handled.
///
/// See [`crate::controllers::weapons::c4::wheel`].
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct WheelTuning {
    /// How long the game's planting mode has to end after the wheel is left before the chosen charge
    /// is forgotten.
    pub(crate) leave_timeout_s: f32,
}

impl WheelTuning {
    fn validate(&self) -> Result<(), Invalid> {
        positive("wheel.leave_timeout_s", self.leave_timeout_s, 30.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shipped_file_loads_and_validates() {
        assert_eq!(C4.get().validate(), Ok(()));
    }
}
