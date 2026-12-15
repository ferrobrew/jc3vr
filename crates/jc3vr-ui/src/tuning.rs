//! The UI's tuning, read from the shipped `data/ui/debug_ui.toml` ([`UI`]): how long the startup banner
//! stays up, how the frame-time chart reads, how long the debug readouts count as live, and how far
//! from flat the controls page may capture the wingsuit's neutral tilt.

use jc3vr_core::{
    config::{Invalid, positive, range},
    data::Data,
};
use serde::Deserialize;

jc3vr_core::data_file! {
    /// The UI's tuning file.
    pub static UI: UiTuning = "ui/debug_ui.toml";
}

/// How the debug UI's banner, frame-time chart, and readouts behave, and how far the controls page
/// lets the wingsuit's neutral tilt be from flat. Angles are degrees and times seconds.
///
/// The UI's tuning file's root.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UiTuning {
    /// The banner shown when the mod starts.
    pub(crate) banner: BannerTuning,
    /// The frame-time chart on the debug UI's performance tab.
    pub(crate) performance: PerformanceTuning,
    /// How long a debug readout's last update counts as live.
    pub readouts: ReadoutsTuning,
    /// The pause menu's controls page.
    pub controls: ControlsTuning,
    /// How the pause movie darkens the scene behind its menus.
    pub(crate) pause_backdrop: PauseBackdropTuning,
}

impl Data for UiTuning {
    fn validate(&self) -> Result<(), Invalid> {
        positive("banner.startup_s", self.banner.startup_s, 600.0)?;
        positive(
            "performance.chart_window_s",
            self.performance.chart_window_s,
            600.0,
        )?;
        range(
            "performance.chart_scale_headroom",
            self.performance.chart_scale_headroom,
            1.0,
            4.0,
        )?;
        positive(
            "readouts.unarmed_stale_s",
            self.readouts.unarmed_stale_s,
            600.0,
        )?;
        positive(
            "readouts.mirror_stale_s",
            self.readouts.mirror_stale_s,
            600.0,
        )?;
        // The settings' own check admits a neutral tilt within a right angle of flat.
        range(
            "controls.neutral_tilt_limit_deg",
            self.controls.neutral_tilt_limit_deg,
            0.0,
            90.0,
        )?;
        self.pause_backdrop.validate()
    }
}

/// The banner shown when the mod starts.
///
/// Drawn by [`crate::ui::startup_banner`].
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct BannerTuning {
    /// How long the banner stays up after the first frame, seconds.
    pub(crate) startup_s: f32,
}

/// The Performance tab's rolling frame-time chart.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PerformanceTuning {
    /// The history the chart keeps and displays, seconds.
    pub(crate) chart_window_s: f32,
    /// How far above the slowest typical frame the chart's scale reaches, as a factor. Higher keeps
    /// the steady trace lower in the chart.
    ///
    /// The scale must reach this factor of the 99th-percentile frame time before it snaps to a
    /// band, so the steady trace rides mid-chart rather than at its ceiling.
    pub(crate) chart_scale_headroom: f32,
}

/// How long a debug readout's last update counts as live.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReadoutsTuning {
    /// How long the unarmed body's readout stays live after its last update, seconds.
    ///
    /// Measured from the last time the local player's pose finalization ran.
    pub(crate) unarmed_stale_s: f32,
    /// How long the body mirror's status row stays live after the mirror last drew, seconds.
    ///
    /// The pause stops the pass, so the window is long enough for a mirror that drew before the menu opened to still
    /// read as drawing.
    pub(crate) mirror_stale_s: f32,
}

/// The pause menu's controls page.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ControlsTuning {
    /// The furthest from flat a captured neutral wrist tilt for the wingsuit may be, either way,
    /// degrees.
    pub(crate) neutral_tilt_limit_deg: f32,
}

/// How the pause movie darkens the scene behind its menus.
///
/// The movie's scrims, which the pause menu's backdrop holds off the floating panel and draws
/// across the eyes (see `pause_menu::runtime::backdrop`). The values are the movie's own.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PauseBackdropTuning {
    /// The scrim over the scene behind the menu's main lists.
    pub(crate) lists: ScrimTuning,
    /// The scrim over the scene and the lists behind a message box, such as a confirmation.
    pub(crate) message_box: ScrimTuning,
}

impl PauseBackdropTuning {
    fn validate(&self) -> Result<(), Invalid> {
        self.lists.validate("pause_backdrop.lists")?;
        self.message_box.validate("pause_backdrop.message_box")
    }
}

/// One of the pause movie's scrims.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ScrimTuning {
    /// The scrim's colour, each channel from 0 to 1.
    pub(crate) rgb: [f32; 3],
    /// How opaque the scrim's own fill is, from 0 to 1.
    pub(crate) fill_alpha: f32,
    /// How opaque the movie leaves the scrim's clip, from 0 to 1. The scrim covers the scene by
    /// the product of this and the fill's opacity.
    pub(crate) clip_alpha: f32,
}

impl ScrimTuning {
    fn validate(&self, name: &str) -> Result<(), Invalid> {
        for (channel, value) in ["r", "g", "b"].into_iter().zip(self.rgb) {
            range(&format!("{name}.rgb.{channel}"), value, 0.0, 1.0)?;
        }
        range(&format!("{name}.fill_alpha"), self.fill_alpha, 0.0, 1.0)?;
        range(&format!("{name}.clip_alpha"), self.clip_alpha, 0.0, 1.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shipped_file_loads_and_validates() {
        assert_eq!(UI.get().validate(), Ok(()));
    }
}
