//! The roomscale's tuning, read from the shipped `data/locomotion/roomscale.toml` ([`ROOMSCALE`]): the
//! automatic posture's detection and the seated crouch, the seated eye reference, the crouch's
//! hysteresis, the comfort fade's timing, the seat fade's hold, the stick's deflection that counts
//! as moving, and the driver's view correction's ease.

use jc3vr_core::{
    config::{Invalid, nonnegative, positive, range},
    tuning::Tuning,
};
use serde::Deserialize;

use crate::controllers::roomscale::{
    fade::FadeTuning, posture::AutoPostureTuning, seated::SeatedReferenceTuning,
};

jc3vr_core::tuning_file! {
    /// The roomscale's tuning file.
    pub static ROOMSCALE: RoomscaleTuning = "locomotion/roomscale.toml";
}

/// How the player's real height, posture, and movement about the room carry over to Rico, and
/// how the view fades and settles. Fractions, shares, and stick pushes run from 0 to 1.
///
/// The roomscale tuning file's root. Units follow the key's suffix: metres (`_m`), seconds (`_s`),
/// and metres per second (`_mps`).
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RoomscaleTuning {
    pub posture: AutoPostureTuning,
    pub seated: SeatedReferenceTuning,
    pub crouch: CrouchTuning,
    pub fade: FadeTuning,
    pub seat: SeatTuning,
    /// How far the move stick must be pushed, from 0 to 1, for Rico to count as moving when the
    /// body decides how to turn with the head.
    ///
    /// The move stick past this deflection moves the body, for the yaw's deadzone.
    pub(crate) moving_stick: f32,
    pub driving_view: DrivingViewTuning,
}

impl Tuning for RoomscaleTuning {
    fn validate(&self) -> Result<(), Invalid> {
        let p = &self.posture;
        nonnegative("posture.stand_after_s", p.stand_after_s, 600.0)?;
        nonnegative("posture.sit_after_s", p.sit_after_s, 600.0)?;
        nonnegative("posture.seated_crouch_drop_m", p.seated_crouch_drop_m, 2.0)?;
        range(
            "posture.seated_eye_fraction",
            p.seated_eye_fraction,
            0.1,
            1.0,
        )?;
        nonnegative("posture.min_eye_gap_m", p.min_eye_gap_m, 1.0)?;
        range("posture.sit_fraction", p.sit_fraction, 0.0, 1.0)?;
        range(
            "posture.stand_fraction",
            p.stand_fraction,
            p.sit_fraction,
            1.0,
        )?;
        range(
            "posture.floor_margin_fraction",
            p.floor_margin_fraction,
            0.0,
            1.0,
        )?;
        nonnegative("posture.steady_band_m", p.steady_band_m, 1.0)?;

        let s = &self.seated;
        range("seated.window_s", s.window_s, 10.0, 3600.0)?;
        nonnegative("seated.rate_mps", s.rate_mps, 1.0)?;
        nonnegative("seated.deadband_m", s.deadband_m, 1.0)?;
        range("seated.settle_fraction", s.settle_fraction, 0.0, 1.0)?;
        positive("seated.max_step_s", s.max_step_s, 10.0)?;

        let c = &self.crouch;
        nonnegative("crouch.enter_drop_m", c.enter_drop_m, 2.0)?;
        range("crouch.exit_drop_m", c.exit_drop_m, 0.0, c.enter_drop_m)?;

        nonnegative("fade.out_s", self.fade.out_s, 10.0)?;
        nonnegative("fade.in_s", self.fade.in_s, 10.0)?;
        nonnegative("seat.fade_hold_s", self.seat.fade_hold_s, 10.0)?;
        range("moving_stick", self.moving_stick, 0.0, 1.0)?;
        nonnegative("driving_view.blend_s", self.driving_view.blend_s, 10.0)
    }
}

/// How far the player's head must drop for Rico to crouch, and rise for him to stand again.
///
/// The crouch's hysteresis on the head's drop
/// ([`crate::controllers::roomscale::crouch::CrouchTracker`]).
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CrouchTuning {
    /// How far the head must drop below standing eye height for Rico to crouch, metres at Rico's
    /// scale.
    ///
    /// The crouch decides the character's capsule and the readouts.
    pub(crate) enter_drop_m: f32,
    /// How far below standing eye height the head must come back up to for Rico to stand again,
    /// metres at Rico's scale. Keep it at most the crouch's drop.
    ///
    /// At most the entry depth, so the hysteresis never inverts.
    pub(crate) exit_drop_m: f32,
}

/// How the view behaves while Rico gets into or out of a vehicle seat.
///
/// The seat transitions ([`crate::controllers::roomscale::seat`]).
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SeatTuning {
    /// How long the view stays dark after Rico settles into a seat, when seat changes fade, so the
    /// view settles before it clears, seconds.
    ///
    /// Applies under
    /// [`SeatTransition::Fade`](crate::controllers::roomscale::config::SeatTransition::Fade), from
    /// the moment the seat locks.
    pub(crate) fade_hold_s: f32,
}

/// How the driver's view eases to its standard place behind the wheel.
///
/// The driver's view correction ([`crate::controllers::facts::driving`]).
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DrivingViewTuning {
    /// How long the driver's view takes to ease to a new place, seconds.
    pub blend_s: f32,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shipped_file_loads_and_validates() {
        assert_eq!(ROOMSCALE.get().validate(), Ok(()));
    }
}
