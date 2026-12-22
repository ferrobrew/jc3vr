//! The body rig's tuning, read from the shipped `data/body/rig.toml` ([`RIG`]): the pelvis solver's,
//! the step commit's, and the yaw's, the pure core's ([`CoreTuning`]), the step's walk, the torso
//! readout, the head probe, the root's warp test and jump trace, the ledger's obstruction, and the
//! push-back.
//!
//! The feet's contact tuning is a setting (`controllers.body.ik.contact`), not the file's.
//! A tracking recording notes the pelvis, step, and yaw tuning in effect, so `tools/tracking-synth`
//! replays them as recorded; the rest of this file is not recorded, and a replay reads the
//! repository's current values.

use body_rig::{CoreTuning, PelvisTuning, RigTuning, StepTuning, YawTuning, height::WINDOW};
use jc3vr_core::{
    config::{Invalid, nonnegative, positive, range},
    data::Data,
};
use serde::Deserialize;

use crate::tuning::Millis;

jc3vr_core::data_file! {
    /// The body rig's tuning file.
    pub static RIG: BodyRigTuning = "body/rig.toml";
}

/// How Rico's body stands and steps under the player, and how the view is held back at walls.
/// Lengths are metres, angles degrees, and shares run from 0 to 1.
///
/// The body rig's tuning file's root. Every key is required and no other is accepted. The feet's
/// contact tuning is a setting (`controllers.body.ik`), not this file's.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BodyRigTuning {
    /// How far the body may lean and bend over the pelvis before Rico steps.
    pub pelvis: PelvisTuning,
    /// How Rico steps to catch up with the player's neck, and shuffles when the player stands
    /// still.
    pub step: StepTuning,
    /// How the body's legs and chest turn to follow the head.
    pub yaw: YawTuning,
    /// How the standing height is measured, how the hands turn the body, and how the feet keep
    /// contact with the ground.
    ///
    /// The pure core's tuning (`body-rig`'s `CoreTuning`), which `tools/tracking-synth` also reads
    /// from this file when it replays a recording.
    pub core: CoreTuning,
    pub grounded: GroundedFrameTuning,
    pub torso: TorsoTuning,
    pub probe: ProbeTuning,
    pub root: RootTuning,
    pub trace: TraceTuning,
    pub ledger: LedgerTuning,
    pub pushback: PushbackTuning,
}

impl BodyRigTuning {
    /// The pelvis, step, and yaw tuning, as the pure core takes them.
    pub fn tuning(&self) -> RigTuning {
        RigTuning {
            pelvis: self.pelvis,
            step: self.step,
            yaw: self.yaw,
        }
    }
}

impl Data for BodyRigTuning {
    fn validate(&self) -> Result<(), Invalid> {
        validate_solver(self)?;
        validate_core(&self.core)?;
        self.grounded.validate()?;
        range(
            "torso.hip_spacing_share",
            self.torso.hip_spacing_share,
            0.0,
            1.0,
        )?;
        range(
            "torso.chest_limit_deg",
            self.torso.chest_limit_deg,
            0.0,
            180.0,
        )?;
        self.probe.validate()?;
        self.root.validate()?;
        positive("trace.jump_m", self.trace.jump_m, 1.0)?;
        range(
            "ledger.obstructed_share",
            self.ledger.obstructed_share,
            0.0,
            1.0,
        )?;
        self.pushback.validate()
    }
}

/// How Rico walks to catch up with the player, and when the body starts over after leaving the
/// ground.
///
/// The step's walk and the grounded rig's restart.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GroundedFrameTuning {
    /// How far a step pushes the move stick for the game's animation, from 0 to 1. It picks the
    /// walk animation only, not the speed.
    ///
    /// The velocity is the drive's whatever this is; it only picks the clip.
    pub(crate) walk_stick: f32,
    /// A step closer than this to arriving shuffles rather than walks, metres.
    ///
    /// The shuffle is the drive alone, with no stick for the animation.
    pub(crate) walk_gap_m: f32,
    /// How long Rico can be off the ground before the body starts over, facing the head.
    pub resume_after_ms: Millis,
}

impl GroundedFrameTuning {
    fn validate(&self) -> Result<(), Invalid> {
        range("grounded.walk_stick", self.walk_stick, 0.0, 1.0)?;
        nonnegative("grounded.walk_gap_m", self.walk_gap_m, 1.0)?;
        self.resume_after_ms
            .validate("grounded.resume_after_ms", 10_000)
    }
}

/// The proportions and turn limit of the torso the body is built around.
///
/// The torso readout's shape: the torso estimate the grounded rig publishes and the turn the IK
/// reads before its solve.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TorsoTuning {
    /// The distance between the hip joints as a share of the distance between the shoulder joints:
    /// a generic anthropometric figure.
    pub(crate) hip_spacing_share: f32,
    /// The furthest the chest is turned from the character's facing, degrees.
    pub(crate) chest_limit_deg: f32,
}

/// How the view darkens when the player's head goes into a wall or the ground.
///
/// The head-through-geometry probe and its fade.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProbeTuning {
    /// How far above the eyes the terrain check starts, metres: deeper than the full fade, and
    /// short enough that the heightfield over a tunnel or a bunker is never in reach.
    pub(crate) terrain_reach_m: f32,
    /// How deep past the obstruction the head may go before the view starts to darken, metres.
    pub(crate) head_fade_start_m: f32,
    /// How deep past the obstruction the view is fully dark, metres.
    pub(crate) head_fade_full_m: f32,
    /// How far to either side of the eyes the head is checked, metres: about the head's half-width.
    ///
    /// The outer rays of the probe's fan run this far from the eye centre.
    pub(crate) fan_half_width_m: f32,
}

impl ProbeTuning {
    fn validate(&self) -> Result<(), Invalid> {
        positive("probe.terrain_reach_m", self.terrain_reach_m, 10.0)?;
        nonnegative("probe.head_fade_start_m", self.head_fade_start_m, 1.0)?;
        range(
            "probe.head_fade_full_m",
            self.head_fade_full_m,
            self.head_fade_start_m,
            2.0,
        )?;
        nonnegative("probe.fan_half_width_m", self.fan_half_width_m, 0.5)
    }
}

/// How the body settles after leaving a seat, checks its headroom, and spots a teleport.
///
/// The root's seat exits, headroom, and warp test.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RootTuning {
    /// On leaving a seat, the gap past which the head is put back over the body instead of the body
    /// stepping to it, metres.
    ///
    /// World metres.
    pub(crate) exit_rebase_m: f32,
    /// Where the headroom ray starts above the feet, metres: above a step the character stands on.
    pub(crate) headroom_ray_start_m: f32,
    /// The shortest single-tick jump of the body, metres, that counts as a teleport the game made
    /// without announcing it.
    pub(crate) warp_min_m: f32,
    /// How many times what the body's speed covers in the tick a jump must also exceed to count as
    /// a teleport, so that fast vehicles and dives never trip it.
    pub(crate) warp_speed_factor: f32,
}

impl RootTuning {
    fn validate(&self) -> Result<(), Invalid> {
        positive("root.exit_rebase_m", self.exit_rebase_m, 10.0)?;
        nonnegative("root.headroom_ray_start_m", self.headroom_ray_start_m, 2.0)?;
        positive("root.warp_min_m", self.warp_min_m, 1_000.0)?;
        positive("root.warp_speed_factor", self.warp_speed_factor, 100.0)
    }
}

/// How a sudden jump of the body's position is spotted.
///
/// The root trace's jump test.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TraceTuning {
    /// How far Rico may move in a moment beyond what his walk explains before it counts as a jump,
    /// metres. Above a stair's pop and the body's own settling.
    ///
    /// The root's move in a tick beyond what the wanted velocity explains.
    pub jump_m: f32,
}

/// How a step blocked by an obstacle is spotted.
///
/// The step drive's ledger.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LedgerTuning {
    /// The share of a step's intended movement below which the step counts as blocked.
    ///
    /// Compares the credited drive with the requested one.
    pub(crate) obstructed_share: f32,
}

/// How the view is held back when the player walks into a wall Rico cannot pass.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PushbackTuning {
    /// How far the view may go past Rico while a step is blocked, metres.
    ///
    /// Measured from the root while the player's step drive is obstructed.
    pub(crate) obstructed_m: f32,
    /// How far the view may go past Rico while the game's animation carries him, metres: only a
    /// runaway gap.
    ///
    /// Applies while the drive is suspended.
    pub authored_m: f32,
    /// How far the view may go past Rico while climbing, metres: about an arm's-length lean.
    pub reach_m: f32,
    /// The smallest gap that counts as obstructed, metres.
    pub(crate) min_gap_m: f32,
    /// The most the view is slid back in one push, metres; past it the view fades.
    pub(crate) debt_cap_m: f32,
    /// How far past the threshold, with the cap spent, the fade reaches black, metres.
    pub(crate) fade_span_m: f32,
    /// How long the gap must stay calm for the push to end, seconds.
    pub(crate) reset_s: f32,
    /// The share of the allowed gap the view must stay under to count as calm.
    pub(crate) calm_share: f32,
}

impl PushbackTuning {
    fn validate(&self) -> Result<(), Invalid> {
        positive("pushback.obstructed_m", self.obstructed_m, 2.0)?;
        positive("pushback.authored_m", self.authored_m, 2.0)?;
        positive("pushback.reach_m", self.reach_m, 2.0)?;
        nonnegative("pushback.min_gap_m", self.min_gap_m, 1.0)?;
        positive("pushback.debt_cap_m", self.debt_cap_m, 2.0)?;
        positive("pushback.fade_span_m", self.fade_span_m, 2.0)?;
        nonnegative("pushback.reset_s", self.reset_s, 5.0)?;
        range("pushback.calm_share", self.calm_share, 0.0, 1.0)
    }
}

/// Check the pelvis, step, and yaw tuning: every value finite and in range, and the pairs that
/// must be ordered.
fn validate_solver(file: &BodyRigTuning) -> Result<(), Invalid> {
    let p = &file.pelvis;
    let s = &file.step;
    let y = &file.yaw;
    let e = &y.estimate;
    let checks = [
        ("pelvis.lean_radius_m", p.lean_radius_m, 0.0, 1.0),
        ("pelvis.back_radius_m", p.back_radius_m, 0.0, 1.0),
        ("pelvis.max_lean_m", p.max_lean_m, 0.05, 1.5),
        ("pelvis.forward_bend_deg", p.forward_bend_deg, 1.0, 89.0),
        ("pelvis.side_bend_deg", p.side_bend_deg, 1.0, 89.0),
        ("pelvis.back_bend_deg", p.back_bend_deg, 1.0, 89.0),
        ("pelvis.hand_reach_m", p.hand_reach_m, 0.0, 1.5),
        ("pelvis.hand_lean_m", p.hand_lean_m, 0.0, 0.5),
        ("step.commit_m", s.commit_m, 0.0, 1.0),
        ("step.arrive_m", s.arrive_m, 0.005, 0.5),
        ("step.response_s", s.response_s, 0.02, 5.0),
        ("step.max_speed_mps", s.max_speed_mps, 0.05, 6.0),
        ("step.settle_speed_mps", s.settle_speed_mps, 0.0, 2.0),
        ("step.settle_done_m", s.settle_done_m, 0.0, 0.5),
        ("step.settle_s", s.settle_s, 0.0, 10.0),
        ("step.give_up_s", s.give_up_s, 0.1, 30.0),
        ("step.drift_min_m", s.drift_min_m, 0.0, 0.5),
        ("step.drift_after_s", s.drift_after_s, 0.0, 30.0),
        ("step.drift_steady_mps", s.drift_steady_mps, 0.0, 2.0),
        ("step.drift_speed_mps", s.drift_speed_mps, 0.0, 2.0),
        ("step.follow_response_s", s.follow_response_s, 0.02, 5.0),
        ("yaw.chest_clamp_deg", y.chest_clamp_deg, 0.0, 120.0),
        ("yaw.chest_follow_s", y.chest_follow_s, 0.0, 5.0),
        ("yaw.turn_deg", y.turn_deg, 0.0, 180.0),
        ("yaw.sustain_deg", y.sustain_deg, 0.0, 180.0),
        ("yaw.sustain_s", y.sustain_s, 0.0, 30.0),
        ("yaw.moving_deadzone_deg", y.moving_deadzone_deg, 0.0, 120.0),
        ("yaw.moving_sustain_s", y.moving_sustain_s, 0.0, 10.0),
        ("yaw.settle_deg", y.settle_deg, 0.0, 60.0),
        ("yaw.slew_deg_s", y.slew_deg_s, 1.0, 2000.0),
        ("yaw.steady_deg", y.steady_deg, 0.0, 90.0),
        ("yaw.steady_s", y.steady_s, 0.0, 60.0),
        ("yaw.steady_settle_deg", y.steady_settle_deg, 0.0, 180.0),
        ("yaw.steady_slew_deg_s", y.steady_slew_deg_s, 1.0, 2000.0),
        ("yaw.look_down_deg", y.look_down_deg, 0.0, 90.0),
        ("yaw.look_down_full_deg", y.look_down_full_deg, 0.0, 90.0),
        ("yaw.hand_bias", y.hand_bias, 0.0, 1.0),
        ("yaw.hand_min_m", y.hand_min_m, 0.0, 1.5),
        ("yaw.estimate.blend_s", e.blend_s, 0.0, 10.0),
        ("yaw.estimate.smooth_s", e.smooth_s, 0.0, 5.0),
        ("yaw.estimate.deadband_deg", e.deadband_deg, 0.0, 90.0),
        (
            "yaw.estimate.look_down_band_deg",
            e.look_down_band_deg,
            0.0,
            90.0,
        ),
        ("yaw.estimate.slew_deg_s", e.slew_deg_s, 1.0, 2000.0),
        ("yaw.estimate.centre_deg_s", e.centre_deg_s, 0.0, 360.0),
        ("yaw.estimate.still_deg_s", e.still_deg_s, 0.0, 360.0),
        ("yaw.estimate.still_s", e.still_s, 0.0, 30.0),
        ("yaw.estimate.chest_weight", e.chest_weight, 0.0, 1.0),
        ("yaw.estimate.stick_blend_s", e.stick_blend_s, 0.0, 10.0),
        ("yaw.estimate.fresh_s", e.fresh_s, 0.0, 5.0),
        ("yaw.estimate.stale_s", e.stale_s, 0.0, 10.0),
    ];
    for (name, value, min, max) in checks {
        range(name, value, min, max)?;
    }
    if y.look_down_full_deg < y.look_down_deg {
        return Err(Invalid(format!(
            "yaw.look_down_full_deg ({}) is below look_down_deg ({})",
            y.look_down_full_deg, y.look_down_deg
        )));
    }
    if e.stale_s <= e.fresh_s {
        return Err(Invalid(format!(
            "yaw.estimate.stale_s ({}) is not above fresh_s ({})",
            e.stale_s, e.fresh_s
        )));
    }
    if s.settle_done_m > s.arrive_m {
        return Err(Invalid(format!(
            "step.settle_done_m ({}) is above arrive_m ({})",
            s.settle_done_m, s.arrive_m
        )));
    }
    Ok(())
}

/// Check the pure core's tuning: the divisors positive, the shares in range, and the samples the
/// standing height needs within the ones it holds.
fn validate_core(core: &CoreTuning) -> Result<(), Invalid> {
    let grounded = &core.grounded;
    range(
        "core.grounded.level_gaze_deg",
        grounded.level_gaze_deg,
        0.0,
        90.0,
    )?;
    nonnegative(
        "core.grounded.head_speed_smoothing_s",
        grounded.head_speed_smoothing_s,
        5.0,
    )?;
    let height = &core.height;
    positive("core.height.sample_s", height.sample_s, 5.0)?;
    if !(1..=WINDOW).contains(&height.min_samples) {
        return Err(Invalid(format!(
            "core.height.min_samples must be in [1, {WINDOW}], got {}",
            height.min_samples
        )));
    }
    nonnegative("core.height.max_drift_m", height.max_drift_m, 1.0)?;
    range("core.height.percentile", height.percentile, 0.0, 1.0)?;
    positive("core.yaw.hand_full_m", core.yaw.hand_full_m, 2.0)?;
    nonnegative("core.yaw.turning_deg_s", core.yaw.turning_deg_s, 360.0)?;
    let contact = &core.contact;
    nonnegative(
        "core.contact.velocity_smoothing_s",
        contact.velocity_smoothing_s,
        5.0,
    )?;
    nonnegative("core.contact.heel_m", contact.heel_m, 0.5)?;
    range(
        "core.contact.follow_up_share",
        contact.follow_up_share,
        0.0,
        1.0,
    )?;
    positive("core.contact.rise_m", contact.rise_m, 1.0)?;
    nonnegative("core.contact.rise_s", contact.rise_s, 10.0)?;
    range("core.contact.narrow_share", contact.narrow_share, 0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use body_rig::yaw::{YawFollow, YawInput};

    use super::*;

    #[test]
    fn the_shipped_file_loads_and_validates() {
        assert_eq!(RIG.get().validate(), Ok(()));
    }

    /// The stick walks Rico along the head's heading, so a head held off the legs is the walk's
    /// direction: on 18 December the legs walked 20 to 30 degrees off it for over a second, inside
    /// the moving deadzone, and never turned.
    #[test]
    fn a_stick_walk_turns_the_facing_to_a_head_held_aside_and_not_to_a_glance() {
        let yaw = RIG.get().yaw;
        let dt = 1.0 / 90.0;
        let input = |head_deg: f32, moving| YawInput {
            head_yaw: head_deg.to_radians(),
            head_pitch: 0.0,
            hands: None,
            moving,
            dt,
        };
        let walk = |head_deg: f32, seconds: f32| {
            let mut follow = YawFollow::new();
            follow.update(&input(0.0, false), &yaw);
            let mut facing = 0.0;
            for _ in 0..(seconds / dt) as usize {
                facing = follow.update(&input(head_deg, true), &yaw);
            }
            facing.to_degrees()
        };
        // Held aside, the facing comes round to it.
        let facing = walk(35.0, 1.0);
        assert!((35.0 - facing).abs() <= yaw.settle_deg, "{facing}");
        // A look part of the way, or a brief one further, leaves the hips and what hangs on them
        // where they are: the stick gait keeps the legs on the walk meanwhile.
        assert_eq!(walk(20.0, 1.0), 0.0);
        assert_eq!(walk(35.0, 0.25), 0.0);
    }

    #[test]
    fn a_solver_value_out_of_range_or_out_of_order_is_named() {
        let mut bad = *RIG.get();
        bad.step.response_s = f32::NAN;
        assert!(bad.validate().unwrap_err().0.contains("step.response_s"));
        bad = *RIG.get();
        bad.yaw.hand_bias = 2.0;
        assert!(bad.validate().unwrap_err().0.contains("yaw.hand_bias"));
        bad = *RIG.get();
        bad.yaw.estimate.stale_s = bad.yaw.estimate.fresh_s;
        assert!(bad.validate().unwrap_err().0.contains("stale_s"));
        bad = *RIG.get();
        bad.step.settle_done_m = bad.step.arrive_m + 0.01;
        assert!(bad.validate().unwrap_err().0.contains("settle_done_m"));
    }

    #[test]
    fn the_pure_core_takes_the_files_three_tables() {
        let file = RIG.get();
        let tuning = file.tuning();
        assert_eq!(
            (tuning.pelvis, tuning.step, tuning.yaw),
            (file.pelvis, file.step, file.yaw)
        );
    }
}
