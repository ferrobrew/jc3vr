//! One controller-driven hand's wrist targets queued on HumanIK's `MAIN` pass, and the skeleton
//! lookups they are built from.

use std::time::Duration;

use body_rig::math::Side;
use glam::{Mat4, Quat, Vec3};
use jc3gi::{
    animation::ik::{Effector, Pass, SolveStep},
    character::character::{
        AnimationController, Character, CharacterLodFlags, SafeBoneIndex, get_Character_EnableHIK,
    },
    types::math::Vector3,
};
use jc3vr_core::{hash::hashlittle, published::Stamp};
use jc3vr_input::frame::{Hand, Pose};
use jc3vr_view::{controllers::cockpit::CockpitTransform, headpose};
use parking_lot::Mutex;

use crate::{
    controllers::{
        body::procedural::{ArmContext, solver::arms::elbow_hint},
        hands::{
            ActiveHands, CockpitHand,
            ik::{
                HandIkSkip, HandIkStatus, KNUCKLES_LOGGED, LIVE_TARGET_LOGGED, TargetOwner,
                TickTarget, UNMAPPED_LOGGED, log_once,
            },
            late, pose as hand_pose, reach,
            rig::TickArm,
            tuning::HANDS,
        },
    },
    hooks::character::body_ik,
};

/// A bone's skeleton index by name, or `None` when the lookup fails (the root index, which a
/// failed lookup can resolve to, or an implausible index).
///
/// # Safety
///
/// `controller` must be live.
pub unsafe fn bone_index(controller: &AnimationController, name: &str) -> Option<u32> {
    let index = unsafe { controller.GetBoneIndex(hashlittle(name.as_bytes())) };
    (index != 0 && index <= late::MAX_BONE_INDEX).then_some(index)
}

/// The index and middle knuckles (the proximal phalanges) of `hand`.
pub(crate) fn knuckle_names(hand: Hand) -> [&'static str; 2] {
    match hand {
        Hand::Left => ["LeftHandIndex1", "LeftHandMiddle1"],
        Hand::Right => ["RightHandIndex1", "RightHandMiddle1"],
    }
}

/// What one hand's targets are queued from, besides the active hands.
pub(super) struct HandRequest {
    pub(super) hand: Hand,
    /// The tier weight.
    pub(super) weight: f32,
    /// The character's arm on this side as read this tick, if measured.
    pub(super) arm: Option<TickArm>,
    /// Whether the body IK queued a position target on this side's shoulder this tick.
    pub(super) shoulder_pinned: bool,
    /// The procedural torso the targets are queued against, at the solve gate.
    pub(super) torso: Option<ArmContext>,
}

/// Queue one hand's targets. Returns the status and the recorded world target, or why nothing was
/// queued.
pub(super) unsafe fn queue_hand(
    character: &mut Character,
    active: &ActiveHands,
    request: HandRequest,
) -> Result<(HandIkStatus, TickTarget), HandIkSkip> {
    let HandRequest {
        hand,
        weight,
        arm,
        shoulder_pinned,
        torso,
    } = request;
    let cockpit = active.hands[hand.index()].ok_or(HandIkSkip::NotDriven)?;
    // The same gates the engine checks before the solve: a target queued with no solve is never
    // consumed or cleared.
    let hik_enabled = unsafe { *get_Character_EnableHIK() };
    if !hik_enabled
        || character
            .m_LodFlags
            .contains(CharacterLodFlags::REDUCED_LOD)
    {
        return Err(HandIkSkip::IkGatedOff);
    }
    if headpose::anchor().is_none() {
        return Err(HandIkSkip::NoAnchor);
    }
    let controller = unsafe { character.m_AnimatedModel.m_AnimationController.as_mut() }
        .ok_or(HandIkSkip::NoHandFrame)?;

    let (effector, wrist_safe) = match hand {
        Hand::Left => (Effector::LEFT_WRIST as i32, SafeBoneIndex::LEFT_HAND),
        Hand::Right => (Effector::RIGHT_WRIST as i32, SafeBoneIndex::RIGHT_HAND),
    };
    let wrist_bone = unsafe { crate::hooks::character::pose::LivePose::new(controller) }
        .and_then(|pose| pose.safe_index(unsafe { character.GetSafeIndex(wrist_safe) }))
        .ok_or(HandIkSkip::UnmappedWrist)?;
    if unsafe { character.m_HIK.GetEffectorIdFromBoneIndex(wrist_bone) } != effector {
        log_once(
            &UNMAPPED_LOGGED,
            "a wrist bone does not map to its HumanIK effector",
        );
        return Err(HandIkSkip::UnmappedWrist);
    }

    let names = knuckle_names(hand);
    let index_bone = unsafe { bone_index(controller, names[0]) };
    let middle_bone = unsafe { bone_index(controller, names[1]) };
    let (Some(index_bone), Some(middle_bone)) = (index_bone, middle_bone) else {
        log_once(&KNUCKLES_LOGGED, "the knuckle bones did not resolve");
        return Err(HandIkSkip::NoHandFrame);
    };
    let (wrist_position, _) =
        unsafe { joint(controller, wrist_bone) }.ok_or(HandIkSkip::NoHandFrame)?;
    let (index_position, _) =
        unsafe { joint(controller, index_bone) }.ok_or(HandIkSkip::NoHandFrame)?;
    let (middle_position, _) =
        unsafe { joint(controller, middle_bone) }.ok_or(HandIkSkip::NoHandFrame)?;
    let animated_frame =
        hand_pose::wrist_frame_from_bones(hand, wrist_position, index_position, middle_position)
            .ok_or(HandIkSkip::NoHandFrame)?;

    let WristTarget {
        world,
        rotation: target_rotation,
        position: wanted_position,
    } = wrist_target(character, active, &cockpit);
    let to_world = Mat4::from(character.m_WorldMatrixT1);
    // The hand rests on the procedural torso rather than in it; the recorded target is the
    // pushed one, so the late update corrects toward where the hand was asked to go.
    let keep_out = torso.map(|t| t.keep_out);
    let target_position = keep_out.map_or(wanted_position, |k| k.push_out(wanted_position));
    let kept_out_m = target_position.distance(wanted_position);
    let world = Pose {
        position: if kept_out_m > 0.0 {
            to_world.transform_point3(target_position)
        } else {
            world.position
        },
        ..world
    };
    if kept_out_m > 0.0 {
        log_kept_out(hand, kept_out_m);
    }

    let overrode_live_target =
        unsafe { body_ik::effector_live_targeted(&character.m_HIK, effector) };
    if overrode_live_target {
        log_once(
            &LIVE_TARGET_LOGGED,
            "a game system holds a live MAIN target on a controller-driven wrist",
        );
    }

    let tuning = HANDS.get();
    let (reach_cfg, ik) = (&tuning.reach, &tuning.ik);
    let extension = arm
        .filter(|a| a.length > 0.0)
        .map(|a| target_position.distance(a.shoulder_model) / a.length);
    let ramp = extension.map_or(0.0, |e| {
        reach::pull_ramp(e, reach_cfg.pull_start, reach_cfg.pull_full)
    });
    // On the procedural torso the arm reaches with the arm alone: the torso is the player's, and
    // a pull would let the solve bend it toward the hand.
    let pull = if torso.is_some() {
        0.0
    } else {
        (ik.wrist_pull.max(ramp * reach_cfg.pull_max) * weight).clamp(0.0, 1.0)
    };
    let hik = &mut character.m_HIK;
    let slot = effector as usize;
    let position = Vector3 {
        data: target_position.to_array(),
    };
    unsafe {
        hik.AddEffectorTargetPosition(
            effector,
            &position,
            SolveStep::UPPER_BODY,
            Pass::MAIN,
            false,
            0.0,
            false,
            0.0,
        );
    }
    hik.m_TargetReachT[slot] = (ik.wrist_reach_t * weight).clamp(0.0, 1.0);
    hik.m_TargetPull[slot] = pull;

    // The body IK's shoulder target holds the girdle where the lean put it, which would cancel the
    // pull; it yields by the same ramp. Its reach was written this tick, so scaling it is safe.
    let shoulder_yield = if shoulder_pinned && torso.is_none() {
        (ramp * weight).clamp(0.0, 1.0)
    } else {
        0.0
    };
    if shoulder_yield > 0.0 {
        let shoulder = match hand {
            Hand::Left => Effector::LEFT_SHOULDER,
            Hand::Right => Effector::RIGHT_SHOULDER,
        } as usize;
        hik.m_TargetReachT[shoulder] *= 1.0 - shoulder_yield;
    }

    let (axis, angle) = hand_pose::wrist_rotation_delta(target_rotation, animated_frame);
    let axis = if axis.is_finite() { axis } else { Vec3::Y };
    let axis = Vector3 {
        data: axis.to_array(),
    };
    unsafe {
        hik.AddEffectorTargetRotationVector(
            effector,
            angle,
            &axis,
            SolveStep::UPPER_BODY,
            Pass::MAIN,
            false,
            0.0,
            false,
            0.0,
        );
    }
    hik.m_TargetReachR[slot] = (ik.wrist_reach_r * weight).clamp(0.0, 1.0);
    // A rotation target promotes the target resist to the live resist, so the slot is always
    // written, or a past writer's value leaks in.
    hik.m_TargetResist[slot] = (ik.wrist_resist * weight).clamp(0.0, 1.0);

    let elbow = torso
        .and_then(|t| t.elbow_reach)
        .zip(arm)
        .and_then(|(reach, arm)| {
            let side = match hand {
                Hand::Left => Side::Left,
                Hand::Right => Side::Right,
            };
            let chest_yaw = torso.map_or(0.0, |t| t.chest_yaw);
            let hint = elbow_hint(
                arm.shoulder_model,
                target_position,
                arm.length,
                side,
                chest_yaw,
            )?;
            Some((reach, keep_out.map_or(hint, |k| k.push_out(hint))))
        });
    if let Some((reach, hint)) = elbow {
        let elbow_effector = match hand {
            Hand::Left => Effector::LEFT_ELBOW,
            Hand::Right => Effector::RIGHT_ELBOW,
        } as i32;
        let hint = Vector3 {
            data: hint.to_array(),
        };
        unsafe {
            hik.AddEffectorTargetPosition(
                elbow_effector,
                &hint,
                SolveStep::UPPER_BODY,
                Pass::MAIN,
                false,
                0.0,
                false,
                0.0,
            );
        }
        let elbow_slot = elbow_effector as usize;
        hik.m_TargetReachT[elbow_slot] = (reach * weight).clamp(0.0, 1.0);
        hik.m_TargetPull[elbow_slot] = 0.0;
    }

    Ok((
        HandIkStatus {
            queued: true,
            skip: None,
            weight,
            reach_distance: target_position.distance(wrist_position),
            rotation_deg: angle.to_degrees(),
            extension,
            pull,
            shoulder_yield,
            overrode_live_target,
            at_gate: torso.is_some(),
            kept_out_m,
            elbow_hint: elbow.is_some(),
            ..HandIkStatus::default()
        },
        TickTarget {
            wrist: world,
            weight,
            owner: TargetOwner::Controller,
        },
    ))
}

/// A hand's wrist target before the torso's keep-out.
pub(super) struct WristTarget {
    /// The wrist frame in the world.
    pub(super) world: Pose,
    /// The wrist's orientation in the character's model space.
    pub(super) rotation: Quat,
    /// The wrist's position in the character's model space.
    pub(super) position: Vec3,
}

/// The wrist target of the hand at `cockpit`: its cockpit wrist composed into the world through
/// the head, and brought into `character`'s model space through its current world matrix.
pub(super) fn wrist_target(
    character: &Character,
    active: &ActiveHands,
    cockpit: &CockpitHand,
) -> WristTarget {
    let world = CockpitTransform::current(active.head.position, active.world_scale)
        .pose_to_world(cockpit.wrist);
    let to_world = Mat4::from(character.m_WorldMatrixT1);
    let (_, rotation, position) =
        (to_world.inverse() * world.to_mat4()).to_scale_rotation_translation();
    WristTarget {
        world,
        rotation,
        position,
    }
}

/// The model-space position and orientation of `bone`.
pub(super) unsafe fn joint(
    controller: &mut AnimationController,
    bone: u32,
) -> Option<(Vec3, Quat)> {
    let pose = unsafe { crate::hooks::character::pose::LivePose::new(controller) }?;
    let joint = pose.read(bone)?;
    let [x, y, z] = joint.m_Translation.data;
    let [qx, qy, qz, qw] = joint.m_Orientation.data;
    Some((Vec3::new(x, y, z), Quat::from_xyzw(qx, qy, qz, qw)))
}

/// Log, at most every [`KEEP_OUT_LOG_INTERVAL`], that the torso kept a wrist target out.
fn log_kept_out(hand: Hand, distance: f32) {
    let now = Stamp::now();
    let mut last = KEEP_OUT_LOGGED_AT.lock();
    if last.is_some_and(|at| now.saturating_duration_since(at) < KEEP_OUT_LOG_INTERVAL) {
        return;
    }
    *last = Some(now);
    tracing::debug!(
        target: "controllers",
        hand = ?hand,
        distance_m = distance,
        "hand IK: kept the wrist target out of the procedural torso",
    );
}

const KEEP_OUT_LOG_INTERVAL: Duration = Duration::from_secs(2);

static KEEP_OUT_LOGGED_AT: Mutex<Option<Stamp>> = Mutex::new(None);
