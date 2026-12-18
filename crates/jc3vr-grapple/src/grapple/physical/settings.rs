//! The grapple's settings a player sets, `controllers.grapple` ([`GRAPPLE_CONFIG`]). Its tuning is
//! in [`crate::grapple::tuning::GRAPPLE`].

use jc3vr_core::config::ConfigSlot;
use serde::{Deserialize, Serialize};

/// The grapple's settings, at `controllers.grapple` in the settings file; the payload binds the
/// slot at startup.
pub static GRAPPLE_CONFIG: ConfigSlot<GrappleConfig> = ConfigSlot::new("controllers.grapple");

/// The grapple's switches. Each acts only under the controller scheme, and each is on by default.
#[derive(Copy, Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GrappleConfig {
    /// With the boost wingsuit, the turn stick boosts a locked swing in bursts of the suit's
    /// thrusters instead of turning ([`crate::grapple::physical::lock`]).
    pub swing_boost: bool,
    /// Jumping or falling while holding the grapple button on a tether's first end, still on the
    /// wrist, stiffens the line into a swing at its length; off, the line stays the game's until
    /// the second end is fired.
    pub tether_swing: bool,
}

impl GrappleConfig {
    pub const fn new() -> Self {
        Self {
            swing_boost: true,
            tether_swing: true,
        }
    }
}

impl Default for GrappleConfig {
    fn default() -> Self {
        Self::new()
    }
}
