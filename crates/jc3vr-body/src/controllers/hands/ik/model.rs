//! Wrist targets a caller places in the character's model space, queued at the solve gate for the
//! hands of a pose the controllers do not drive directly.

use std::sync::atomic::Ordering;

use glam::{Mat4, Quat, Vec3};
use jc3gi::{
    animation::ik::{Effector, Pass, SolveStep},
    character::character::{Character, SafeBoneIndex},
    types::math::Vector3,
};
use jc3vr_input::frame::{Hand, Pose};

use crate::controllers::hands::{
    ik::{
        HandIkStatus, KNUCKLES_LOGGED, LOCAL_CHARACTER, MODEL_TARGETS, SECONDARY_PLAN, STATUS,
        SecondaryPlan, TICKS, TargetOwner, TickTarget, UNMAPPED_LOGGED,
        hand::{bone_index, joint, knuckle_names},
        log_once,
    },
    pose as hand_pose,
    tuning::HANDS,
};

/// Queue wrist targets the caller placed in `character`'s model space, each a position and a wrist
/// frame orientation (the hand pose's convention), with the reaches scaled by `weight` and no
/// pull: the hands of a pose the controllers do not drive directly, such as the wingsuit's arms
/// carried over from the player's ([`crate::controllers::body::procedural`]). Returns which hands
/// were queued.
///
/// # Safety
///
/// `character` must be the live local character, at the solve gate on the thread running its
/// pose-finalization pass, where the engine solves what is queued.
pub(crate) unsafe fn queue_model_wrists(
    character: &mut Character,
    targets: [Option<(Vec3, Quat)>; 2],
    weight: f32,
) -> [bool; 2] {
    let weight = if weight.is_finite() {
        weight.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let mut queued = [false; 2];
    if weight <= 0.0 || !character.m_IsLocalCharacter {
        return queued;
    }
    let to_world = Mat4::from(character.m_WorldMatrixT1);
    let mut records = MODEL_TARGETS.get();
    for hand in Hand::BOTH {
        let Some((position, rotation)) = targets[hand.index()] else {
            continue;
        };
        let Some(record) = model_tick_target(to_world, position, rotation, weight) else {
            continue;
        };
        let rotation = rotation.normalize();
        let (effector, wrist_safe) = match hand {
            Hand::Left => (Effector::LEFT_WRIST as i32, SafeBoneIndex::LEFT_HAND),
            Hand::Right => (Effector::RIGHT_WRIST as i32, SafeBoneIndex::RIGHT_HAND),
        };
        let Some(wrist_bone) =
            (unsafe { character.m_AnimatedModel.m_AnimationController.as_mut() }).and_then(
                |controller| {
                    unsafe { crate::hooks::character::pose::LivePose::new(controller) }.and_then(
                        |pose| pose.safe_index(unsafe { character.GetSafeIndex(wrist_safe) }),
                    )
                },
            )
        else {
            continue;
        };
        if unsafe { character.m_HIK.GetEffectorIdFromBoneIndex(wrist_bone) } != effector {
            log_once(
                &UNMAPPED_LOGGED,
                "a wrist bone does not map to its HumanIK effector",
            );
            continue;
        }
        let Some(controller) =
            (unsafe { character.m_AnimatedModel.m_AnimationController.as_mut() })
        else {
            break;
        };
        let names = knuckle_names(hand);
        let (Some(index_bone), Some(middle_bone)) =
            (unsafe { bone_index(controller, names[0]) }, unsafe {
                bone_index(controller, names[1])
            })
        else {
            log_once(&KNUCKLES_LOGGED, "the knuckle bones did not resolve");
            continue;
        };
        let (Some((wrist, _)), Some((index, _)), Some((middle, _))) = (
            unsafe { joint(controller, wrist_bone) },
            unsafe { joint(controller, index_bone) },
            unsafe { joint(controller, middle_bone) },
        ) else {
            continue;
        };
        let Some(animated_frame) = hand_pose::wrist_frame_from_bones(hand, wrist, index, middle)
        else {
            continue;
        };
        let hik = &mut character.m_HIK;
        let slot = effector as usize;
        let target = Vector3 {
            data: position.to_array(),
        };
        unsafe {
            hik.AddEffectorTargetPosition(
                effector,
                &target,
                SolveStep::UPPER_BODY,
                Pass::MAIN,
                false,
                0.0,
                false,
                0.0,
            );
        }
        let ik = &HANDS.get().ik;
        hik.m_TargetReachT[slot] = (ik.wrist_reach_t * weight).clamp(0.0, 1.0);
        hik.m_TargetPull[slot] = 0.0;
        let (axis, angle) = hand_pose::wrist_rotation_delta(rotation, animated_frame);
        let axis = Vector3 {
            data: if axis.is_finite() { axis } else { Vec3::Y }.to_array(),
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
        queued[hand.index()] = true;
        records[hand.index()] = Some(record);
    }
    MODEL_TARGETS.set(records);
    let address = character as *mut Character as usize;
    LOCAL_CHARACTER.store(character, Ordering::Relaxed);
    let mut secondary = SECONDARY_PLAN
        .get()
        .filter(|plan| plan.character == address)
        .unwrap_or(SecondaryPlan {
            character: address,
            driven: [false; 2],
        });
    {
        let mut status = STATUS.lock();
        for hand in Hand::BOTH {
            let i = hand.index();
            if let Some(record) = records[i] {
                status[i] = HandIkStatus {
                    queued: true,
                    weight: record.weight,
                    at_gate: true,
                    ..HandIkStatus::default()
                };
                secondary.driven[i] = true;
            }
        }
    }
    {
        let mut ticks = TICKS.lock();
        for (current, record) in ticks.current.iter_mut().zip(records) {
            if record.is_some() {
                *current = record;
            }
        }
    }
    SECONDARY_PLAN.set(Some(secondary));
    queued
}

fn model_tick_target(
    world: Mat4,
    position: Vec3,
    rotation: Quat,
    weight: f32,
) -> Option<TickTarget> {
    if !world.is_finite()
        || !position.is_finite()
        || !rotation.is_finite()
        || rotation.length_squared() < 1e-8
        || !weight.is_finite()
        || weight <= 0.0
        || world.determinant().abs() < 1e-8
    {
        return None;
    }
    let (_, root, _) = world.to_scale_rotation_translation();
    let wrist = Pose {
        position: world.transform_point3(position),
        orientation: (root * rotation.normalize()).normalize(),
    };
    (wrist.position.is_finite() && wrist.orientation.is_finite()).then_some(TickTarget {
        wrist,
        weight: weight.min(1.0),
        owner: TargetOwner::Wingsuit,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wingsuit_target_records_the_world_wrist_and_its_owner() {
        let root = Quat::from_euler(glam::EulerRot::YXZ, 0.7, -1.2, 0.1);
        let world = Mat4::from_rotation_translation(root, Vec3::new(4.0, 30.0, -8.0));
        let position = Vec3::new(-0.7, 1.4, 0.1);
        let rotation = Quat::from_rotation_z(0.4);
        let target = model_tick_target(world, position, rotation, 0.6).unwrap();
        assert_eq!(target.owner, TargetOwner::Wingsuit);
        assert_eq!(target.weight, 0.6);
        assert!(
            target
                .wrist
                .position
                .abs_diff_eq(world.transform_point3(position), 1e-5)
        );
        assert!(target.wrist.orientation.angle_between(root * rotation) < 1e-3);
    }

    #[test]
    fn invalid_model_targets_are_not_published() {
        for weight in [0.0, -0.1, f32::NAN, f32::INFINITY] {
            assert!(model_tick_target(Mat4::IDENTITY, Vec3::X, Quat::IDENTITY, weight).is_none());
        }
        assert!(model_tick_target(Mat4::ZERO, Vec3::X, Quat::IDENTITY, 1.0).is_none());
        assert!(model_tick_target(Mat4::IDENTITY, Vec3::NAN, Quat::IDENTITY, 1.0).is_none());
        assert!(
            model_tick_target(Mat4::IDENTITY, Vec3::X, Quat::from_array([0.0; 4]), 1.0,).is_none()
        );
    }
}
