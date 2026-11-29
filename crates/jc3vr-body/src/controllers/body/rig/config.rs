//! The body rig's settings, under `controllers.body.rig` (`docs/mod/body/rig.md`).

use serde::{Deserialize, Serialize};

/// The body rig's step switch, which defaults on. The rig's tuning is data
/// ([`crate::controllers::body::rig::tuning::RIG`]).
#[derive(Debug, Copy, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RigConfig {
    /// The step drive: Rico walking after the player's head on foot, seated or standing.
    pub steps: StepsConfig,
}

impl RigConfig {
    pub const fn new() -> Self {
        Self {
            steps: StepsConfig::new(),
        }
    }
}

impl Default for RigConfig {
    fn default() -> Self {
        Self::new()
    }
}

/// The step drive.
#[derive(Debug, Copy, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct StepsConfig {
    pub enabled: bool,
}

impl StepsConfig {
    pub const fn new() -> Self {
        Self { enabled: true }
    }
}

impl Default for StepsConfig {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_saved_file_with_the_tuning_that_became_data_still_loads() {
        let saved = "[chase]\nenabled = false\n[lean]\nenabled = true\n[legs]\nstep_s = 0.3\n\
                     [pelvis]\nlean_radius_m = 0.25\n[yaw]\nturn_deg = 75.0\n";
        let config: RigConfig = toml::from_str(saved).expect("old keys are ignored");
        assert!(config.steps.enabled);
    }
}
