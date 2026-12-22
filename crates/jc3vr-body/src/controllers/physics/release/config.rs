//! The throws' settings, `controllers.throws`.

use jc3vr_core::config::ConfigSlot;
use serde::{Deserialize, Serialize};

/// The throws' settings, at `controllers.throws` in the settings file; the payload binds the slot at
/// startup.
pub static THROWS_CONFIG: ConfigSlot<ThrowsConfig> = ConfigSlot::new("controllers.throws");

/// How what a hand throws is helped along (see [`crate::controllers::physics::release`]). The
/// tuning is [`ThrowAim`](crate::controllers::physics::tuning::ThrowAim).
#[derive(Copy, Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ThrowsConfig {
    /// Bend a deliberate throw onto the arc that reaches what the player was looking at. Off, a
    /// throw is only sped up a little, along the hand's own direction.
    pub aim_at_gaze: bool,
}

impl ThrowsConfig {
    pub const fn new() -> Self {
        Self { aim_at_gaze: true }
    }
}

impl Default for ThrowsConfig {
    fn default() -> Self {
        Self::new()
    }
}
