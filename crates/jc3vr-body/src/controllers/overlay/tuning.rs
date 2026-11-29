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

/// The world-space overlay's drawing ([`crate::controllers::overlay`]).
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OverlayTuning {
    /// A line thinner than this fades instead, pixels.
    pub min_line_px: f32,
    /// A primitive this far behind the scene's depth still counts as visible, metres, so that a
    /// marker on a surface is not hidden by that surface.
    pub depth_tolerance_m: f32,
    /// The depth tolerance as a share of the distance, which takes over at a distance, where the
    /// depth buffer's precision falls.
    pub depth_tolerance_rel: f32,
    /// How far ahead of Rico the body mirror stands, metres.
    pub body_mirror_distance_m: f32,
    /// A move of the grapple's aim point beyond this between ticks is a new target, metres, drawn
    /// there at once rather than swept across.
    pub(crate) ticked_jump_m: f32,
    /// How close the off-hand's hit must be to the grapple's point for the highlight to take its
    /// surface normal, metres.
    pub(crate) surface_match_m: f32,
    /// The grapple highlight's ring's size, radians seen from the head.
    pub(crate) grapple_ring_rad: f32,
    /// The aim assist's lock ring's size against the grapple's ring.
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
