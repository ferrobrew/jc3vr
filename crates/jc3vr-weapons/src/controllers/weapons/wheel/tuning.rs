//! The weapon wheel's tuning, a section of the inventory's tuning file
//! ([`INVENTORY`](crate::controllers::weapons::inventory::tuning::INVENTORY)'s `wheel`). Whether
//! the wheel acts at all is a setting
//! ([`WheelConfig`](crate::controllers::weapons::wheel::config::WheelConfig)).

use jc3vr_body::tuning::Millis;
use jc3vr_core::config::{Invalid, positive, range};
use serde::Deserialize;

/// How the weapon wheel opens and how the hand steers it.
///
/// See [`crate::controllers::weapons::wheel`].
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WheelTuning {
    /// How far the weapon wheel stick must be pushed to open the wheel, from zero to one.
    pub(crate) stick_open: f32,
    /// How far the weapon wheel stick must stay pushed to keep the wheel open, from zero to one.
    /// Below the opening push, so a push held near it does not flicker.
    ///
    /// It must stay below [`stick_open`](Self::stick_open).
    pub(crate) stick_release: f32,
    /// How far the hand must turn from where the wheel opened to leave the centre and choose an arm,
    /// degrees. The hand chooses an arm by pointing toward it.
    pub(crate) point_leave_deg: f32,
    /// How near where the wheel opened the hand must turn back to return to the centre, degrees.
    /// Below the turn that leaves it.
    ///
    /// It must stay below [`point_leave_deg`](Self::point_leave_deg).
    pub(crate) point_return_deg: f32,
    /// How far past the line between two arms the hand must go before the other arm is chosen,
    /// degrees around the wheel.
    pub hysteresis_deg: f32,
    /// How many ticks a cancelled wheel keeps clearing the game's pending choice, so a held button
    /// is not picked up late.
    ///
    /// The cancel clears the release's own tick and the next few, in case the game read a slot-select input that was still held on its next
    /// update and recorded it again.
    pub(crate) cancel_ticks: u32,
    /// How long the wheel's cross keeps its last point without an update. A few ticks, so a stalled
    /// tick stops moving the cross.
    pub(crate) open_ttl_ms: Millis,
    /// How long the wheel's cross stays after the wheel closes: the length of its hide animation.
    pub(crate) linger_ms: Millis,
}

impl WheelTuning {
    pub(crate) fn validate(&self) -> Result<(), Invalid> {
        range("wheel.stick_open", self.stick_open, 0.05, 1.0)?;
        range(
            "wheel.stick_release",
            self.stick_release,
            0.0,
            self.stick_open,
        )?;
        positive("wheel.point_leave_deg", self.point_leave_deg, 90.0)?;
        range(
            "wheel.point_return_deg",
            self.point_return_deg,
            0.0,
            self.point_leave_deg,
        )?;
        range("wheel.hysteresis_deg", self.hysteresis_deg, 0.0, 44.0)?;
        if !(1..=100).contains(&self.cancel_ticks) {
            return Err(Invalid(format!(
                "wheel.cancel_ticks must be in [1, 100], got {}",
                self.cancel_ticks
            )));
        }
        self.open_ttl_ms.validate("wheel.open_ttl_ms", 5_000)?;
        self.linger_ms.validate("wheel.linger_ms", 5_000)
    }
}
