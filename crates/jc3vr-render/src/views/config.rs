//! The extra views' settings: the test view and what it leaves out.

use jc3vr_core::config::ConfigSlot;
use serde::{Deserialize, Serialize};

/// The extra views' settings, at `views` in the settings file; the payload binds the slot at startup.
pub static VIEWS_CONFIG: ConfigSlot<ViewsConfig> = ConfigSlot::new("views");

/// The extra views' settings.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct ViewsConfig {
    /// Draw the views that are asked for. Off, whatever shows one falls back to what it has: a scope to
    /// an enlarged piece of an eye's image.
    pub enabled: bool,
    /// Drop from every view's draw lists what the view's camera cannot see and what it leaves out. Off
    /// draws the eyes' whole lists, the player included.
    pub filter: bool,
    /// Find the models a view shows with its own camera, at the level of detail it needs. Off, it draws
    /// the ones the eyes see. Needs `filter`.
    pub own_models: bool,
    /// Pick the terrain, the plants, the roads, and the rest of the world that is not models for every
    /// view's camera too. Off, a view that looks away from where the eyes do lacks them.
    pub shared_world: bool,
    /// Show a cabin's camera picture as a monitor does: behind glass, with a pixel grid up close, blacks
    /// that glow a little, darker corners, and noise at night. Off, it is as clear as a window.
    pub monitor_look: bool,
    /// The test view.
    pub test: TestViewConfig,
}

/// A view straight ahead from between the eyes, for checking the extra views.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct TestViewConfig {
    /// Draw the view every frame and log what it cost.
    pub enabled: bool,
    /// Leave the player's body and what the player carries out of it.
    pub exclude_player: bool,
    /// Draw the marks projected onto surfaces.
    pub decals: bool,
    /// Draw the water.
    pub water: bool,
    /// Draw glass, particles, clouds, and the rest of what blends over the scene.
    pub transparents: bool,
    /// Draw the ambient occlusion, the reflections, the fog, and the rest of the view's own effects.
    pub effects: bool,
    /// Pick the world for this view rather than for the eyes, which then lack what lies outside its field.
    pub world: bool,
}

impl ViewsConfig {
    pub const fn new() -> Self {
        Self {
            enabled: true,
            filter: true,
            own_models: true,
            shared_world: true,
            monitor_look: true,
            test: TestViewConfig::new(),
        }
    }
}

impl Default for ViewsConfig {
    fn default() -> Self {
        Self::new()
    }
}

impl TestViewConfig {
    pub const fn new() -> Self {
        Self {
            enabled: false,
            exclude_player: true,
            decals: true,
            water: true,
            transparents: true,
            effects: true,
            world: false,
        }
    }
}

impl Default for TestViewConfig {
    fn default() -> Self {
        Self::new()
    }
}
