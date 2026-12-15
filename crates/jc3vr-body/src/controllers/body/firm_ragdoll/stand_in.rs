//! The stand-in pose producer the firm ragdoll's pre-physics step reads its muscle target from.
//!
//! The ragdoll's pre-physics step
//! ([`RagdollInstance::PrePhysicsUpdate`], `docs/engine/character/ragdoll.md`) reads only the
//! producer's current pose ([`PoseProducer::m_PoseT1`]) and maps it onto the ragdoll's skeleton.
//! Handing it a producer of the mod's own, whose current pose holds the muscle target
//! ([`crate::controllers::body::firm_ragdoll::target`]), retargets the keyframed bodies and the
//! motors without touching the game's producer, whose current pose the post-physics blend, the
//! HumanIK solve, and the skinning go on using.
//!
//! When the step runs, the producer has exchanged its poses: its previous pose
//! ([`PoseProducer::m_PoseT0`]) is the last tick's final pose, the HumanIK solve and the joint
//! writes included, whose model-space transforms the skinning was built from, and its current pose
//! holds this tick's animation in local space. The stand-in's pose is the game's current pose's
//! header with its arrays pointed at storage the mod owns, flagged so that nothing frees it
//! ([`HK_ARRAY_DONT_DEALLOCATE_FLAG`]), with the local and model-space transforms both written and
//! no bone marked stale and both spaces marked in sync. The previous pose is read through its own
//! sync's rule, without writing it: a bone whose model-space transform is marked stale is composed
//! from its local one ([`synced_model_space`]).
//!
//! [`RagdollInstance::PrePhysicsUpdate`]: jc3gi::animation::ragdoll::RagdollInstance::PrePhysicsUpdate

use glam::Vec3;
use jc3gi::{
    animation::{
        pose_producer::{PoseProducer, QsTransform},
        skeleton::{HK_ARRAY_DONT_DEALLOCATE_FLAG, HkArray, HkaPose},
    },
    types::vector_math::{AlignedQuat, AlignedVector3},
};

use crate::controllers::body::{
    firm_ragdoll::target::{
        IkLegs, TargetBones, TargetInput, local_space, model_space, muscle_target,
        synced_model_space,
    },
    procedural::skeleton::Transform,
};

/// How far the muscle target stands from the clip's pose, and how far the last tick drew the body
/// from it, for the readout, the log, and the firm mode's guard.
#[derive(Debug, Copy, Clone, PartialEq, Default)]
pub struct TargetReport {
    /// The furthest any bone above the hips moved from the clip's pose to the target, metres: how
    /// far the keyframed bodies are retargeted.
    pub upper_shift_m: f32,
    /// How far each thigh turned from the clip's, degrees, left then right.
    pub thigh_turn_deg: [f32; 2],
    /// How far the last tick's final pose drew the hips from where this tick's clip puts them,
    /// metres, in Rico's model space: how far the drawn body stood from the root.
    pub hips_offset_m: f32,
}

/// A pose producer of the mod's own, and the storage of its current pose.
pub(crate) struct StandIn {
    local: Vec<QsTransform>,
    model: Vec<QsTransform>,
    flags: Vec<u32>,
    /// Made on the first refresh, and reused.
    pose: Option<Box<PoseBuffer>>,
    producer: Option<Box<PoseProducer>>,
}

impl StandIn {
    pub(crate) const fn new() -> Self {
        Self {
            local: Vec::new(),
            model: Vec::new(),
            flags: Vec::new(),
            pose: None,
            producer: None,
        }
    }

    /// Compose the muscle target from `producer`'s poses with the bones `bones` and the IK body's
    /// legs `legs`, and return the stand-in producer whose current pose holds it, valid until the
    /// next refresh, with how far the target and the drawn body stand from the clip. `None` where
    /// the producer's poses cannot be read or do not fit its skeleton.
    ///
    /// # Safety
    ///
    /// `producer` must be the live producer of the character whose ragdoll steps, between its
    /// buffer exchange and the end of the ragdoll's pre-physics step, on the thread running it.
    pub(crate) unsafe fn refresh(
        &mut self,
        producer: &PoseProducer,
        bones: TargetBones,
        legs: Option<IkLegs>,
    ) -> Option<(*mut PoseProducer, TargetReport)> {
        let last = unsafe { producer.m_PoseT0.as_ref() }?;
        let current = unsafe { producer.m_PoseT1.as_ref() }?;
        if last.m_Skeleton != current.m_Skeleton {
            return None;
        }
        let skeleton = unsafe { current.m_Skeleton.as_ref() }?;
        let parents = unsafe { slice(&skeleton.m_ParentIndices) }?;
        let count = parents.len();
        let drawn = unsafe { slice(&last.m_ModelPose) }?.get(..count)?;
        let drawn_local = unsafe { slice(&last.m_LocalPose) }?.get(..count)?;
        let drawn_flags = unsafe { slice(&last.m_BoneFlags) }?.get(..count)?;
        let animated = unsafe { slice(&current.m_LocalPose) }?.get(..count)?;
        let drawn: Vec<Transform> = drawn.iter().map(Transform::from_qs).collect();
        let drawn_local: Vec<Transform> = drawn_local.iter().map(Transform::from_qs).collect();
        let drawn = synced_model_space(parents, &drawn, &drawn_local, drawn_flags);
        let animated: Vec<Transform> = animated.iter().map(Transform::from_qs).collect();
        let last_final = local_space(parents, &drawn);
        let target = muscle_target(&TargetInput {
            parents,
            last_final: &last_final,
            animated: &animated,
            bones,
            legs,
        })?;
        let model = model_space(parents, &target);
        let report = report(
            parents,
            &model,
            &drawn,
            &model_space(parents, &animated),
            bones,
        );
        self.local.clear();
        self.local.extend(target.iter().map(to_qs));
        self.model.clear();
        self.model.extend(model.iter().map(to_qs));
        self.flags.clear();
        self.flags.resize(count, 0);
        // SAFETY: both are plain data whose all-zero pattern is valid: null pointers and empty
        // arrays; the pointers are filled below.
        let buffer = self
            .pose
            .get_or_insert_with(|| Box::new(unsafe { std::mem::zeroed() }));
        buffer.pose = unsafe { std::mem::zeroed() };
        buffer.pose.m_Skeleton = current.m_Skeleton;
        buffer.pose.m_LocalPose = borrowed(&mut self.local);
        buffer.pose.m_ModelPose = borrowed(&mut self.model);
        buffer.pose.m_BoneFlags = borrowed(&mut self.flags);
        buffer.pose.m_ModelInSync = true;
        buffer.pose.m_LocalInSync = true;
        let pose: *mut HkaPose = &mut buffer.pose;
        let stand_in = self
            .producer
            .get_or_insert_with(|| Box::new(unsafe { std::mem::zeroed() }));
        stand_in.m_PoseT0 = producer.m_PoseT0;
        stand_in.m_PoseT1 = pose;
        Some((&mut **stand_in, report))
    }
}

/// How far the target `target` and the last final pose `drawn` stand from the clip `animated`,
/// all model space.
fn report(
    parents: &[i16],
    target: &[Transform],
    drawn: &[Transform],
    animated: &[Transform],
    bones: TargetBones,
) -> TargetReport {
    let upper_shift_m = (0..target.len())
        .filter(|bone| !below_hips(parents, *bone, bones))
        .map(|bone| {
            target[bone]
                .translation
                .distance(animated[bone].translation)
        })
        .fold(0.0, f32::max);
    let thigh_turn_deg = bones.legs.map(|[up, knee, _]| {
        let thigh = |pose: &[Transform]| pose[knee].translation - pose[up].translation;
        thigh(target).angle_between(thigh(animated)).to_degrees()
    });
    TargetReport {
        upper_shift_m,
        thigh_turn_deg,
        hips_offset_m: drawn[bones.hips]
            .translation
            .distance(animated[bones.hips].translation),
    }
}

/// Whether `bone` is the hips or hangs from them other than through the spine.
fn below_hips(parents: &[i16], bone: usize, bones: TargetBones) -> bool {
    let mut at = Some(bone);
    while let Some(b) = at {
        if b == bones.spine {
            return false;
        }
        if b == bones.hips {
            return true;
        }
        at = usize::try_from(parents[b]).ok();
    }
    false
}

// SAFETY: the stand-in's pointers point into its own storage and at the game's skeleton and pose,
// which outlive the character's passes; it is used only under its lock, on the thread running the
// character's physics passes.
unsafe impl Send for StandIn {}

/// The stand-in's pose header. The mapping reads no further into it than the in-sync flags.
#[repr(C, align(16))]
struct PoseBuffer {
    pose: HkaPose,
}

/// The elements of `array`, or `None` for a null or negative one.
///
/// # Safety
///
/// `array` must be a live Havok array whose elements stay put while the slice is used.
unsafe fn slice<T>(array: &HkArray<T>) -> Option<&[T]> {
    let size = usize::try_from(array.size).ok()?;
    if array.data.is_null() || size == 0 {
        return None;
    }
    // SAFETY: the caller's contract: `size` live elements at `data`.
    Some(unsafe { std::slice::from_raw_parts(array.data, size) })
}

/// A Havok array over `values`, marked so that nothing frees the storage.
fn borrowed<T>(values: &mut Vec<T>) -> HkArray<T> {
    let size = values.len() as i32;
    HkArray {
        data: values.as_mut_ptr(),
        size,
        capacity_and_flags: (size as u32 | HK_ARRAY_DONT_DEALLOCATE_FLAG) as i32,
    }
}

fn to_qs(t: &Transform) -> QsTransform {
    QsTransform {
        m_Translation: vector(t.translation),
        m_Rotation: AlignedQuat {
            data: t.rotation.to_array(),
        },
        m_Scale: vector(t.scale),
    }
}

fn vector(v: Vec3) -> AlignedVector3 {
    AlignedVector3 {
        data: v.to_array(),
        _w: 0.0,
    }
}

#[cfg(test)]
mod tests {
    use glam::Quat;
    use jc3gi::animation::skeleton::HkaSkeleton;

    use super::*;
    use crate::controllers::body::firm_ragdoll::target::tests::{BONES, PARENTS, standing};

    fn array<T>(values: &mut [T]) -> HkArray<T> {
        HkArray {
            data: values.as_mut_ptr(),
            size: values.len() as i32,
            capacity_and_flags: values.len() as i32,
        }
    }

    #[test]
    fn the_stand_in_holds_the_target_and_leaves_the_games_producer_alone() {
        let mut parents = PARENTS;
        // SAFETY: plain data; the zero pattern is valid.
        let mut skeleton: HkaSkeleton = unsafe { std::mem::zeroed() };
        skeleton.m_ParentIndices = array(&mut parents);
        // The last tick drew the body 2 m behind the root, leaning, with its chest bent.
        let bend = Quat::from_rotation_x(0.4);
        let mut drawn_local = standing(Quat::from_rotation_x(0.3));
        drawn_local[1].translation.z += 2.0;
        drawn_local[3].rotation = bend;
        let animated_local = standing(Quat::IDENTITY);
        let mut drawn: Vec<QsTransform> = model_space(&PARENTS, &drawn_local)
            .iter()
            .map(to_qs)
            .collect();
        let mut animated: Vec<QsTransform> = animated_local.iter().map(to_qs).collect();
        let mut stale: Vec<QsTransform> = vec![QsTransform::default(); PARENTS.len()];
        let mut flags = vec![0u32; PARENTS.len()];
        let mut flags_current = vec![0u32; PARENTS.len()];
        // SAFETY: plain data; the zero pattern is valid.
        let mut last: HkaPose = unsafe { std::mem::zeroed() };
        last.m_Skeleton = &skeleton;
        last.m_ModelPose = array(&mut drawn);
        last.m_LocalPose = array(&mut stale);
        last.m_BoneFlags = array(&mut flags);
        // SAFETY: as above.
        let mut current: HkaPose = unsafe { std::mem::zeroed() };
        current.m_Skeleton = &skeleton;
        current.m_LocalPose = array(&mut animated);
        current.m_BoneFlags = array(&mut flags_current);
        // SAFETY: as above.
        let mut producer: PoseProducer = unsafe { std::mem::zeroed() };
        producer.m_PoseT0 = &mut last;
        producer.m_PoseT1 = &mut current;

        let mut stand_in = StandIn::new();
        let (fed, report) = unsafe { stand_in.refresh(&producer, BONES, None) }.unwrap();
        let fed = unsafe { &*fed };
        // The drawn bend moves the head off the clip's, the legs are the clip's, and the drawn
        // hips stood 2 m from the clip's.
        assert!(report.upper_shift_m > 0.05, "{report:?}");
        assert!(
            report.thigh_turn_deg.iter().all(|turn| turn.abs() < 0.5),
            "{report:?}"
        );
        assert!((report.hips_offset_m - 2.0).abs() < 1e-4, "{report:?}");
        assert!(std::ptr::eq(producer.m_PoseT1, &current));
        assert!(!std::ptr::eq(fed.m_PoseT1, &current));
        let pose = unsafe { &*fed.m_PoseT1 };
        assert!(std::ptr::eq(pose.m_Skeleton, &skeleton));
        assert_eq!(pose.m_LocalPose.size, PARENTS.len() as i32);
        assert_ne!(
            pose.m_LocalPose.capacity_and_flags as u32 & HK_ARRAY_DONT_DEALLOCATE_FLAG,
            0
        );
        // The chest stands where the clip puts it and turns as the last tick drew it.
        let model = unsafe { slice(&pose.m_ModelPose) }.unwrap();
        let clip_model = model_space(&PARENTS, &animated_local);
        let chest = Transform::from_qs(&model[3]);
        assert!(
            chest
                .translation
                .abs_diff_eq(clip_model[3].translation, 1e-5)
        );
        assert!(chest.rotation.abs_diff_eq(bend, 1e-5));
        // The local and model poses agree.
        let local: Vec<Transform> = unsafe { slice(&pose.m_LocalPose) }
            .unwrap()
            .iter()
            .map(Transform::from_qs)
            .collect();
        let rebuilt = model_space(&PARENTS, &local);
        for (a, b) in rebuilt.iter().zip(model) {
            assert!(
                a.translation
                    .abs_diff_eq(Transform::from_qs(b).translation, 1e-5)
            );
        }
        // A producer whose poses are missing feeds nothing.
        producer.m_PoseT0 = std::ptr::null_mut();
        assert!(unsafe { stand_in.refresh(&producer, BONES, None) }.is_none());
    }
}
