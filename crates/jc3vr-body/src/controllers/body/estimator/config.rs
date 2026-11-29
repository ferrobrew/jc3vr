//! The learned body estimator's settings, under `controllers.body.estimator`
//! (`docs/mod/body/body-estimator.md`).

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// The estimator's switch and its weights.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct EstimatorConfig {
    /// Run the estimator under the controller scheme, and let the grounded rig take its estimate.
    pub enabled: bool,
    /// The checkpoint's safetensors file. Unset, it is the weights shipped in the install root
    /// ([`jc3vr_core::paths::estimator_weights`]).
    pub weights_path: Option<String>,
}

/// The script that converts the authors' checkpoint into the file the estimator loads.
pub(crate) const WEIGHTS_SCRIPT: &str = "scripts/egoposer_weights.sh";

impl EstimatorConfig {
    pub const fn new() -> Self {
        Self {
            enabled: true,
            weights_path: None,
        }
    }

    /// Where the weights are read from: the configured path, or `shipped`, the weights in the
    /// install root. `None` when neither names a file.
    pub fn weights(&self, shipped: Option<PathBuf>) -> Option<PathBuf> {
        match self.weights_path.as_deref().map(str::trim) {
            Some(path) if !path.is_empty() => Some(PathBuf::from(path)),
            _ => shipped,
        }
    }
}

impl Default for EstimatorConfig {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_weights_default_to_the_shipped_file() {
        let payload = Some(PathBuf::from("C:/jc3vr/egoposer.safetensors"));
        assert_eq!(EstimatorConfig::new().weights(payload.clone()), payload);
        let set = EstimatorConfig {
            weights_path: Some("D:/models/egoposer.safetensors".into()),
            ..EstimatorConfig::new()
        };
        assert_eq!(
            set.weights(payload),
            Some(PathBuf::from("D:/models/egoposer.safetensors"))
        );
        assert_eq!(EstimatorConfig::new().weights(None), None);
    }
}
