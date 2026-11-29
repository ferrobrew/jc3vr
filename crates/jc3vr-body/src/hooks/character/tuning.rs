//! The character hooks' tuning, read from the shipped `data/body/upper_body_ik.toml` ([`CHARACTER`]): the
//! body IK ([`BodyIkTuning`]) and the neck's twist under the head override.

use jc3vr_core::{
    config::{Invalid, positive},
    tuning::Tuning,
};
use serde::Deserialize;

use crate::hooks::character::body_ik::tuning::BodyIkTuning;

jc3vr_core::tuning_file! {
    /// The character hooks' tuning file.
    pub static CHARACTER: CharacterTuning = "body/upper_body_ik.toml";
}

/// How Rico's upper body and neck follow the player's head. Lengths are metres and angles degrees,
/// and a weight or a share runs from 0 to 1.
///
/// The character hooks' tuning file's root. Every key is required and no other is accepted.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CharacterTuning {
    pub body_ik: BodyIkTuning,
    pub neck: NeckTuning,
}

impl Tuning for CharacterTuning {
    fn validate(&self) -> Result<(), Invalid> {
        self.body_ik.validate()?;
        positive("neck.twist_start_deg", self.neck.twist_start_deg, 180.0)?;
        positive("neck.twist_max_deg", self.neck.twist_max_deg, 180.0)
    }
}

/// How Rico's neck turns along with the head.
///
/// How the neck bone twists along with the head under the head override.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NeckTuning {
    /// How far the head turns from the body before the neck turns along with it, degrees.
    ///
    /// A real head only turns so far before the neck must follow, and with the hidden head bone
    /// carrying the whole yaw, leaving the neck animated knots the visible neck skinning once the
    /// head turns past it.
    pub(crate) twist_start_deg: f32,
    /// The furthest the neck turns along with the head, degrees.
    ///
    /// The excess beyond [`twist_start_deg`](Self::twist_start_deg) goes to the neck up to this
    /// cap.
    pub(crate) twist_max_deg: f32,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shipped_file_loads_and_validates() {
        assert_eq!(CHARACTER.get().validate(), Ok(()));
    }
}
