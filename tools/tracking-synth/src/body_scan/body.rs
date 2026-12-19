//! Rico's body as capsules along the recorded bones, and the body's and the drawn head's pitch.
//!
//! Each capsule runs along one bone segment of [`BODY_BONES`], parent to child, with a radius that
//! approximates the drawn body there. The torso's two radii are the procedural body's own torso
//! keep-out (`data/body/procedural.toml`, `[keep_out]`), which the hands and elbows are kept out of
//! and the physical hands' torso capsules scale from; the limbs' are chosen to Rico's drawn size
//! (his jacket's sleeves and his trousers), since the mod has no limb volumes of its own. The neck
//! and the head have none: the camera lives there by design.

use glam::{Quat, Vec3};
use serde::Serialize;
use tracking_format::{
    event::{BODY_BONE_PARENTS, BODY_BONES},
    model::Pose,
};

use crate::body_scan::geometry::{Capsule, segment_distance};

/// The part of the body a capsule belongs to.
#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Region {
    /// The hips, the spine, the chest, and the clavicles.
    Torso,
    /// The thighs, the shins, and the feet.
    Legs,
    UpperArms,
    /// The forearms and the hands.
    Forearms,
}

impl Region {
    pub fn name(self) -> &'static str {
        match self {
            Region::Torso => "torso",
            Region::Legs => "legs",
            Region::UpperArms => "upper arms",
            Region::Forearms => "forearms",
        }
    }

    /// Whether the eye's clearance is measured against this region. The forearms and hands are
    /// left out: the player holds them in front of the eyes at will.
    pub(crate) fn clips(self) -> bool {
        !matches!(self, Region::Forearms)
    }

    /// Whether a ray that meets this region first counts toward the view being obscured. The arms
    /// still stop a ray, so that a hand in front of the chest hides it.
    pub(crate) fn obscures(self) -> bool {
        matches!(self, Region::Torso | Region::Legs)
    }
}

/// One capsule of the body.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(crate) struct Segment {
    /// The bone the segment ends at; it starts at that bone's parent.
    pub(crate) child: &'static str,
    /// The name the reports give it.
    pub(crate) name: &'static str,
    pub(crate) region: Region,
    pub(crate) radius_m: f32,
}

/// The chest's radius, metres: the procedural body's chest keep-out (`[keep_out] chest_radius_m`).
pub(crate) const CHEST_RADIUS_M: f32 = 0.14;

/// The abdomen's radius, metres: the procedural body's abdomen keep-out (`[keep_out]
/// abdomen_radius_m`).
pub(crate) const ABDOMEN_RADIUS_M: f32 = 0.13;

/// The collar's radius, metres: the top of the chest, from the sternum to the neck's base, which
/// narrows to the neck. Slimmer than the chest so that the capsule's end over the neck's base does
/// not reach up past the jaw.
pub(crate) const COLLAR_RADIUS_M: f32 = 0.09;

/// The clavicles' and shoulders' radius, metres: the shoulder's bulk over the joint, with the
/// jacket.
pub(crate) const CLAVICLE_RADIUS_M: f32 = 0.07;

/// The pelvis's radius out to each hip joint, metres.
pub(crate) const PELVIS_RADIUS_M: f32 = 0.12;

/// The upper arm's radius, metres, in its sleeve. The eye a centimetre inside a fuller arm beside
/// the head showed nothing of it in the video, while the arm cutting into the view put the eye three
/// centimetres or more inside this one.
pub(crate) const UPPER_ARM_RADIUS_M: f32 = 0.045;

/// The forearm's and the hand's radius, metres: the hand's as the physical hands' hand bodies take
/// it (`data/hands/bodies.toml`, `radius_m`).
pub(crate) const FOREARM_RADIUS_M: f32 = 0.04;

/// How far the hand reaches past the wrist, along the forearm, metres: the palm and the curled
/// fingers. The recording has no finger bones.
pub(crate) const HAND_LENGTH_M: f32 = 0.09;

/// The thigh's radius, metres.
pub(crate) const THIGH_RADIUS_M: f32 = 0.085;

/// The shin's radius, metres, in the trousers and the boot.
pub(crate) const SHIN_RADIUS_M: f32 = 0.06;

/// The foot's radius, metres, in the boot.
pub(crate) const FOOT_RADIUS_M: f32 = 0.05;

/// The body's capsules, by the bone each ends at. Every bone of [`BODY_BONES`] but the hips (which
/// has no parent) and the head (whose segment is the neck) ends one.
pub(crate) const SEGMENTS: [Segment; 21] = [
    segment("Spine", "abdomen", Region::Torso, ABDOMEN_RADIUS_M),
    segment("Spine1", "abdomen", Region::Torso, ABDOMEN_RADIUS_M),
    segment("Spine2", "lower chest", Region::Torso, ABDOMEN_RADIUS_M),
    segment("Sternum", "chest", Region::Torso, CHEST_RADIUS_M),
    segment("Neck", "collar", Region::Torso, COLLAR_RADIUS_M),
    segment(
        "LeftShoulder",
        "left clavicle",
        Region::Torso,
        CLAVICLE_RADIUS_M,
    ),
    segment("LeftArm", "left shoulder", Region::Torso, CLAVICLE_RADIUS_M),
    segment(
        "LeftForeArm",
        "left upper arm",
        Region::UpperArms,
        UPPER_ARM_RADIUS_M,
    ),
    segment(
        "LeftHand",
        "left forearm",
        Region::Forearms,
        FOREARM_RADIUS_M,
    ),
    segment(
        "RightShoulder",
        "right clavicle",
        Region::Torso,
        CLAVICLE_RADIUS_M,
    ),
    segment(
        "RightArm",
        "right shoulder",
        Region::Torso,
        CLAVICLE_RADIUS_M,
    ),
    segment(
        "RightForeArm",
        "right upper arm",
        Region::UpperArms,
        UPPER_ARM_RADIUS_M,
    ),
    segment(
        "RightHand",
        "right forearm",
        Region::Forearms,
        FOREARM_RADIUS_M,
    ),
    segment("LeftUpLeg", "left hip", Region::Torso, PELVIS_RADIUS_M),
    segment("LeftLeg", "left thigh", Region::Legs, THIGH_RADIUS_M),
    segment("LeftFoot", "left shin", Region::Legs, SHIN_RADIUS_M),
    segment("LeftToeBase", "left foot", Region::Legs, FOOT_RADIUS_M),
    segment("RightUpLeg", "right hip", Region::Torso, PELVIS_RADIUS_M),
    segment("RightLeg", "right thigh", Region::Legs, THIGH_RADIUS_M),
    segment("RightFoot", "right shin", Region::Legs, SHIN_RADIUS_M),
    segment("RightToeBase", "right foot", Region::Legs, FOOT_RADIUS_M),
];

/// The capsules past the wrists, [`HAND_LENGTH_M`] along the forearm, by the hand bone each starts
/// at.
pub(crate) const HANDS: [Segment; 2] = [
    segment("LeftHand", "left hand", Region::Forearms, FOREARM_RADIUS_M),
    segment(
        "RightHand",
        "right hand",
        Region::Forearms,
        FOREARM_RADIUS_M,
    ),
];

/// One posed capsule, with the segment it stands for.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(crate) struct BodyCapsule {
    pub(crate) capsule: Capsule,
    pub(crate) segment: &'static Segment,
}

/// The body's capsules for one pass's bones, in the bones' own space (the character's model space).
/// A capsule whose bones the pass lacks is left out.
pub(crate) fn capsules(bones: &[Option<Pose>]) -> Vec<BodyCapsule> {
    let position = |index: usize| {
        bones
            .get(index)
            .and_then(Option::as_ref)
            .map(|b| b.position)
    };
    let mut out = Vec::with_capacity(SEGMENTS.len() + HANDS.len());
    for segment in &SEGMENTS {
        let child = bone(segment.child);
        let (Some(parent), Some(b)) = (BODY_BONE_PARENTS[child], position(child)) else {
            continue;
        };
        let Some(a) = position(parent) else { continue };
        out.push(BodyCapsule {
            capsule: Capsule {
                a,
                b,
                radius: segment.radius_m,
            },
            segment,
        });
    }
    for segment in &HANDS {
        let wrist = bone(segment.child);
        let (Some(elbow_index), Some(a)) = (BODY_BONE_PARENTS[wrist], position(wrist)) else {
            continue;
        };
        let Some(elbow) = position(elbow_index) else {
            continue;
        };
        let Some(along) = (a - elbow).try_normalize() else {
            continue;
        };
        out.push(BodyCapsule {
            capsule: Capsule {
                a,
                b: a + along * HAND_LENGTH_M,
                radius: segment.radius_m,
            },
            segment,
        });
    }
    out
}

/// The body's pitch, degrees: the spine's axis (the hips to the neck's base) against the world's
/// up, measured in the body's own sagittal plane, positive as the chest turns to face down (leaning
/// forward, prone at 90) and negative as it turns to face up (leaning back, supine at -90).
/// `rotation` is the character's model-to-world rotation. `None` without the hips, the neck, or a
/// left-to-right pair (the hip joints, else the shoulders).
pub(crate) fn body_pitch_deg(bones: &[Option<Pose>], rotation: Quat) -> Option<f32> {
    let (spine, right) = torso_axes(bones)?;
    pitch_from_axes(rotation * spine, rotation * right)
}

/// Whether the pass places the torso: the hips and the neck's base.
pub(crate) fn has_torso(bones: &[Option<Pose>]) -> bool {
    ["Hips", "Neck"]
        .iter()
        .all(|name| bones.get(bone(name)).is_some_and(Option::is_some))
}

/// The chest's facing in model space: across the spine's axis from the body's left to its right,
/// as [`body_pitch_deg`] takes them.
pub(crate) fn chest_facing(bones: &[Option<Pose>]) -> Option<Vec3> {
    let (spine, right) = torso_axes(bones)?;
    spine.cross(right).try_normalize()
}

/// The neck's radius, metres: the drawn neck in the jacket's collar. The camera lives in the neck
/// by design.
pub(crate) const NECK_RADIUS_M: f32 = 0.06;

/// Whether `point` (model space) is in the neck: within [`NECK_RADIUS_M`] of the segment from the
/// neck's base to the head bone.
pub(crate) fn neck_contains(bones: &[Option<Pose>], point: Vec3) -> bool {
    let position = |name: &str| Some(bones.get(bone(name))?.as_ref()?.position);
    let (Some(neck), Some(head)) = (position("Neck"), position("Head")) else {
        return false;
    };
    segment_distance(point, neck, head) <= NECK_RADIUS_M
}

/// The spine's axis (the hips to the neck's base) and the body's left-to-right axis (the hip
/// joints, else the shoulders), model space.
fn torso_axes(bones: &[Option<Pose>]) -> Option<(Vec3, Vec3)> {
    let position = |name: &str| Some(bones.get(bone(name))?.as_ref()?.position);
    let spine = position("Neck")? - position("Hips")?;
    let across = |left: &str, right: &str| Some(position(right)? - position(left)?);
    let right = across("LeftUpLeg", "RightUpLeg")
        .filter(|v| v.length_squared() > 1.0e-6)
        .or_else(|| across("LeftArm", "RightArm"))?;
    Some((spine, right))
}

/// The pitch of a body whose spine runs along `spine` with its right side along `right`, both
/// world space, as [`body_pitch_deg`] gives it. The chest faces along `spine × right`, so its pitch
/// is the angle that facing has turned down from the horizontal, measured against the spine's tilt.
pub(crate) fn pitch_from_axes(spine: Vec3, right: Vec3) -> Option<f32> {
    let spine = spine.try_normalize()?;
    let facing = spine.cross(right).try_normalize()?;
    Some((-facing.y).atan2(spine.y).to_degrees())
}

/// The drawn head bone's facing in the world: the skeleton's head bone faces along its local -Y
/// (on foot in the 18 December 2026 take, that axis lies within about 24 degrees of the camera's
/// facing on average, and no other axis within 69). `rotation` is the character's model-to-world
/// rotation.
pub(crate) fn head_facing(bones: &[Option<Pose>], rotation: Quat) -> Option<Vec3> {
    let head = bones.get(bone("Head"))?.as_ref()?;
    Some(rotation * head.orientation * Vec3::NEG_Y)
}

/// The upper torso's joints, which the mod's near-field hide measures the eye against.
pub(crate) const UPPER_TORSO_JOINTS: [&str; 5] =
    ["Spine2", "Sternum", "Neck", "LeftShoulder", "RightShoulder"];

/// The eye's least distance from an [`UPPER_TORSO_JOINTS`] joint, metres, both in model space.
pub(crate) fn upper_torso_distance(bones: &[Option<Pose>], eye: Vec3) -> Option<f32> {
    UPPER_TORSO_JOINTS
        .iter()
        .filter_map(|name| bones.get(bone(name))?.as_ref())
        .map(|joint| joint.position.distance(eye))
        .min_by(f32::total_cmp)
}

/// The drawn head bone's position in model space.
pub(crate) fn head_position(bones: &[Option<Pose>]) -> Option<Vec3> {
    Some(bones.get(bone("Head"))?.as_ref()?.position)
}

/// The point `eye` (model space) less the drawn head bone, in the bone's own frame, metres.
pub(crate) fn in_head_frame(bones: &[Option<Pose>], eye: Vec3) -> Option<Vec3> {
    let head = bones.get(bone("Head"))?.as_ref()?;
    Some(head.orientation.inverse() * (eye - head.position))
}

/// The elevation of a world direction over the horizon, degrees: positive up.
pub(crate) fn elevation_deg(direction: Vec3) -> f32 {
    direction
        .normalize_or_zero()
        .y
        .clamp(-1.0, 1.0)
        .asin()
        .to_degrees()
}

const fn segment(
    child: &'static str,
    name: &'static str,
    region: Region,
    radius_m: f32,
) -> Segment {
    Segment {
        child,
        name,
        region,
        radius_m,
    }
}

/// The index of the bone named `name` in [`BODY_BONES`].
///
/// # Panics
///
/// When the set has no such bone: the names here are the set's own, which a test checks.
fn bone(name: &str) -> usize {
    BODY_BONES
        .iter()
        .position(|bone| *bone == name)
        .unwrap_or_else(|| panic!("the body bone set has no bone `{name}`"))
}

#[cfg(test)]
mod tests {
    use std::f32::consts::FRAC_PI_2;

    use super::*;

    #[test]
    fn every_segment_names_a_bone_with_a_parent_and_the_neck_and_head_have_none() {
        for segment in SEGMENTS.iter().chain(&HANDS) {
            assert!(
                BODY_BONE_PARENTS[bone(segment.child)].is_some(),
                "{segment:?}"
            );
        }
        assert!(SEGMENTS.iter().all(|s| s.child != "Head"));
        // Every bone but the hips and the head ends a segment, once.
        assert_eq!(SEGMENTS.len(), BODY_BONES.len() - 2);
        for (i, segment) in SEGMENTS.iter().enumerate() {
            assert!(SEGMENTS[..i].iter().all(|s| s.child != segment.child));
        }
    }

    #[test]
    fn the_torso_radii_are_the_procedural_bodys_keep_out() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../data/body/procedural.toml");
        let text = std::fs::read_to_string(&path).expect("the procedural body's tuning reads");
        let table: toml::Table = text.parse().expect("the procedural body's tuning parses");
        let keep_out = table["keep_out"].as_table().expect("a [keep_out] table");
        let radius = |key: &str| keep_out[key].as_float().expect("a radius") as f32;
        assert_eq!(radius("chest_radius_m"), CHEST_RADIUS_M);
        assert_eq!(radius("abdomen_radius_m"), ABDOMEN_RADIUS_M);
    }

    fn at(position: Vec3) -> Option<Pose> {
        Some(Pose {
            position,
            orientation: Quat::IDENTITY,
        })
    }

    #[test]
    fn a_full_pose_gives_every_capsule_and_a_missing_bone_drops_its_own() {
        let bones: Vec<Option<Pose>> = (0..BODY_BONES.len())
            .map(|i| at(Vec3::new(0.0, i as f32 * 0.1, 0.0)))
            .collect();
        assert_eq!(capsules(&bones).len(), SEGMENTS.len() + HANDS.len());
        let mut missing = bones.clone();
        missing[bone("LeftForeArm")] = None;
        // The upper arm to it and the forearm from it go; the hand's needs the forearm's direction.
        assert_eq!(capsules(&missing).len(), SEGMENTS.len() + HANDS.len() - 3);
    }

    #[test]
    fn the_pitch_is_zero_upright_and_signed_by_the_chests_facing() {
        // Rico faces -Z with his right along +X.
        let right = Vec3::X;
        let pitch = |degrees: f32| {
            let lean = degrees.to_radians();
            pitch_from_axes(Vec3::new(0.0, lean.cos(), -lean.sin()), right).unwrap()
        };
        assert!(pitch(0.0).abs() < 1.0e-4);
        assert!((pitch(30.0) - 30.0).abs() < 1.0e-3);
        assert!((pitch(90.0) - 90.0).abs() < 1.0e-3);
        assert!((pitch(-60.0) + 60.0).abs() < 1.0e-3);
        // Turned to face +X, the same lean reads the same.
        let turned = Quat::from_rotation_y(-FRAC_PI_2);
        let lean = 40.0_f32.to_radians();
        let spine = turned * Vec3::new(0.0, lean.cos(), -lean.sin());
        let measured = pitch_from_axes(spine, turned * right).unwrap();
        assert!((measured - 40.0).abs() < 1.0e-3, "{measured}");
    }
}
