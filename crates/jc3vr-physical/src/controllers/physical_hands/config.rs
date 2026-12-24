//! The physical hands' settings.

use jc3vr_core::config::ConfigSlot;
use serde::{Deserialize, Serialize};

use crate::controllers::physical_hands::{
    collider_view::ColliderViewConfig, grab_view::GrabViewConfig,
};

/// The physical hands' settings, at `controllers.physical_hands` in the settings file; the payload
/// binds the slot at startup.
pub static PHYSICAL_HANDS_CONFIG: ConfigSlot<PhysicalHandsConfig> =
    ConfigSlot::new("controllers.physical_hands");

/// The physical hands (see [`crate::controllers::physical_hands`]). They act only under the
/// controller scheme, on foot on the ground or falling, and for a hand that holds nothing. Their
/// tuning is the shipped
/// [`PHYSICAL_HANDS`](crate::controllers::physical_hands::tuning::PHYSICAL_HANDS).
#[derive(Copy, Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PhysicalHandsConfig {
    /// The collider view: the physics world's bodies near the player drawn in the overlay, a
    /// diagnostic.
    pub collider_view: ColliderViewConfig,
    /// The grab view: what the grip and the reach saw drawn in the overlay around the hands, a
    /// diagnostic.
    pub grab_view: GrabViewConfig,
    /// Whether a hand lets go of what it holds when the player comes down on it, so that the
    /// player stands on it instead of sinking through (see
    /// [`carry_collision`](crate::controllers::physical_hands::carry_collision)). On by default.
    pub landing_release: bool,
    /// Whether a jump pressed while the hands climb a wall, with no ledge's top in hand, pushes the
    /// player off it: the hands let go and the player springs out from the wall and up, into the
    /// game's own fall (see [`climb`](crate::controllers::physical_hands::climb)). Off, the press
    /// does nothing. On by default.
    pub climb_push_off: bool,
    /// Whether an empty hand catches a ledge or a wall while the grapple carries the player, reeling
    /// in or on a locked line, which lets go of the line and climbs from there. On by default.
    pub climb_from_line: bool,
}

impl PhysicalHandsConfig {
    pub const fn new() -> Self {
        Self {
            collider_view: ColliderViewConfig::new(),
            grab_view: GrabViewConfig::new(),
            landing_release: true,
            climb_push_off: true,
            climb_from_line: true,
        }
    }
}

impl Default for PhysicalHandsConfig {
    fn default() -> Self {
        Self::new()
    }
}
