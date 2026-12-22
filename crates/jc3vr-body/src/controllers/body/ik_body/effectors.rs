//! The IK body's HumanIK targets: the hips held on the seeded pelvis, the ankles and toes on the
//! planted contacts or the air pose, and the knees hinted, each owned outright against the game's
//! locomotion IK task at full weight and handed back to it as the weight falls.
//!
//! The locomotion IK task queues targets on the hips and the feet every on-foot tick before the
//! solve gate ([`NLocoIKTask_Update`](jc3gi::animation::arm_aim_ik::NLocoIKTask_Update)). A pass
//! holds one target per effector and a later queue overwrites it in place
//! ([`HumanIK::AddEffectorTargetPosition`]), so each target here replaces the game's, at the game's
//! own target mixed toward the IK's by the weight, with the reach, pull, and resistance mixed the
//! same way. The targets are queued without the blend-out flag, so on the first tick the IK stops
//! queuing them they are dropped rather than left steering while their reach decays.
//!
//! The hips' orientation is held with a zero rotation offset: the solver applies a rotation target
//! as an offset onto the pose as it stands before the solve
//! ([`HumanIK::UpdateEffectorsFromTargets`]), which is the seeded pose, so a zero offset with full
//! reach and resistance keeps the seeded pelvis's orientation through the solve.
//!
//! Every target is queued at [`SOLVE_STEP`], and what was queued is kept for the check after the
//! solve ([`crate::controllers::body::ik_body::solved`]).
//!
//! A foot with no target of its own while Rico stands or settles (an idle's foot not yet planted,
//! or a settle's, which stands on the clip's feet) is held where the clip has it: by the game's own
//! target where the locomotion task queued one, solved now with the legs, or else by one at the
//! clip's ankle and toe. Otherwise the clip's leg would hang from the moved pelvis, into the ground.
//!
//! While the stick gait turns the legs ([`crate::controllers::body::ik_body::gait`]), the game's
//! own ankle and toe targets, which it placed under the clip's legs before the gait turned them,
//! are turned with the posture, so they stay under the turned legs with the height the game gave
//! them; and each foot the gait's stepper holds is placed at its ankle, toe, and knee hint. The
//! game's own hips target comes down with the hips the gait lowers for those feet, or the solve
//! would raise them back out of the legs' reach.

use body_rig::math::angle::forward;
use glam::{Quat, Vec3};
use jc3gi::{
    animation::ik::{HumanIK, Pass, SolveStep},
    types::math::Vector3,
};

use crate::controllers::body::{
    ik_body::{
        STATE,
        gait::GaitFoot,
        gate::ClipFoot,
        solved::{Applied, AppliedTarget},
        tuning::{EffectorsTuning, Gains, IK_BODY},
    },
    procedural::{
        rig::{Rig, RigBone},
        solver::pose::RigPose,
    },
};

/// Queue the targets [`prepare`](crate::controllers::body::ik_body::gate::prepare) left for this
/// tick on the `MAIN` pass of `hik`, for the written `pose`. Returns how many it queued.
///
/// # Safety
///
/// `hik` must be the live local character's solver, inside its pose-finalization pass before the
/// `MAIN` solve, on the thread running it; `rig` must be the rig of its skeleton and `pose` the
/// pose written this tick.
pub(crate) unsafe fn queue(hik: &mut HumanIK, rig: &Rig, pose: &RigPose) -> usize {
    let targets = STATE.lock().targets.take();
    let Some(targets) = targets else {
        STATE.lock().forget_solve();
        return 0;
    };
    let w = targets.weights;
    let gains = &IK_BODY.get().effectors;
    let mut queued = 0;
    let mut applied = Applied::default();
    let mut writer = Writer { hik, rig, pose };
    if let Some(gait) = targets.gait.filter(|gait| gait.drop_m > 0.0) {
        let lower = Vec3::NEG_Y * gait.drop_m;
        queued +=
            usize::from(unsafe { writer.move_game(RigBone::Hips, |hips| hips + lower) }.is_some());
    }
    if w.pelvis_position > 0.0 {
        let hips = pose.position(RigBone::Hips);
        applied.hips = unsafe { writer.place(RigBone::Hips, hips, w.pelvis_position, gains.hips) };
        queued += usize::from(applied.hips.is_some());
        queued += usize::from(unsafe {
            writer.hold_rotation(
                RigBone::Hips,
                w.pelvis_orientation,
                gains.hips_rotation_reach,
                gains.hips_resist,
            )
        });
    }
    let feet = [
        (RigBone::LeftFoot, RigBone::LeftToeBase, RigBone::LeftLeg),
        (RigBone::RightFoot, RigBone::RightToeBase, RigBone::RightLeg),
    ];
    // The turn of the gait's posture, which the game's own foot targets turn with.
    let turn = targets
        .gait
        .map(|gait| (gait.turn, gait.pivot))
        .filter(|(turn, _)| *turn != Quat::IDENTITY);
    for (i, (ankle, toe, knee)) in feet.into_iter().enumerate() {
        let foot = gains.foot;
        let hint = gains.knee_hint;
        let stepped = targets
            .gait
            .and_then(|gait| gait.feet[i])
            .filter(|step| step.weight > 0.0);
        // A foot the standing body has planted at full weight is its own; one the stepper holds
        // is the gait's until then.
        let planted = w.feet >= 1.0 && targets.planted[i] && targets.feet[i].is_some();
        if let Some(step) = stepped.filter(|_| !planted) {
            let placed = unsafe { writer.step(step, [ankle, toe, knee], gains) };
            applied.ankles[i] = placed.ankle;
            applied.stepped[i] = step.planted && step.weight >= 1.0;
            applied.stretch[i] = step.stretch;
            queued += placed.queued;
            continue;
        }
        if let Some((turn, pivot)) = turn
            && !(w.feet > 0.0 && targets.feet[i].is_some())
            && targets.braces[i].is_none()
            && !(w.air_legs > 0.0 && targets.air_ankles.is_some())
        {
            // The game's own targets were placed under the unturned clip; a foot with no target
            // of the IK body's own keeps the game's, turned with the posture.
            let turned = |at: Vec3| pivot + turn * (at - pivot);
            let ankle_at = unsafe { writer.move_game(ankle, turned) };
            queued += usize::from(ankle_at.is_some());
            queued += usize::from(unsafe { writer.move_game(toe, turned) }.is_some());
            if ankle_at.is_some() {
                applied.ankles[i] = ankle_at;
                if targets.clip_feet.is_none() {
                    continue;
                }
            }
        }
        if w.feet > 0.0
            && let Some((brace, share)) = targets.braces[i]
        {
            // A braced foot mixes from the hanging leg's air pose toward its brace by the brace's
            // share, so a foot taking or leaving the face moves rather than jumps.
            let air = targets.air_ankles.map(|ankles| ankles[i]);
            let ankle_at = air.map_or(brace.ankle, |a| a.lerp(brace.ankle, share));
            let knee_at = targets.knees[i].lerp(brace.knee, share);
            let weight = if air.is_some() {
                w.feet.max(w.air_legs)
            } else {
                w.feet * share
            };
            applied.ankles[i] = unsafe { writer.place(ankle, ankle_at, weight, foot) };
            queued += usize::from(applied.ankles[i].is_some());
            queued += usize::from(
                unsafe { writer.place(toe, brace.toe, w.feet * share, foot) }.is_some(),
            );
            queued += usize::from(unsafe { writer.place(knee, knee_at, weight, hint) }.is_some());
        } else if w.feet > 0.0
            && let Some(target) = targets.feet[i]
        {
            let ground = target.ankle.y - targets.ankle_height_m;
            let ahead = forward(target.yaw) * targets.toe_ahead_m;
            let toe_at = Vec3::new(
                target.ankle.x + ahead.x,
                ground + targets.toe_height_m,
                target.ankle.z + ahead.y,
            );
            applied.ankles[i] = unsafe { writer.place(ankle, target.ankle, w.feet, foot) };
            applied.planted[i] = targets.planted[i] && w.feet >= 1.0;
            queued += usize::from(applied.ankles[i].is_some());
            queued += usize::from(unsafe { writer.place(toe, toe_at, w.feet, foot) }.is_some());
            queued += usize::from(
                unsafe { writer.place(knee, targets.knees[i], w.feet, hint) }.is_some(),
            );
        } else if w.air_legs > 0.0
            && let Some(ankles) = targets.air_ankles
        {
            let air = gains.air_foot;
            applied.ankles[i] = unsafe { writer.place(ankle, ankles[i], w.air_legs, air) };
            queued += usize::from(applied.ankles[i].is_some());
            queued += usize::from(
                unsafe { writer.place(knee, targets.knees[i], w.air_legs, hint) }.is_some(),
            );
        } else if w.feet > 0.0
            && let Some(clip) = targets.clip_feet
        {
            let turned = |at: Vec3| turn.map_or(at, |(turn, pivot)| pivot + turn * (at - pivot));
            let clip = clip.map(|foot| ClipFoot {
                ankle: turned(foot.ankle),
                toe: turned(foot.toe),
            });
            let held = unsafe { writer.hold_on_clip(ankle, clip[i].ankle, w.feet, foot) };
            applied.ankles[i] = held.map(|held| held.target);
            queued += usize::from(held.is_some_and(|held| held.queued));
            queued += usize::from(
                unsafe { writer.hold_on_clip(toe, clip[i].toe, w.feet, foot) }
                    .is_some_and(|held| held.queued),
            );
            queued += usize::from(
                unsafe { writer.place(knee, targets.knees[i], w.feet, hint) }.is_some(),
            );
        }
    }
    let mut state = STATE.lock();
    state.status.targets_queued = queued;
    state.applied = Some(applied);
    queued
}

/// The step every target is queued at. A pass solves at the highest step its targets carry
/// ([`SolveStep`]), and the hands' targets on the same pass carry [`SolveStep::UPPER_BODY`], whose
/// mask leaves out the lower body: only the full body's mask holds both the legs and the hands'
/// pull stages, so only it outranks the hands without dropping their pull.
pub(crate) const SOLVE_STEP: SolveStep = SolveStep::FULL_BODY;

/// The targets of a foot the gait's stepper holds: the ankle's, if queued, and how many were
/// queued.
#[derive(Debug, Copy, Clone, PartialEq)]
struct Stepped {
    ankle: Option<AppliedTarget>,
    queued: usize,
}

/// The target a foot is held on the clip's place by, and whether it was queued here rather than
/// left as the game queued it.
#[derive(Debug, Copy, Clone, PartialEq)]
struct Held {
    target: AppliedTarget,
    queued: bool,
}

/// The solver and the pose the targets are queued against.
struct Writer<'a> {
    hik: &'a mut HumanIK,
    rig: &'a Rig,
    pose: &'a RigPose,
}

impl Writer<'_> {
    /// The effector driving `bone`, if the characterization maps one.
    unsafe fn effector(&self, bone: RigBone) -> Option<i32> {
        let index = u32::try_from(self.rig.skeleton_index(bone)).ok()?;
        let effector = unsafe { self.hik.GetEffectorIdFromBoneIndex(index) };
        (effector >= 0 && (effector as u64) < HumanIK::EFFECTOR_SLOTS).then_some(effector)
    }

    /// Queue a position target on `bone`'s effector at the game's own target (or the bone where
    /// the game queued none) mixed toward `ours` by `weight`, with the reach and pull mixed from
    /// the game's toward `gains`. Returns the target it queued, if it queued one.
    unsafe fn place(
        &mut self,
        bone: RigBone,
        ours: Vec3,
        weight: f32,
        gains: Gains,
    ) -> Option<AppliedTarget> {
        let weight = weight.clamp(0.0, 1.0);
        if weight <= 0.0 || !ours.is_finite() {
            return None;
        }
        let skeleton_bone = u32::try_from(self.rig.skeleton_index(bone)).ok()?;
        let effector = unsafe { self.effector(bone) }?;
        let slot = effector as usize;
        let game = unsafe { live_position(self.hik, effector) };
        let from = game.unwrap_or(self.pose.position(bone));
        let at = from.lerp(ours, weight);
        let target = Vector3 {
            data: [at.x, at.y, at.z],
        };
        if !target.data.iter().all(|v| v.is_finite()) {
            return None;
        }
        let (game_reach, game_pull) = match game {
            Some(_) => (self.hik.m_TargetReachT[slot], self.hik.m_TargetPull[slot]),
            None => (0.0, 0.0),
        };
        unsafe {
            self.hik.AddEffectorTargetPosition(
                effector,
                &target,
                SOLVE_STEP,
                Pass::MAIN,
                false,
                INTERPOLATION_RATE,
                false,
                BLEND_OUT_RATE,
            );
        }
        self.hik.m_TargetReachT[slot] = lerp(game_reach, gains.reach, weight);
        self.hik.m_TargetPull[slot] = lerp(game_pull, gains.pull, weight);
        Some(AppliedTarget {
            bone: skeleton_bone,
            at,
        })
    }

    /// Hold `bone` where the clip has it: by the game's live target on its effector, left as the game
    /// queued it, or else by one queued at `clip` (model space) mixed in by `weight` with `gains`.
    unsafe fn hold_on_clip(
        &mut self,
        bone: RigBone,
        clip: Vec3,
        weight: f32,
        gains: Gains,
    ) -> Option<Held> {
        let skeleton_bone = u32::try_from(self.rig.skeleton_index(bone)).ok()?;
        let effector = unsafe { self.effector(bone) }?;
        match unsafe { live_position(self.hik, effector) } {
            Some(game) => Some(Held {
                target: AppliedTarget {
                    bone: skeleton_bone,
                    at: game,
                },
                queued: false,
            }),
            None => unsafe { self.place(bone, clip, weight, gains) }.map(|target| Held {
                target,
                queued: true,
            }),
        }
    }

    /// Place the ankle, toe, and knee hint (`bones`, in that order) of a foot the gait's stepper
    /// holds at `step`'s targets and weight, with the feet's gains.
    unsafe fn step(
        &mut self,
        step: GaitFoot,
        bones: [RigBone; 3],
        gains: &EffectorsTuning,
    ) -> Stepped {
        let [ankle, toe, knee] = bones;
        let at = unsafe { self.place(ankle, step.ankle, step.weight, gains.foot) };
        let toe_at = unsafe { self.place(toe, step.toe, step.weight, gains.foot) };
        let knee_at = unsafe { self.place(knee, step.knee, step.weight, gains.knee_hint) };
        Stepped {
            ankle: at,
            queued: [at, toe_at, knee_at].iter().flatten().count(),
        }
    }

    /// Move the game's live target on `bone`'s effector to where `moved` takes it, model space,
    /// keeping its reach and pull. Returns the target it queued, if the game had one.
    unsafe fn move_game(
        &mut self,
        bone: RigBone,
        moved: impl FnOnce(Vec3) -> Vec3,
    ) -> Option<AppliedTarget> {
        let skeleton_bone = u32::try_from(self.rig.skeleton_index(bone)).ok()?;
        let effector = unsafe { self.effector(bone) }?;
        let slot = effector as usize;
        let at = moved(unsafe { live_position(self.hik, effector) }?);
        if !at.is_finite() {
            return None;
        }
        let (reach, pull) = (self.hik.m_TargetReachT[slot], self.hik.m_TargetPull[slot]);
        unsafe {
            self.hik.AddEffectorTargetPosition(
                effector,
                &Vector3 {
                    data: [at.x, at.y, at.z],
                },
                SOLVE_STEP,
                Pass::MAIN,
                false,
                INTERPOLATION_RATE,
                false,
                BLEND_OUT_RATE,
            );
        }
        self.hik.m_TargetReachT[slot] = reach;
        self.hik.m_TargetPull[slot] = pull;
        Some(AppliedTarget {
            bone: skeleton_bone,
            at,
        })
    }

    /// Queue a zero rotation offset on `bone`'s effector, holding it as the seeded pose stands, in
    /// place of the game's offset scaled by what is left of `weight`, with the rotation reach and
    /// the resistance mixed from the game's toward `reach` and `resist`. Returns whether it queued
    /// one.
    unsafe fn hold_rotation(
        &mut self,
        bone: RigBone,
        weight: f32,
        reach: f32,
        resist: f32,
    ) -> bool {
        let weight = weight.clamp(0.0, 1.0);
        if weight <= 0.0 {
            return false;
        }
        let Some(effector) = (unsafe { self.effector(bone) }) else {
            return false;
        };
        let slot = effector as usize;
        let game = unsafe { live_rotation(self.hik, effector) };
        let (axis, angle) = game.unwrap_or((Vec3::Y, 0.0));
        let axis = Vector3 {
            data: [axis.x, axis.y, axis.z],
        };
        let angle = angle * (1.0 - weight);
        if !angle.is_finite() || !axis.data.iter().all(|v| v.is_finite()) {
            return false;
        }
        let (game_reach, game_resist) = match game {
            Some(_) => (self.hik.m_TargetReachR[slot], self.hik.m_TargetResist[slot]),
            None => (0.0, 0.0),
        };
        unsafe {
            self.hik.AddEffectorTargetRotationVector(
                effector,
                angle,
                &axis,
                SOLVE_STEP,
                Pass::MAIN,
                false,
                INTERPOLATION_RATE,
                false,
                BLEND_OUT_RATE,
            );
        }
        self.hik.m_TargetReachR[slot] = lerp(game_reach, reach, weight);
        self.hik.m_TargetResist[slot] = lerp(game_resist, resist, weight);
        true
    }
}

/// The interpolation and blend-out rates the targets carry; both flags are off, so the rates only
/// fill the entry as the game's own foot targets fill it.
const INTERPOLATION_RATE: f32 = 3.0;
const BLEND_OUT_RATE: f32 = 1.5;

fn lerp(from: f32, to: f32, t: f32) -> f32 {
    let from = if from.is_finite() { from } else { 0.0 };
    from + (to - from) * t
}

/// The position of the live `MAIN` position target on `effector`, model space, when the pass has
/// one queued this tick.
///
/// # Safety
///
/// As [`queue`].
unsafe fn live_position(hik: &HumanIK, effector: i32) -> Option<Vec3> {
    let positions = &hik.m_PassInfo[Pass::MAIN as usize].m_EffectorTargetPositions;
    unsafe { positions.as_slice() }
        .iter()
        .find(|entry| entry.effector == effector && entry.is_valid)
        .map(|entry| Vec3::from_array(entry.effector_position.data))
}

/// The axis and angle of the live `MAIN` rotation target on `effector`, when the pass has one
/// queued this tick.
///
/// # Safety
///
/// As [`queue`].
unsafe fn live_rotation(hik: &HumanIK, effector: i32) -> Option<(Vec3, f32)> {
    let rotations = &hik.m_PassInfo[Pass::MAIN as usize].m_EffectorTargetRotations;
    unsafe { rotations.as_slice() }
        .iter()
        .find(|entry| entry.effector == effector && entry.is_valid)
        .map(|entry| {
            (
                Vec3::from_array(entry.effector_rotation_axis.data),
                entry.effector_rotation_angle,
            )
        })
        .and_then(|(axis, angle)| Some((axis.try_normalize()?, angle)))
        .filter(|(_, angle)| angle.is_finite())
}
