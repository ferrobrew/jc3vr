//! The IK body's tuning, read from the shipped `data/body/lower_body_ik.toml` ([`IK_BODY`]): the gate's
//! blend and hand-overs, the FK pelvis's follower, the seeded pose, the climbing feet's casts and
//! braces, the feet's ground probes, the supports' prediction, the HumanIK targets' gains, and the
//! check of the solved feet against their targets.
//!
//! The feet's contact model is the player's settings' (`controllers.body.ik.contact`), not the
//! file's.

use body_rig::{brace::BraceTuning, fk::FkTuning};
use jc3vr_core::{
    config::{Invalid, nonnegative, positive, range},
    data::Data,
};
use serde::Deserialize;

jc3vr_core::data_file! {
    /// The IK body's tuning file.
    pub static IK_BODY: IkBodyTuning = "body/lower_body_ik.toml";
}

/// How Rico's legs and pelvis follow the player's body while standing, climbing, and in the air.
/// Lengths are metres, and shares run from 0 to 1.
///
/// The IK body's tuning file's root. The feet's contact model is the player's settings'
/// (`controllers.body.ik.contact`), not the file's.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IkBodyTuning {
    pub gate: GateTuning,
    /// How smoothly Rico's pelvis and legs follow the body estimate.
    ///
    /// The FK pelvis's follower ([`body_rig::fk`]).
    pub fk: FkTuning,
    pub seed: SeedTuning,
    pub climb: ClimbTuning,
    /// How the feet brace against a wall while climbing.
    ///
    /// The climbing feet's braces ([`body_rig::brace`]).
    pub brace: BraceTuning,
    pub probe: ProbeTuning,
    pub support: SupportTuning,
    pub effectors: EffectorsTuning,
    pub footfalls: FootfallTuning,
    pub check: CheckTuning,
}

impl Data for IkBodyTuning {
    fn validate(&self) -> Result<(), Invalid> {
        self.gate.validate()?;
        positive("fk.smooth_s", self.fk.smooth_s, 5.0)?;
        positive("fk.fallback_blend_s", self.fk.fallback_blend_s, 5.0)?;
        self.seed.validate()?;
        positive("climb.hip_cast_share", self.climb.hip_cast_share, 3.0)?;
        positive("climb.ankle_cast_share", self.climb.ankle_cast_share, 3.0)?;
        validate_brace(&self.brace)?;
        self.probe.validate()?;
        nonnegative("support.max_predict_s", self.support.max_predict_s, 1.0)?;
        self.effectors.validate()?;
        nonnegative("footfalls.repeat_s", self.footfalls.repeat_s, 1.0)?;
        range(
            "footfalls.held_weight",
            self.footfalls.held_weight,
            0.0,
            1.0,
        )?;
        positive("check.ankle_gap_m", self.check.ankle_gap_m, 1.0)?;
        positive("check.ankle_gap_s", self.check.ankle_gap_s, 10.0)
    }
}

/// When the legs take over from the game's animation and how they hand back.
///
/// The solve gate's blend, hand-overs, and seeded pelvis.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GateTuning {
    /// How much of the pelvis's turn and the spine the player's pose takes while walking, from 0
    /// to 1.
    ///
    /// The IK pose's share on the walk.
    pub(crate) walk_weight: f32,
    /// How long a hand-over between the IK pose and a clip takes, seconds.
    pub blend_s: f32,
    /// How long after a hand-over to the walk the IK waits before it takes the standing body back,
    /// seconds, once Rico stands still again.
    pub(crate) resume_s: f32,
    /// How long the game's movement may carry a standing Rico without the stick before the legs
    /// hand over to the walk, seconds. The last root motion of a stop or a turn is shorter.
    ///
    /// The stick and the body rig's committed step hand over at once
    /// ([`crate::controllers::body::ik_body::onset`]).
    pub(crate) walk_onset_s: f32,
    /// The furthest the pelvis is lowered so that the planted feet stay within the legs' reach,
    /// metres.
    pub max_pelvis_drop_m: f32,
    /// In the air, how far the legs move from the player's estimated legs toward a light, relaxed
    /// pose, from 0 to 1.
    pub(crate) air_relax: f32,
    /// The toe joint's height over the ground, metres: a generic anthropometric figure.
    pub toe_height_m: f32,
    /// How far into the hand-over to standing the body's position starts to follow the pelvis,
    /// from 0 to 1.
    ///
    /// The pelvis position's weight from which the root follows the FK pelvis: past half way into
    /// the standing body, so the step commit keeps the root through the start of the blend.
    pub(crate) root_follow_weight: f32,
}

impl GateTuning {
    fn validate(&self) -> Result<(), Invalid> {
        range("gate.walk_weight", self.walk_weight, 0.0, 1.0)?;
        positive("gate.blend_s", self.blend_s, 5.0)?;
        nonnegative("gate.resume_s", self.resume_s, 10.0)?;
        nonnegative("gate.walk_onset_s", self.walk_onset_s, 2.0)?;
        nonnegative("gate.max_pelvis_drop_m", self.max_pelvis_drop_m, 1.0)?;
        range("gate.air_relax", self.air_relax, 0.0, 1.0)?;
        positive("gate.toe_height_m", self.toe_height_m, 0.2)?;
        positive("gate.root_follow_weight", self.root_follow_weight, 1.0)
    }
}

/// How far the legs stretch to keep the feet planted, and the legs' relaxed pose in the air.
///
/// The seeded pose's reach and the legs' light air pose. The air pose's points are given under the
/// hip, as shares of the leg's length: down along the pelvis and ahead of it.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SeedTuning {
    /// The share of the leg's straight length the pelvis's drop keeps the planted feet within, so
    /// the knee keeps a little bend to solve with.
    pub reach_share: f32,
    /// In the relaxed air pose, how far the knee hangs below the hip, as a share of the leg's
    /// length.
    pub(crate) air_knee_down: f32,
    /// In the relaxed air pose, how far the knee sits ahead of the hip, as a share of the leg's
    /// length.
    pub(crate) air_knee_ahead: f32,
    /// In the relaxed air pose, how far the ankle hangs below the hip, as a share of the leg's
    /// length.
    pub(crate) air_ankle_down: f32,
    /// In the relaxed air pose, how far the ankle sits ahead of the hip, as a share of the leg's
    /// length.
    pub(crate) air_ankle_ahead: f32,
}

impl SeedTuning {
    fn validate(&self) -> Result<(), Invalid> {
        positive("seed.reach_share", self.reach_share, 1.0)?;
        range("seed.air_knee_down", self.air_knee_down, 0.0, 1.0)?;
        range("seed.air_knee_ahead", self.air_knee_ahead, -1.0, 1.0)?;
        range("seed.air_ankle_down", self.air_ankle_down, 0.0, 1.0)?;
        range("seed.air_ankle_ahead", self.air_ankle_ahead, -1.0, 1.0)
    }
}

/// How far the climbing feet look for a surface to brace on.
///
/// The climbing feet's casts.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClimbTuning {
    /// How far ahead of the hip a foot looks for a surface, as a share of the leg's length.
    ///
    /// The cast runs from the hip along the facing.
    pub(crate) hip_cast_share: f32,
    /// How far forward and down from the ankle a foot looks for a surface, as a share of the leg's
    /// length.
    pub(crate) ankle_cast_share: f32,
}

/// How the feet find the ground under them.
///
/// The feet's ground probes.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProbeTuning {
    /// How far above the height asked about a probe starts, metres: a step up.
    pub(crate) above_m: f32,
    /// How far below it a probe reaches, metres: a step down; past it, the foot is unsupported.
    pub below_m: f32,
    /// A new ground check this close to an earlier one reuses its answer, metres.
    ///
    /// A request this close to an answer's point, and within
    /// [`same_height_m`](Self::same_height_m) of its height, is answered by it.
    pub(crate) same_point_m: f32,
    /// A new ground check this close in height to an earlier one reuses its answer, metres.
    ///
    /// Taken together with [`same_point_m`](Self::same_point_m).
    pub(crate) same_height_m: f32,
}

impl ProbeTuning {
    fn validate(&self) -> Result<(), Invalid> {
        nonnegative("probe.above_m", self.above_m, 3.0)?;
        nonnegative("probe.below_m", self.below_m, 3.0)?;
        positive(
            "probe.above_m + probe.below_m",
            self.above_m + self.below_m,
            6.0,
        )?;
        nonnegative("probe.same_point_m", self.same_point_m, 0.5)?;
        nonnegative("probe.same_height_m", self.same_height_m, 2.0)
    }
}

/// How the feet keep up with moving ground, such as a vehicle's deck.
///
/// The feet's moving supports.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SupportTuning {
    /// The furthest ahead a moving surface's position is predicted from its speed, seconds: a few
    /// frames.
    ///
    /// The furthest a snapshot is carried forward by its velocities: a few ticks.
    pub(crate) max_predict_s: f32,
}

/// How strongly the legs reach for each target and drag the body along.
///
/// The HumanIK targets' gains at full weight.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EffectorsTuning {
    /// How the hips reach for their position.
    pub hips: Gains,
    /// How firmly the hips hold their orientation through the solve, from 0 to 1.
    ///
    /// The hips effector's rotation reach: the zero rotation offset that holds the seeded pelvis's
    /// orientation.
    pub(crate) hips_rotation_reach: f32,
    /// How firmly the hips resist being displaced by other effectors' pull.
    pub(crate) hips_resist: f32,
    /// How the feet reach for where they are planted or braced. The pull is how much a foot drags
    /// the rest of the body after it.
    ///
    /// The ankle and toe targets.
    pub foot: Gains,
    /// How the knees lean toward their hinted direction: weak, a direction rather than a place.
    pub(crate) knee_hint: Gains,
    /// How the feet reach for their pose in the air.
    ///
    /// The ankle targets in the air.
    pub(crate) air_foot: Gains,
}

impl EffectorsTuning {
    fn validate(&self) -> Result<(), Invalid> {
        for (name, gains) in [
            ("effectors.hips", self.hips),
            ("effectors.foot", self.foot),
            ("effectors.knee_hint", self.knee_hint),
            ("effectors.air_foot", self.air_foot),
        ] {
            range(&format!("{name}.reach"), gains.reach, 0.0, 1.0)?;
            range(&format!("{name}.pull"), gains.pull, 0.0, 1.0)?;
        }
        range(
            "effectors.hips_rotation_reach",
            self.hips_rotation_reach,
            0.0,
            1.0,
        )?;
        range("effectors.hips_resist", self.hips_resist, 0.0, 1.0)
    }
}

/// When the log reports that the solve left a planted foot off its target.
///
/// The check after the solve ([`crate::controllers::body::ik_body::solved`]).
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CheckTuning {
    /// How far a planted ankle may end up from its target after the solve before it counts as
    /// missing it, metres.
    pub(crate) ankle_gap_m: f32,
    /// How long a planted ankle must miss its target before the log reports it, seconds.
    pub(crate) ankle_gap_s: f32,
}

/// How strongly a target is reached for, and how much reaching it drags the body along.
///
/// A target's reach and pull at full weight.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Gains {
    /// How strongly the limb reaches for the target, from 0 to 1.
    pub reach: f32,
    /// How much reaching the target drags the rest of the body after it, from 0 to 1.
    pub pull: f32,
}

/// When a step the mod takes for Rico is heard, and when his animation's own step is.
///
/// The footfalls of the feet the IK and the stick gait place
/// ([`crate::controllers::body::ik_body::footfalls`]).
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FootfallTuning {
    /// How long after a foot is heard to come down a second footstep of the same foot is left out,
    /// seconds, where the foot changes between his animation and the mod in between. Higher drops
    /// more doubled steps; lower risks hearing one foot twice.
    ///
    /// Two footsteps of one source are never too close.
    pub(crate) repeat_s: f32,
    /// How much of a foot the mod must hold before its steps are heard instead of the animation's,
    /// from 0 to 1.
    pub(crate) held_weight: f32,
}

/// Check the braces: the shares ordered so a fresh brace is not let go at once, and the move's
/// time a divisor.
fn validate_brace(brace: &BraceTuning) -> Result<(), Invalid> {
    positive("brace.reach_share", brace.reach_share, 2.0)?;
    range(
        "brace.acquire_share",
        brace.acquire_share,
        0.0,
        brace.reach_share,
    )?;
    range("brace.min_share", brace.min_share, 0.0, brace.acquire_share)?;
    range("brace.min_facing", brace.min_facing, -1.0, 1.0)?;
    nonnegative("brace.knee_m", brace.knee_m, 1.0)?;
    positive("brace.move_s", brace.move_s, 5.0)?;
    nonnegative("brace.arc_m", brace.arc_m, 0.5)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shipped_file_loads_and_validates() {
        assert_eq!(IK_BODY.get().validate(), Ok(()));
    }
}
