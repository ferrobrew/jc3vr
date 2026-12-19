//! The stick locomotion's settings: the stick's direction frame, its velocity integrator's switch
//! ([`StickConfig`]), and the authored motions Rico skips ([`SkipsConfig`]), under
//! `controllers.locomotion`.

use jc3vr_core::config::ConfigSlot;
use serde::{Deserialize, Serialize};

/// Stick-driven on-foot velocity with fixed acceleration (see [`crate::controllers::locomotion`]).
#[derive(Debug, Copy, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct StickConfig {
    /// Replace the animation's root velocity with the stick's, so Rico moves at the game's target
    /// speed for the stick and that speed changes only at fixed rates
    /// (the locomotion tuning's `stick.rates`).
    pub enabled: bool,
}

impl StickConfig {
    pub const fn new() -> Self {
        Self { enabled: true }
    }
}

impl Default for StickConfig {
    fn default() -> Self {
        Self::new()
    }
}

/// The game's authored full-body motions that Rico skips while the player stands on their own
/// feet (see [`crate::hooks::animation::landing`] and [`crate::hooks::animation::getup`]). Each carries the head far from where the
/// player's is, under a view held upright over the root, and the player did not make the motion.
/// With them, the wingsuit opening's turn of the fall into a dive where the view looks down
/// ([`crate::hooks::input::wingsuit_opening`]).
#[derive(Debug, Copy, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SkipsConfig {
    /// Skip the kneel that follows a fast fall's landing: the fall's damage is still dealt, and
    /// Rico stands at once.
    pub fast_fall_landing: bool,
    /// Recover from a ragdoll at once: the ragdoll's tumble and its pose matching still play, and
    /// once it settles Rico stands in one tick, facing where the body is steered, with the view on
    /// the root, instead of blending back and playing the get-up.
    pub getup: bool,
    /// Keep the wingsuit's opening from turning the fall into a dive where the view looks down:
    /// the opening turns the flight toward where the player looks, but no steeper than the fall.
    pub wingsuit_opening_dive: bool,
    /// Stand Rico in the idle behind the main menu rather than in the menu scene's lean, so that
    /// his body follows the player's there as in play ([`crate::hooks::animation::frontend`]).
    pub frontend_pose: bool,
}

impl SkipsConfig {
    pub const fn new() -> Self {
        Self {
            fast_fall_landing: true,
            getup: true,
            wingsuit_opening_dive: true,
            frontend_pose: true,
        }
    }
}

impl Default for SkipsConfig {
    fn default() -> Self {
        Self::new()
    }
}

/// The stick locomotion settings, at `controllers.locomotion` in the settings file; the payload
/// binds the slot at startup.
pub static LOCOMOTION_CONFIG: ConfigSlot<LocomotionConfig> =
    ConfigSlot::new("controllers.locomotion");

/// On-foot stick locomotion. Turning is configured in `headpose.vr_turn`.
#[derive(Copy, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct LocomotionConfig {
    /// The frame the off-hand stick's direction is relative to.
    pub direction: LocomotionDirection,
    /// The stick's velocity, with fixed acceleration.
    pub stick: StickConfig,
    /// The authored motions Rico skips.
    pub skips: SkipsConfig,
}

impl LocomotionConfig {
    pub const fn new() -> Self {
        Self {
            direction: LocomotionDirection::Head,
            stick: StickConfig::new(),
            skips: SkipsConfig::new(),
        }
    }
}

impl Default for LocomotionConfig {
    fn default() -> Self {
        Self::new()
    }
}

/// The frame the locomotion stick's direction is relative to.
#[derive(Debug, Copy, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum LocomotionDirection {
    /// Forward is where the head faces (yaw only).
    #[default]
    Head,
    /// Forward is where the off-hand controller points (yaw only).
    OffHand,
}
