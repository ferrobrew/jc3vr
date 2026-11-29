//! The controls' tuning, read from the shipped `data/input/controls.toml` ([`CONTROLS`]): the
//! bindings' thresholds and chord timings, the held actions' analog press, and the mode detection's
//! debounce. The game rumble's forward and the haptic test are in `data/haptics/rumble.toml`, and
//! the world-space overlay's drawing is in `data/overlay/world.toml`.

use jc3vr_core::{
    config::{Invalid, nonnegative, positive, range},
    tuning::Tuning,
};
use serde::Deserialize;

jc3vr_core::tuning_file! {
    /// The controls' tuning file.
    pub static CONTROLS: ControlsTuning = "input/controls.toml";
}

/// How the motion controllers' buttons, sticks, and triggers map onto the game's controls.
/// Trigger pulls and stick pushes run from 0 to 1.
///
/// The controls tuning file's root. Every key is required and no other is accepted.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ControlsTuning {
    pub bindings: BindingsTuning,
    pub hold: HoldTuning,
    pub mode: ModeTuning,
}

impl Tuning for ControlsTuning {
    fn validate(&self) -> Result<(), Invalid> {
        let b = &self.bindings;
        range("bindings.trigger_deadzone", b.trigger_deadzone, 0.0, 0.99)?;
        positive("bindings.long_press_s", b.long_press_s, 10.0)?;
        range("bindings.crouch_flick", b.crouch_flick, 0.0, 1.0)?;
        range("bindings.menu_stick_push", b.menu_stick_push, 0.0, 1.0)?;
        nonnegative(
            "bindings.stick_chord_window_s",
            b.stick_chord_window_s,
            10.0,
        )?;
        nonnegative("bindings.recenter_hold_s", b.recenter_hold_s, 10.0)?;
        nonnegative(
            "bindings.panel_chord_window_s",
            b.panel_chord_window_s,
            10.0,
        )?;

        range("hold.analog_press", self.hold.analog_press, 0.0, 1.0)?;
        if !(1..=30).contains(&self.mode.debounce_ticks) {
            return Err(Invalid(format!(
                "mode.debounce_ticks must be in [1, 30], got {}",
                self.mode.debounce_ticks
            )));
        }
        Ok(())
    }
}

/// The thresholds and timings of the controllers' bindings to the game's controls.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BindingsTuning {
    /// The trigger pull below which an analog trigger action (throttle, collective, thrust) reads
    /// as zero, from 0 to 1.
    pub trigger_deadzone: f32,
    /// How long the system button must be held to open the commlink rather than pause, seconds.
    pub long_press_s: f32,
    /// How far down the dominant stick must be flicked on foot to toggle the seated crouch, from 0
    /// to 1. The stick must come back above half of it before the next flick counts.
    pub crouch_flick: f32,
    /// How far either stick must be pushed along one axis to step a menu, from 0 to 1. The step
    /// holds, and the game repeats it, until the push falls back below half of it.
    pub menu_stick_push: f32,
    /// How long a lone stick click waits for the other before it acts, seconds: both clicks
    /// pressed within it are the recenter chord, and neither acts on its own.
    pub stick_chord_window_s: f32,
    /// How long both stick clicks must be held together to recenter the VR view, seconds.
    pub recenter_hold_s: f32,
    /// How soon after the left stick click a fresh right B press can show or hide the debug panel,
    /// seconds. The left click waits for the longer of this and the recenter join window.
    pub panel_chord_window_s: f32,
}

/// When a held analog control, such as a trigger, also counts as a button press.
///
/// The held actions ([`crate::controllers::intent::hold`]).
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HoldTuning {
    /// How far an analog control must be pushed to also count as pressed, from 0 to 1.
    ///
    /// The game's devices press at their own button threshold, which is not read; this stands in
    /// for it.
    pub(crate) analog_press: f32,
}

/// How quickly the controls switch between on foot, driving, flying, and the other modes.
///
/// The gameplay mode detection ([`crate::controllers::mode`]).
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModeTuning {
    /// How many game updates in a row a new mode must be seen before the controls switch to it.
    /// One switches at once; two rides out a one-update flicker during an animation blend.
    ///
    /// Counted in consecutive simulation ticks, at the game's 30 Hz tick.
    pub(crate) debounce_ticks: u32,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shipped_file_loads_and_validates() {
        assert_eq!(CONTROLS.get().validate(), Ok(()));
    }
}
