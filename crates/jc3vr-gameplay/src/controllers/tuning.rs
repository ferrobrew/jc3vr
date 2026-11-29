//! The gameplay layer's tuning, read from the shipped `data/gameplay/bindings.toml` ([`GAMEPLAY`]):
//! the bindings' press thresholds, hysteresis, and holds, and the online hooks' stall threshold;
//! from `data/hud/pointer.toml` ([`POINTER`]), the controller pointer's aim hold, scroll, click
//! slop, and laser; and from `data/hud/summary_rows.toml` ([`SUMMARY_ROWS`]), the controls
//! summary's layout.

use jc3vr_core::{
    config::{Invalid, nonnegative, positive, range},
    tuning::Tuning,
};
use jc3vr_view::controllers::overlay::primitive::Rgba;
use serde::Deserialize;

jc3vr_core::tuning_file! {
    /// The gameplay layer's tuning file.
    pub static GAMEPLAY: GameplayTuning = "gameplay/bindings.toml";
}

jc3vr_core::tuning_file! {
    /// The controller pointer's tuning file.
    pub static POINTER: PointerFile = "hud/pointer.toml";
}

jc3vr_core::tuning_file! {
    /// The controls summary's layout tuning file.
    pub static SUMMARY_ROWS: SummaryFile = "hud/summary_rows.toml";
}

/// How a controller points at, clicks, and scrolls the floating panels.
///
/// The pointer tuning file's root.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PointerFile {
    /// How a controller points at, clicks, and scrolls a panel.
    pub pointer: PointerTuning,
}

impl Tuning for PointerFile {
    fn validate(&self) -> Result<(), Invalid> {
        self.pointer.validate()
    }
}

/// How the controls summary, the list of what each button does, is laid out.
///
/// The controls summary's layout tuning file's root.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SummaryFile {
    /// The controls summary's row sizes. Sizes other than pixels are multiples of a row's height.
    pub summary: SummaryTuning,
}

impl Tuning for SummaryFile {
    fn validate(&self) -> Result<(), Invalid> {
        self.summary.validate()
    }
}

/// How the controller's buttons, sticks, and pads turn into the game's actions. Stick, pad, and
/// trigger values run from -1 or 0 to 1, and a share is a fraction from 0 to 1.
///
/// The gameplay layer's tuning file's root.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GameplayTuning {
    /// The controller bindings' thresholds, hysteresis, and holds.
    pub bindings: BindingsTuning,
    /// When a slow online update is logged.
    pub online: OnlineTuning,
}

impl Tuning for GameplayTuning {
    fn validate(&self) -> Result<(), Invalid> {
        self.bindings.validate()?;
        self.online.validate()
    }
}

/// How the controller's presses, pushes, and holds are read: thresholds, hysteresis, and hold
/// times.
///
/// The bindings' thresholds, hysteresis, and holds (see [`crate::controllers::bindings`]).
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BindingsTuning {
    /// How far from the line between two zones of a touchpad a press must land to count for a
    /// zone, in the pad's axes from -1 to 1.
    pub(crate) pad_zone_margin: f32,
    /// How far a menu-navigating stick may ease off its push, as a share of the push that
    /// selected a direction, and still hold that direction.
    pub(crate) menu_stick_hold_share: f32,
    /// A stick pushed less than this always counts as back at rest, from 0 to 1. Worn sticks rest
    /// this far off centre.
    ///
    /// Counts as neutral for a hand's recovery even when a consumer's deadzone is smaller. A stick
    /// this close to centre can only feed a continuous consumer (a slow walk or turn), never an
    /// edge.
    pub(crate) stick_neutral_floor: f32,
    /// How far from a locked grapple line's hook the aim must be for a tap to fire the hook
    /// again, metres.
    ///
    /// Past the aim's own wander on the hooked surface.
    pub(crate) grapple_retarget_m: f32,
    /// When moving sideways lets go of a hang under a helicopter.
    pub rail: RailReleaseTuning,
    /// When a held trigger pulls Rico into a helicopter from a hang.
    pub(crate) heli_hang: HeliHangTuning,
    /// Bailing out of a fast vehicle straight into the parachute.
    pub bail: BailTuning,
}

impl BindingsTuning {
    fn validate(&self) -> Result<(), Invalid> {
        range("bindings.pad_zone_margin", self.pad_zone_margin, 0.0, 0.99)?;
        range(
            "bindings.menu_stick_hold_share",
            self.menu_stick_hold_share,
            0.0,
            1.0,
        )?;
        range(
            "bindings.stick_neutral_floor",
            self.stick_neutral_floor,
            0.0,
            1.0,
        )?;
        nonnegative(
            "bindings.grapple_retarget_m",
            self.grapple_retarget_m,
            100.0,
        )?;
        positive("bindings.rail.step_m", self.rail.step_m, 2.0)?;
        range("bindings.rail.stick_push", self.rail.stick_push, 0.0, 1.0)?;
        range("bindings.heli_hang.press", self.heli_hang.press, 0.0, 1.0)?;
        self.bail.validate()
    }
}

/// When moving sideways lets go of a hang under a helicopter.
///
/// When lateral movement leaves a native helicopter hang (the bindings' `rail`).
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RailReleaseTuning {
    /// How far the head must move sideways from where the hang began to let go, metres.
    pub step_m: f32,
    /// How far the move stick must be pushed sideways to let go, from 0 to 1.
    pub(crate) stick_push: f32,
}

/// When a held analog control counts as pressed for climbing into a helicopter from a hang.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct HeliHangTuning {
    /// How far the control must be pressed to count, from 0 to 1.
    pub press: f32,
}

/// Bailing out of a fast vehicle straight into the parachute: how fast is fast enough, and how
/// long the parachute button is held for it.
///
/// The seated exit's parachute bail ([`crate::controllers::bindings::bail`]).
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BailTuning {
    /// How far above the game's slowest bail speed the vehicle must go before it counts as fast
    /// enough to bail, metres per second.
    ///
    /// The game checks the speed only once its own hold time has
    /// passed after the press became long, so the margin leaves room to slow a little in between.
    pub(crate) enter_margin_mps: f32,
    /// How far above the game's slowest bail speed the vehicle may slow before it stops counting
    /// as fast enough, metres per second. Smaller than the enter margin.
    ///
    /// Smaller than the enter margin, for the hysteresis, and
    /// not below the game's minimum, where the bail would be refused.
    pub(crate) leave_margin_mps: f32,
    /// The shortest the parachute button is held for a bail once it begins, seconds, even when
    /// the press is let go sooner.
    ///
    /// The held action is `OPEN_PARACHUTE`.
    pub(crate) hold_min_s: f32,
    /// The longest the parachute button is held for a bail, seconds, however long the press
    /// lasts.
    ///
    /// The held action is `OPEN_PARACHUTE`.
    pub(crate) hold_max_s: f32,
}

impl BailTuning {
    fn validate(&self) -> Result<(), Invalid> {
        nonnegative(
            "bindings.bail.leave_margin_mps",
            self.leave_margin_mps,
            50.0,
        )?;
        range(
            "bindings.bail.enter_margin_mps",
            self.enter_margin_mps,
            self.leave_margin_mps,
            50.0,
        )?;
        nonnegative("bindings.bail.hold_min_s", self.hold_min_s, 10.0)?;
        range(
            "bindings.bail.hold_max_s",
            self.hold_max_s,
            self.hold_min_s,
            10.0,
        )
    }
}

/// How a controller points at, clicks, and scrolls a panel.
///
/// The controller pointer over a panel ([`crate::controllers::bindings::pointer`]).
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PointerTuning {
    /// How far a held trigger press may wander from where it began and still click, as a share of
    /// the panel's height. Further, the press becomes a drag.
    ///
    /// Until the hit leaves this radius the pointer stays at the press, so a hand's tremor never
    /// turns a press into a drag. Past it the press drags from the live hit.
    pub click_slop: f32,
    /// How far the trigger is pulled to hold the cursor still and to click.
    pub(crate) aim_hold: AimHoldTuning,
    /// How the thumbstick scrolls a panel.
    pub scroll: ScrollTuning,
    /// The laser drawn from the pointing hand to the panel.
    pub(crate) laser: LaserTuning,
}

impl PointerTuning {
    fn validate(&self) -> Result<(), Invalid> {
        nonnegative("pointer.click_slop", self.click_slop, 1.0)?;
        self.aim_hold.validate()?;
        self.scroll.validate()?;
        self.laser.validate()
    }
}

/// How far the trigger is pulled, from 0 to 1, to hold the cursor still and to click: a light
/// pull holds the cursor and only a full pull clicks.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct AimHoldTuning {
    /// The trigger pull at or above which the cursor holds still.
    pub(crate) pin_press: f32,
    /// The trigger pull below which the cursor moves again.
    pub(crate) pin_release: f32,
    /// The trigger pull at or above which a click begins: a full pull.
    pub(crate) click_press: f32,
    /// The trigger pull below which a click ends, far enough below the press that a held click
    /// does not chatter.
    pub(crate) click_release: f32,
}

impl AimHoldTuning {
    fn validate(&self) -> Result<(), Invalid> {
        range("pointer.aim_hold.pin_release", self.pin_release, 0.0, 1.0)?;
        range(
            "pointer.aim_hold.pin_press",
            self.pin_press,
            self.pin_release,
            1.0,
        )?;
        range(
            "pointer.aim_hold.click_release",
            self.click_release,
            self.pin_press,
            1.0,
        )?;
        range(
            "pointer.aim_hold.click_press",
            self.click_press,
            self.click_release,
            1.0,
        )
    }
}

/// How the thumbstick scrolls a panel.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScrollTuning {
    /// The deadzone of each thumbstick axis before it scrolls, as a fraction of full deflection.
    pub deadzone: f32,
    /// The scroll speed at full deflection, in the panel's points per second.
    ///
    /// The points are egui's.
    pub speed: f32,
    /// The longest interval one tick's scroll covers, seconds, so a hitch does not jump the view.
    pub max_dt_s: f32,
}

impl ScrollTuning {
    fn validate(&self) -> Result<(), Invalid> {
        // The deadzone divides the deflection beyond it by what remains of the axis.
        range("pointer.scroll.deadzone", self.deadzone, 0.0, 0.99)?;
        nonnegative("pointer.scroll.speed", self.speed, 100_000.0)?;
        nonnegative("pointer.scroll.max_dt_s", self.max_dt_s, 1.0)
    }
}

/// The laser drawn from the pointing hand to the panel.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct LaserTuning {
    /// The line's width, metres.
    pub width_m: f32,
    /// The line's colour, as linear red, green, blue, and alpha from 0 to 1.
    pub color: Rgba,
    /// The line's alpha where something in the world hides it.
    pub occluded_alpha: f32,
    /// How long the laser stays drawn after its last update, so it disappears on its own when
    /// the controller stops pointing.
    ///
    /// A few input ticks, so it disappears on its own when they stop.
    pub ttl_ms: u64,
}

impl LaserTuning {
    fn validate(&self) -> Result<(), Invalid> {
        positive("pointer.laser.width_m", self.width_m, 0.1)?;
        for (name, value) in ["r", "g", "b", "a"].iter().zip(self.color) {
            range(&format!("pointer.laser.color.{name}"), value, 0.0, 1.0)?;
        }
        range(
            "pointer.laser.occluded_alpha",
            self.occluded_alpha,
            0.0,
            1.0,
        )?;
        if self.ttl_ms == 0 {
            return Err(Invalid(
                "pointer.laser.ttl_ms must be positive, got 0".to_owned(),
            ));
        }
        Ok(())
    }
}

/// When a slow online update is written to the log.
///
/// The online hooks' timing (`crate::hooks::online`).
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OnlineTuning {
    /// How long the game's Steam update may take before it is logged as a stall.
    ///
    /// The Steam platform system's update. The call takes a fraction of a millisecond on an
    /// ordinary tick, and the stalls it carries are hundreds.
    pub(crate) slow_steam_callbacks_ms: u64,
}

impl OnlineTuning {
    fn validate(&self) -> Result<(), Invalid> {
        if self.slow_steam_callbacks_ms == 0 {
            return Err(Invalid(
                "online.slow_steam_callbacks_ms must be positive, got 0".to_owned(),
            ));
        }
        Ok(())
    }
}

/// The controls summary's row sizes. Sizes other than pixels are multiples of a row's height.
///
/// The controls summary's layout ([`crate::controllers::summary::content::metrics`]).
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SummaryTuning {
    /// The smallest row the panel stays readable at, pixels.
    pub(crate) min_row_px: f32,
    /// The largest row worth drawing, pixels.
    pub(crate) max_row_px: f32,
    /// The margin around the content, in rows.
    pub(crate) margin_rows: f32,
    /// The heading's height, in rows.
    pub(crate) heading_rows: f32,
    /// A group header's height (the controller glyph), in rows.
    pub(crate) group_rows: f32,
    /// A row's glyph size, in rows.
    pub(crate) glyph_rows: f32,
    /// The font's size, in rows.
    pub(crate) font_rows: f32,
}

impl SummaryTuning {
    fn validate(&self) -> Result<(), Invalid> {
        positive("summary.min_row_px", self.min_row_px, 1000.0)?;
        range(
            "summary.max_row_px",
            self.max_row_px,
            self.min_row_px,
            1000.0,
        )?;
        positive("summary.margin_rows", self.margin_rows, 10.0)?;
        positive("summary.heading_rows", self.heading_rows, 10.0)?;
        positive("summary.group_rows", self.group_rows, 10.0)?;
        positive("summary.glyph_rows", self.glyph_rows, 10.0)?;
        positive("summary.font_rows", self.font_rows, 10.0)
    }
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;

    #[test]
    fn the_shipped_file_loads_and_validates() {
        assert_eq!(GAMEPLAY.get().validate(), Ok(()));
        assert_eq!(POINTER.get().validate(), Ok(()));
        assert_eq!(SUMMARY_ROWS.get().validate(), Ok(()));
    }
}
