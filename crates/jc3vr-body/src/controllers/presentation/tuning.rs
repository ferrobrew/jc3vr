//! The presentation layer's tuning, read from the shipped `data/hands/arms.toml`
//! ([`PRESENTATION`]): the elbow pole's rule and smoothing, and the render-time re-solve's spine
//! shares, head residual, chain passes, clavicle turn, and drawn-elbow confidence.

use jc3vr_core::{
    config::{Invalid, nonnegative, positive, range},
    tuning::Tuning,
};
use serde::Deserialize;

jc3vr_core::tuning_file! {
    /// The presentation layer's tuning file.
    pub static PRESENTATION: PresentationTuning = "hands/arms.toml";
}

/// How Rico's drawn arms, torso, and head are posed each rendered frame to follow the headset and
/// the controllers: which way the elbows point and how the spine bends.
///
/// The presentation layer's tuning file's root. Lengths are metres, angles degrees, and times
/// seconds; a share is a fraction from 0 to 1.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PresentationTuning {
    pub elbow: ElbowTuning,
    pub solve: SolveTuning,
}

impl Tuning for PresentationTuning {
    fn validate(&self) -> Result<(), Invalid> {
        let e = &self.elbow;
        nonnegative("elbow.palm_weight", e.palm_weight, 10.0)?;
        positive("elbow.smoothing_s", e.smoothing_s, 2.0)?;
        nonnegative("elbow.pole_down", e.pole_down, 10.0)?;
        nonnegative("elbow.pole_out", e.pole_out, 10.0)?;
        nonnegative("elbow.pole_back", e.pole_back, 10.0)?;
        nonnegative("elbow.pole_raise_out", e.pole_raise_out, 10.0)?;
        nonnegative("elbow.pole_across_out", e.pole_across_out, 10.0)?;
        range("elbow.raise_from_m", e.raise_from_m, -1.0, 1.0)?;
        positive("elbow.raise_span_m", e.raise_span_m, 2.0)?;
        positive("elbow.across_min_reach_m", e.across_min_reach_m, 2.0)?;
        positive("elbow.pole_fallback_below", e.pole_fallback_below, 1.0)?;
        range(
            "elbow.palm_straight_extension",
            e.palm_straight_extension,
            0.5,
            1.0,
        )?;
        positive("elbow.palm_fade_span", e.palm_fade_span, 0.5)?;
        let s = &self.solve;
        for (i, &share) in s.spine_shares.iter().enumerate() {
            range(&format!("solve.spine_shares[{i}]"), share, 0.0, 1.0)?;
        }
        nonnegative("solve.max_head_residual_m", s.max_head_residual_m, 1.0)?;
        if !(1..=32).contains(&s.chain_iterations) {
            return Err(Invalid(format!(
                "solve.chain_iterations must be in [1, 32], got {}",
                s.chain_iterations
            )));
        }
        range(
            "solve.clavicle_max_turn_deg",
            s.clavicle_max_turn_deg,
            0.0,
            90.0,
        )?;
        range("solve.min_drawn_bend_sin", s.min_drawn_bend_sin, 0.0, 1.0)?;
        range(
            "solve.full_drawn_bend_sin",
            s.full_drawn_bend_sin,
            s.min_drawn_bend_sin + f32::EPSILON,
            1.0,
        )
    }
}

/// Which way a controller-driven arm's elbow points. The pulls are weights against one another,
/// not lengths: the elbow points down, out, and a little back by default.
///
/// The elbow pole ([`elbow`](crate::controllers::presentation::elbow)): the direction the elbow
/// bends toward about the line from the shoulder to the wrist. A raised hand or one reaching across
/// the body lifts it further out, and the little-finger side of the wrist leans it the way a
/// forearm's twist drags a real elbow.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ElbowTuning {
    /// How much turning the wrist swings the elbow, against the downward pull: with the palm up the
    /// elbow tucks in, and with the palm down it goes out.
    ///
    /// How hard the little-finger side of the wrist pulls the pole, against the body pole's
    /// downward pull.
    pub(crate) palm_weight: f32,
    /// How much the elbow's direction is smoothed, seconds. Longer is steadier but lags more.
    pub smoothing_s: f32,
    /// How strongly the elbow points down.
    pub(crate) pole_down: f32,
    /// How strongly the elbow points out to the arm's side.
    pub(crate) pole_out: f32,
    /// How strongly the elbow points back.
    pub(crate) pole_back: f32,
    /// How much further out a raised hand lifts the elbow.
    pub(crate) pole_raise_out: f32,
    /// How much further out a hand reaching across the body lifts the elbow.
    pub(crate) pole_across_out: f32,
    /// The hand's height above the shoulder (negative below it) at which a raised hand starts
    /// lifting the elbow, metres.
    pub(crate) raise_from_m: f32,
    /// How much higher the hand must go for the raise to lift the elbow fully, metres.
    pub(crate) raise_span_m: f32,
    /// The shortest reach a hand's reach across the body is measured against, metres, so a hand
    /// near the shoulder does not swing the elbow by moving a few centimetres.
    ///
    /// The reach across the body is measured against the arm's reach, or this, whichever is longer.
    pub(crate) across_min_reach_m: f32,
    /// When the hand reaches along the elbow's usual direction (down, out, and back), how close to
    /// that direction it must be before the elbow turns to point straight back instead.
    ///
    /// The share of the pole's length its part across the reach falls below for the pole straight
    /// back to fade in, fully at none.
    pub(crate) pole_fallback_below: f32,
    /// How straight the arm must be, as a share of its length, for the wrist to stop swinging the
    /// elbow. A straight arm has no elbow to swing.
    pub(crate) palm_straight_extension: f32,
    /// How far below that straightness the wrist's swing of the elbow fades in, as a share of the
    /// arm's length.
    ///
    /// The span of extension below [`palm_straight_extension`](Self::palm_straight_extension) over
    /// which the little finger's pull fades in.
    pub(crate) palm_fade_span: f32,
}

/// How the drawn torso bends after the headset, and how the arms reach the controllers, each
/// rendered frame.
///
/// The render-time re-solve ([`solve`](mod@crate::controllers::presentation::solve)).
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SolveTuning {
    /// How much of the torso's bend each spine joint takes, from the base up.
    ///
    /// More of it higher, as the procedural spine shares its own swing.
    pub(crate) spine_shares: [f32; 4],
    /// The furthest the drawn head moves off the end of the bent spine to follow the headset,
    /// metres.
    ///
    /// What the bend cannot cover in a frame is a tick of the head's travel at most, and anything
    /// more is not the head's motion.
    pub(crate) max_head_residual_m: f32,
    /// How many passes the torso's bend gets to settle each frame. More is more exact but costs
    /// more.
    ///
    /// How many times the chain's swing is shared out at most; each pass leaves a small fraction of
    /// the last pass's miss.
    pub(crate) chain_iterations: usize,
    /// The furthest a collarbone turns to bring its shoulder within the arm's reach of the hand,
    /// degrees.
    pub(crate) clavicle_max_turn_deg: f32,
    /// How bent an arm the game animates must be, as the sine of its bend, before its elbow's
    /// direction is followed at all. A nearly straight arm's elbow direction is unreliable.
    ///
    /// The sine of the drawn arm's bend below which its elbow's direction is not trusted.
    pub(crate) min_drawn_bend_sin: f32,
    /// How bent an arm the game animates must be, as the sine of its bend, for its elbow's direction
    /// to be followed fully.
    ///
    /// The sine of the drawn arm's bend above which its elbow's direction is trusted fully.
    pub(crate) full_drawn_bend_sin: f32,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shipped_file_loads_and_validates() {
        assert_eq!(PRESENTATION.get().validate(), Ok(()));
    }
}
