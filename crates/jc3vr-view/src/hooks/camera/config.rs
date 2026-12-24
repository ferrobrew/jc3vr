//! Camera hook configuration.

use jc3vr_core::config::ConfigSlot;
use serde::{Deserialize, Serialize};

pub const SCENE_NEAR_CLIP_M: f32 = 0.02;

/// The camera settings, at `camera` in the settings file; the payload binds the slot at startup.
pub static CAMERA_CONFIG: ConfigSlot<CameraConfig> = ConfigSlot::new("camera");

/// VR head/body camera settings.
#[derive(Copy, Clone, Serialize, Deserialize)]
pub struct CameraConfig {
    /// Place the game's camera at the player's eyes.
    pub enabled: bool,
    /// Choose models' level of detail for a flat screen's field of view instead of the headset's
    /// wider one, which would bring the simpler models closer.
    pub full_detail_distance: bool,
}
impl CameraConfig {
    pub const fn new() -> Self {
        Self {
            enabled: true,
            full_detail_distance: true,
        }
    }
}

impl Default for CameraConfig {
    fn default() -> Self {
        Self::new()
    }
}
