//! Rico's recorded pose (from version 8): the body's bones before the HumanIK solves and as they
//! rendered, each as a skeleton in the character's frame, the pre-IK sample's HumanIK position
//! targets, and Rico's heading from the final pose's character transform. From version 10 the
//! drawn arms' joints (the shoulders, elbows, and wrists where the presentation's palette draws
//! them) are drawn over the final pose.
//!
//! Each stage is an entity under `world/pose` whose transform is the character's model-to-world
//! transform, so its bones are logged in model space as the sample holds them. The drawn arms are
//! logged under the final stage's entity, in the same model space, so they ride its latest
//! transform.

use glam::Vec3;
use rerun::{
    Arrows3D, Color, LineStrips3D, Points3D, RecordingStreamResult, Rgba32, Transform3D,
    TransformAxes3D,
};
use tracking_format::{
    event::{DrawnArms, EventKind, IkGoal, PoseSample, PoseStage},
    model::Pose,
};

use crate::rerun_export::{Context, scene::rotation};

/// Log the pose samples within `(from, to)`.
pub(crate) fn log(context: &Context<'_>, (from, to): (u64, u64)) -> RecordingStreamResult<()> {
    let mut axes = false;
    for event in &context.recording.events {
        if !(from..=to).contains(&event.time_ns) {
            continue;
        }
        if let Some(arms) = drawn_arms_of(&event.kind) {
            context.set_time(event.time_ns);
            log_drawn_arms(context, &arms)?;
            continue;
        }
        let EventKind::Pose(sample) = &event.kind else {
            continue;
        };
        context.set_time(event.time_ns);
        if !axes && sample.stage == PoseStage::Final {
            context
                .rec
                .log_static("world/pose/final", &TransformAxes3D::new(0.25))?;
            axes = true;
        }
        log_sample(context, sample)?;
    }
    Ok(())
}

/// The drawn arms an event carries: the typed event, or a version 9 recording's diagnostic note of
/// the same joints as text.
pub(crate) fn drawn_arms_of(kind: &EventKind) -> Option<DrawnArms> {
    match kind {
        EventKind::DrawnArms(arms) => Some(arms.as_ref().clone()),
        EventKind::Diagnostic(note)
            if note.source == "presentation" && note.what == "drawn arm joints" =>
        {
            drawn_arms_from_text(note.detail.as_deref()?)
        }
        _ => None,
    }
}

/// The drawn arms a version 9 diagnostic note's text holds: `sequence=N dtf=F`, then each joint as
/// `<side>_<joint>_m=[x, y, z]`.
fn drawn_arms_from_text(detail: &str) -> Option<DrawnArms> {
    let number = |key: &str| -> Option<&str> {
        let start = detail.find(&format!("{key}="))? + key.len() + 1;
        detail[start..].split_whitespace().next()
    };
    let vector = |key: &str| -> Option<Vec3> {
        let start = detail.find(&format!("{key}=["))? + key.len() + 2;
        let end = start + detail[start..].find(']')?;
        let mut parts = detail[start..end]
            .split(',')
            .map(|part| part.trim().parse::<f32>());
        Some(Vec3::new(
            parts.next()?.ok()?,
            parts.next()?.ok()?,
            parts.next()?.ok()?,
        ))
    };
    let mut joints = [[Vec3::ZERO; 3]; 2];
    for (side, arm) in ["left", "right"].into_iter().zip(&mut joints) {
        for (joint, point) in ["shoulder", "elbow", "wrist"].into_iter().zip(arm) {
            *point = vector(&format!("{side}_{joint}_m"))?;
        }
    }
    Some(DrawnArms {
        sequence: number("sequence")?.parse().ok()?,
        dtf: number("dtf")?.parse().ok()?,
        joints,
    })
}

fn log_drawn_arms(context: &Context<'_>, arms: &DrawnArms) -> RecordingStreamResult<()> {
    for (side, joints) in ["left", "right"].into_iter().zip(&arms.joints) {
        context.rec.log(
            format!("world/pose/final/drawn_arms/{side}"),
            &LineStrips3D::new([joints.map(|joint| joint.to_array())])
                .with_colors([DRAWN])
                .with_radii([0.018]),
        )?;
    }
    Ok(())
}

/// The bones' segments, parent to child, in the bones' own space: one for each bone whose parent
/// is in the list and both are present.
pub(crate) fn bone_segments(bones: &[Option<Pose>], parents: &[Option<usize>]) -> Vec<[Vec3; 2]> {
    bones
        .iter()
        .zip(parents)
        .filter_map(|(bone, parent)| {
            let child = bone.as_ref()?.position;
            let parent = bones.get((*parent)?)?.as_ref()?.position;
            Some([parent, child])
        })
        .collect()
}

const PRE_IK: Color = Color(Rgba32::from_rgb(150, 150, 150));
const FINAL: Color = Color(Rgba32::from_rgb(255, 170, 60));
const TARGET: Color = Color(Rgba32::from_rgb(255, 60, 200));
const HEADING: Color = Color(Rgba32::from_rgb(255, 140, 0));
const DRAWN: Color = Color(Rgba32::from_rgb(60, 200, 255));

/// How long the heading arrow is, metres.
const HEADING_M: f32 = 0.6;

fn log_sample(context: &Context<'_>, sample: &PoseSample) -> RecordingStreamResult<()> {
    let rec = context.rec;
    let stage = sample.stage.name();
    let base = format!("world/pose/{stage}");
    let color = match sample.stage {
        PoseStage::PreIk => PRE_IK,
        PoseStage::Final => FINAL,
    };
    rec.log(
        base.as_str(),
        &Transform3D::from_translation_rotation(
            context.world(sample.character.position),
            rotation(sample.character.orientation),
        ),
    )?;
    let segments: Vec<[[f32; 3]; 2]> = bone_segments(&sample.bones, sample.set.parents())
        .into_iter()
        .map(|[a, b]| [a.to_array(), b.to_array()])
        .collect();
    rec.log(
        format!("{base}/bones"),
        &LineStrips3D::new(segments)
            .with_colors([color])
            .with_radii([0.012]),
    )?;
    let (joints, names): (Vec<[f32; 3]>, Vec<&str>) = sample
        .bones
        .iter()
        .zip(sample.set.names())
        .filter_map(|(bone, name)| Some((bone.as_ref()?.position.to_array(), *name)))
        .unzip();
    rec.log(
        format!("{base}/joints"),
        &Points3D::new(joints)
            .with_radii([0.015])
            .with_colors([color])
            .with_labels(names)
            .with_show_labels(false),
    )?;
    match sample.stage {
        PoseStage::PreIk => {
            let solved = sample
                .solve_step
                .as_deref()
                .map_or(String::new(), |step| format!(" at {step}"));
            let (targets, labels): (Vec<[f32; 3]>, Vec<String>) = sample
                .targets
                .iter()
                .filter_map(|target| match target.goal {
                    IkGoal::Position(position) => Some((
                        position.to_array(),
                        format!(
                            "effector {} reach {:.2} pull {:.2}{solved}",
                            target.effector, target.reach, target.pull
                        ),
                    )),
                    IkGoal::Rotation { .. } => None,
                })
                .unzip();
            rec.log(
                format!("{base}/ik_targets"),
                &Points3D::new(targets)
                    .with_radii([0.02])
                    .with_colors([TARGET])
                    .with_labels(labels)
                    .with_show_labels(false),
            )
        }
        PoseStage::Final => {
            let forward = sample.character.orientation * Vec3::NEG_Z;
            let flat = Vec3::new(forward.x, 0.0, forward.z).normalize_or_zero();
            rec.log(
                "world/rico/heading",
                &Arrows3D::from_vectors([(flat * HEADING_M).to_array()])
                    .with_colors([HEADING])
                    .with_radii([0.02]),
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use glam::Quat;
    use tracking_format::event::{BODY_BONE_PARENTS, BODY_BONES, Diagnostic};

    use super::*;

    fn at(position: Vec3) -> Option<Pose> {
        Some(Pose {
            position,
            orientation: Quat::IDENTITY,
        })
    }

    #[test]
    fn a_version_9_note_of_the_drawn_arms_reads_as_the_typed_event() {
        let detail = "stage=post_presentation_palette space=model sequence=812 dtf=0.250000 \
            left_shoulder_m=[-0.2, 1.4, 0.0] left_elbow_m=[-0.4, 1.2, 0.1] left_wrist_m=[-0.5, 1.0, 0.3] \
            right_shoulder_m=[0.2, 1.4, 0.0] right_elbow_m=[0.4, 1.2, 0.1] right_wrist_m=[0.5, 1.0, 0.3]";
        let note = |source: &'static str, what: &'static str, detail: Option<String>| {
            EventKind::Diagnostic(Box::new(Diagnostic {
                source: source.into(),
                hand: None,
                what: what.into(),
                detail: detail.map(Into::into),
            }))
        };
        let arms = drawn_arms_of(&note(
            "presentation",
            "drawn arm joints",
            Some(detail.to_owned()),
        ))
        .unwrap();
        assert_eq!(arms.sequence, 812);
        assert_eq!(arms.dtf, 0.25);
        assert_eq!(arms.joints[0][1], Vec3::new(-0.4, 1.2, 0.1));
        assert_eq!(arms.joints[1][2], Vec3::new(0.5, 1.0, 0.3));
        // The typed event is the same arms, and another note is not.
        let typed = EventKind::DrawnArms(Box::new(arms.clone()));
        assert_eq!(drawn_arms_of(&typed), Some(arms));
        assert_eq!(drawn_arms_of(&note("pouch", "not placed", None)), None);
    }

    #[test]
    fn every_present_bone_with_a_present_parent_is_a_segment() {
        let bones: Vec<Option<Pose>> = (0..BODY_BONES.len())
            .map(|i| at(Vec3::new(0.0, i as f32, 0.0)))
            .collect();
        let segments = bone_segments(&bones, &BODY_BONE_PARENTS);
        // Every bone but the hips has a parent.
        assert_eq!(segments.len(), BODY_BONES.len() - 1);
        // The left hand hangs from the left forearm.
        assert!(segments.contains(&[Vec3::new(0.0, 9.0, 0.0), Vec3::new(0.0, 10.0, 0.0)]));
    }

    #[test]
    fn a_missing_bone_drops_its_own_segment_and_its_childrens() {
        let mut bones: Vec<Option<Pose>> = (0..BODY_BONES.len())
            .map(|i| at(Vec3::new(i as f32, 0.0, 0.0)))
            .collect();
        // Without the left forearm, neither the arm to it nor the hand from it is drawn.
        bones[9] = None;
        let segments = bone_segments(&bones, &BODY_BONE_PARENTS);
        assert_eq!(segments.len(), BODY_BONES.len() - 3);
        assert!(segments.iter().all(|[a, b]| a.x != 9.0 && b.x != 9.0));
    }
}
