//! The haptics' tuning, read from the shipped `data/haptics/rumble.toml` ([`RUMBLE`]): the game
//! rumble's forward to the controllers and the debug UI's haptic test. The primitives, mix, and
//! cues are in `data/haptics/cues.toml` (`jc3vr_view::tuning::HAPTICS`).

use jc3vr_core::{
    config::{Invalid, nonnegative, positive, range},
    tuning::Tuning,
};
use serde::Deserialize;

jc3vr_core::tuning_file! {
    /// The rumble and haptic test's tuning file.
    pub static RUMBLE: RumbleFile = "haptics/rumble.toml";
}

/// The rumble tuning file's root.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RumbleFile {
    pub rumble: RumbleTuning,
    pub(crate) haptics_test: HapticsTestTuning,
}

impl Tuning for RumbleFile {
    fn validate(&self) -> Result<(), Invalid> {
        let r = &self.rumble;
        range("rumble.min_amplitude", r.min_amplitude, 0.0, 1.0)?;
        nonnegative(
            "rumble.kick_amplitude_per_rad",
            r.kick_amplitude_per_rad,
            1000.0,
        )?;
        nonnegative("rumble.max_shot_s", r.max_shot_s, 10.0)?;

        positive("haptics_test.sustain_s", self.haptics_test.sustain_s, 10.0)
    }
}

/// The game rumble's forward to the controllers ([`crate::controllers::haptics::rumble`]).
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RumbleTuning {
    /// Below this, a kick plays nothing, `0..1`.
    pub(crate) min_amplitude: f32,
    /// How much a shot's recoil kick adds to its pulse's amplitude, per radian of kick.
    pub(crate) kick_amplitude_per_rad: f32,
    /// The longest a weapon's fire rumble plays on a controller, seconds: the game's rumbles can
    /// last long enough to blur into one another.
    pub(crate) max_shot_s: f32,
}

/// The debug UI's haptic test ([`crate::controllers::haptics::test`]).
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct HapticsTestTuning {
    /// How long a sustained primitive plays when tested, seconds: a little longer than its hold,
    /// so it is felt alone.
    pub(crate) sustain_s: f32,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shipped_file_loads_and_validates() {
        assert_eq!(RUMBLE.get().validate(), Ok(()));
    }
}
