//! Checks for per-hand aiming.

use jc3vr_body::controllers::aim::config::AimConfig;
use jc3vr_core::config::{Invalid, range};

/// Check the per-hand aiming settings. Paths are relative to `controllers.aim`.
pub(super) fn aim(c: &AimConfig) -> Result<(), Invalid> {
    range("aim.assist_strength", c.assist_strength, 0.0, 1.0)
}
