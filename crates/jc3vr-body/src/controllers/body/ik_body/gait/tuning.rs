//! The stick gait's tuning, read from the shipped `data/body/stick_gait.toml` ([`STICK_GAIT`]): the
//! pure core's bands, turn, and stride ([`body_rig::stick_gait::GaitTuning`]), which
//! `tracking-synth gait-eval` runs on its defaults, and how the IK body hands the legs to the gait
//! and back.

use body_rig::stick_gait::{GaitTuning, StepperTuning};
use jc3vr_core::{
    config::{Invalid, nonnegative, positive, range},
    data::Data,
};
use serde::Deserialize;

jc3vr_core::data_file! {
    /// The stick gait's tuning file.
    pub static STICK_GAIT: StickGaitTuning = "body/stick_gait.toml";
}

/// How Rico's legs step with the stick: which way they face as the stick's travel turns from his
/// facing, and how they step sideways and backward. Angles are degrees, times seconds, distances
/// metres, and speeds metres per second.
///
/// The stick gait's tuning file's root.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StickGaitTuning {
    pub gait: GaitTuning,
    pub live: LiveTuning,
}

impl Data for StickGaitTuning {
    fn validate(&self) -> Result<(), Invalid> {
        validate_gait(&self.gait)?;
        validate_stepper(&self.gait.stepper)?;
        self.live.validate()
    }
}

/// How the legs are handed to the gait and back in the game, and where its feet find the ground.
///
/// The live gait's hand-overs and ground probes.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LiveTuning {
    /// How long the gait takes to give the legs back to the game when it stops before the feet
    /// stand still, as at a jump, seconds.
    pub(crate) release_s: f32,
    /// How smoothly the gait reads the body's travel over the ground, seconds.
    ///
    /// The smoothing time of the root's velocity, measured from its motion relative to what it
    /// stands on.
    pub(crate) velocity_smoothing_s: f32,
    /// The root moving faster than this over a tick is carried or teleported rather than walking,
    /// metres per second, and the gait starts over.
    pub(crate) max_travel_mps: f32,
    /// The longest the gait holds a foot for the standing body to plant it once Rico stops,
    /// seconds.
    pub(crate) seed_hold_s: f32,
    /// How near a ground probe's answer must be to a step's landing for the foot to land on it,
    /// metres; further, it lands level with the root.
    pub(crate) probe_within_m: f32,
    /// How far a step's landing moves before its ground is probed again, metres.
    pub(crate) probe_every_m: f32,
    /// How long the probe of the floor under Rico waits for its answer, while the game's walk holds
    /// the feet, before it asks again where he has come to, seconds.
    ///
    /// The answer names what he stands on, so that a moving deck carries the feet from the first
    /// step planted on it.
    pub(crate) probe_under_s: f32,
}

impl LiveTuning {
    fn validate(&self) -> Result<(), Invalid> {
        positive("live.release_s", self.release_s, 2.0)?;
        nonnegative("live.velocity_smoothing_s", self.velocity_smoothing_s, 1.0)?;
        positive("live.max_travel_mps", self.max_travel_mps, 200.0)?;
        nonnegative("live.seed_hold_s", self.seed_hold_s, 5.0)?;
        positive("live.probe_within_m", self.probe_within_m, 2.0)?;
        positive("live.probe_every_m", self.probe_every_m, 2.0)?;
        positive("live.probe_under_s", self.probe_under_s, 2.0)
    }
}

fn validate_gait(g: &GaitTuning) -> Result<(), Invalid> {
    range("gait.forward_deg", g.forward_deg, 0.0, 90.0)?;
    range("gait.back_deg", g.back_deg, g.forward_deg.max(90.0), 180.0)?;
    nonnegative("gait.walk_to_mps", g.walk_to_mps, 20.0)?;
    range("gait.run_from_mps", g.run_from_mps, g.walk_to_mps, 20.0)?;
    range("gait.run_reach_deg", g.run_reach_deg, 0.0, 180.0)?;
    range("gait.run_back_hold_deg", g.run_back_hold_deg, 0.0, 90.0)?;
    range("gait.torso_limit_deg", g.torso_limit_deg, 0.0, 180.0)?;
    range("gait.neck_limit_deg", g.neck_limit_deg, 0.0, 180.0)?;
    nonnegative("gait.stand_mps", g.stand_mps, 5.0)?;
    positive("gait.leg_follow_s", g.leg_follow_s, 5.0)?;
    positive("gait.leg_slew_deg_s", g.leg_slew_deg_s, 3_600.0)?;
    range("gait.engage_deg", g.engage_deg, 0.0, 180.0)?;
    range("gait.release_deg", g.release_deg, 0.0, g.engage_deg)?;
    range(
        "gait.stepper_max_mps",
        g.stepper_max_mps,
        g.run_from_mps,
        20.0,
    )
}

fn validate_stepper(s: &StepperTuning) -> Result<(), Invalid> {
    positive("gait.stepper.stance_width_m", s.stance_width_m, 1.0)?;
    nonnegative("gait.stepper.min_gap_m", s.min_gap_m, s.stance_width_m)?;
    positive("gait.stepper.cycle_base_hz", s.cycle_base_hz, 10.0)?;
    nonnegative("gait.stepper.cycle_per_mps", s.cycle_per_mps, 10.0)?;
    range(
        "gait.stepper.cycle_max_hz",
        s.cycle_max_hz,
        s.cycle_base_hz,
        10.0,
    )?;
    range("gait.stepper.swing_share", s.swing_share, 0.05, 0.5)?;
    range(
        "gait.stepper.jog_swing_share",
        s.jog_swing_share,
        s.swing_share,
        0.7,
    )?;
    nonnegative("gait.stepper.jog_from_hz", s.jog_from_hz, 10.0)?;
    range(
        "gait.stepper.jog_full_hz",
        s.jog_full_hz,
        s.jog_from_hz,
        10.0,
    )?;
    range("gait.stepper.stride_crouch_m", s.stride_crouch_m, 0.01, 0.4)?;
    range("gait.stepper.reach_share", s.reach_share, 0.5, 1.0)?;
    positive("gait.stepper.crouch_ease_s", s.crouch_ease_s, 5.0)?;
    nonnegative("gait.stepper.max_drop_m", s.max_drop_m, 0.5)?;
    positive("gait.stepper.swing_min_s", s.swing_min_s, 1.0)?;
    range("gait.stepper.side_lag", s.side_lag, 0.0, 0.5)?;
    range("gait.stepper.lead_across", s.lead_across, 0.0, 1.0)?;
    range(
        "gait.stepper.late_swing_min_share",
        s.late_swing_min_share,
        0.05,
        1.0,
    )?;
    nonnegative("gait.stepper.lift_m", s.lift_m, 0.5)?;
    positive("gait.stepper.lift_full_step_m", s.lift_full_step_m, 2.0)?;
    nonnegative("gait.stepper.ankle_height_m", s.ankle_height_m, 0.3)?;
    nonnegative("gait.stepper.airborne_m", s.airborne_m, 0.5)?;
    positive("gait.stepper.leash_m", s.leash_m, 3.0)?;
    nonnegative("gait.stepper.settle_m", s.settle_m, 1.0)?;
    positive("gait.stepper.settle_step_s", s.settle_step_s, 2.0)?;
    positive("gait.stepper.handback_step_s", s.handback_step_s, 2.0)?;
    nonnegative(
        "gait.stepper.handback_together_mps",
        s.handback_together_mps,
        20.0,
    )?;
    nonnegative("gait.stepper.handback_stagger_s", s.handback_stagger_s, 1.0)?;
    range("gait.stepper.knee_out_deg", s.knee_out_deg, 0.0, 60.0)?;
    nonnegative("gait.stepper.knee_hint_m", s.knee_hint_m, 2.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_core_s_defaults_validate() {
        assert_eq!(validate_gait(&GaitTuning::new()), Ok(()));
        assert_eq!(validate_stepper(&StepperTuning::new()), Ok(()));
        let mut bad = GaitTuning::new();
        bad.stepper_max_mps = bad.run_from_mps - 0.1;
        assert!(
            validate_gait(&bad)
                .unwrap_err()
                .0
                .contains("stepper_max_mps")
        );
    }
}
