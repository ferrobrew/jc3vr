//! The world-space overlay's tuning, read from the shipped `data/overlay/world.toml` ([`OVERLAY`]):
//! the depth test, the marker and ring sizes, and the body mirror's distance.

use jc3vr_core::{
    config::{Invalid, nonnegative, positive},
    tuning::Tuning,
};
use serde::Deserialize;

jc3vr_core::tuning_file! {
    /// The world overlay's tuning file.
    pub static OVERLAY: OverlayFile = "overlay/world.toml";
}

/// How the in-world overlay draws its markers, rings, and lines, and where the body mirror stands.
///
/// The overlay tuning file's root.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OverlayFile {
    pub overlay: OverlayTuning,
}

impl Tuning for OverlayFile {
    fn validate(&self) -> Result<(), Invalid> {
        let o = &self.overlay;
        nonnegative("overlay.min_line_px", o.min_line_px, 100.0)?;
        nonnegative("overlay.depth_tolerance_m", o.depth_tolerance_m, 10.0)?;
        nonnegative("overlay.depth_tolerance_rel", o.depth_tolerance_rel, 1.0)?;
        positive(
            "overlay.body_mirror_distance_m",
            o.body_mirror_distance_m,
            20.0,
        )?;
        nonnegative("overlay.ticked_jump_m", o.ticked_jump_m, 1000.0)?;
        nonnegative("overlay.surface_match_m", o.surface_match_m, 100.0)?;
        positive("overlay.grapple_ring_rad", o.grapple_ring_rad, 1.0)?;
        positive("overlay.assist_ring_scale", o.assist_ring_scale, 10.0)?;
        positive("overlay.marker_ring_rad", o.marker_ring_rad, 1.0)?;
        positive("overlay.marker_dot_rad", o.marker_dot_rad, 1.0)
    }
}

/// How the in-world overlay is drawn: its depth test, the marker and ring sizes, and the body
/// mirror's distance.
///
/// The world-space overlay's drawing ([`crate::controllers::overlay`]).
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OverlayTuning {
    /// A line thinner than this fades instead, pixels.
    pub min_line_px: f32,
    /// How far behind a surface a drawing may be and still show, metres, so that a marker on a
    /// surface is not hidden by that surface.
    ///
    /// Measured against the scene's depth.
    pub depth_tolerance_m: f32,
    /// The same allowance as a share of the distance, which takes over far away, where the depth
    /// test is less precise.
    pub depth_tolerance_rel: f32,
    /// How far ahead of Rico the body mirror stands, metres.
    pub body_mirror_distance_m: f32,
    /// A jump of the grapple's aim point further than this counts as a new target, metres, drawn
    /// there at once rather than swept across.
    ///
    /// Measured between ticks.
    pub(crate) ticked_jump_m: f32,
    /// How close the off-hand's aim must land to the grapple's point for the highlight to lie flat
    /// on the surface, metres.
    ///
    /// The highlight takes the off-hand hit's surface normal.
    pub(crate) surface_match_m: f32,
    /// The grapple highlight's ring's size, radians seen from the head.
    pub(crate) grapple_ring_rad: f32,
    /// The aim assist's lock ring's size, as a multiple of the grapple's ring.
    pub(crate) assist_ring_scale: f32,
    /// The sight tuning marker's ring's size, radians seen from the head.
    pub(crate) marker_ring_rad: f32,
    /// The sight tuning marker's dots' size, radians seen from the head.
    pub(crate) marker_dot_rad: f32,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shipped_file_loads_and_validates() {
        assert_eq!(OVERLAY.get().validate(), Ok(()));
    }
}
