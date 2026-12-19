//! One camera sample measured against the body: the eye's clearance, the share of the central view
//! the torso and legs obscure, and the body's, the camera's, and the drawn head's pitch.

use glam::Vec3;
use serde::Serialize;
use tracking_format::model::Pose;

use crate::body_scan::{
    ScanConfig,
    body::{self, BodyCapsule, Region, Segment},
    geometry::closest_on_segment,
    series::Pass,
};

/// What one camera sample measured.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(crate) struct Measure {
    /// The eye's least distance from the surface of a torso, leg, or upper-arm capsule, metres:
    /// negative inside. `None` when the pass placed none of them.
    pub(crate) clearance_m: Option<f32>,
    /// The segment that distance is to.
    pub(crate) nearest: Option<&'static Segment>,
    /// The angle between the camera's facing and the direction from the eye to the nearest point
    /// of that segment's axis, degrees: under 90 the eye looks into the body there, over it out of
    /// it. Zero with the eye on the axis.
    pub(crate) core_angle_deg: Option<f32>,
    /// The share of the ray grid that counts as obscured, `0..=1`.
    pub(crate) obscured: f32,
    /// What most of those rays met, when any did.
    pub(crate) obscured_by: Option<Obscurer>,
    /// The share of the ray grid that looks through the inside of a torso, leg, or upper-arm
    /// capsule, `0..=1`.
    pub(crate) inside: f32,
    pub(crate) pitch: Pitch,
    /// The eye in the character's model space.
    pub(crate) eye_model: Vec3,
    /// Whether the eye is in the neck ([`body::neck_contains`]), where the capsules around it do
    /// not count.
    pub(crate) in_neck: bool,
    /// The eye's distance from the nearest upper-torso joint ([`body::UPPER_TORSO_JOINTS`]),
    /// metres.
    pub(crate) upper_torso_m: Option<f32>,
    /// The eye less the drawn head bone, in model space, metres.
    pub(crate) eye_from_head: Option<Vec3>,
    /// The eye less the drawn head bone, in the bone's own frame, metres.
    pub(crate) eye_in_head: Option<Vec3>,
    /// The eye's distance from the drawn head's eyes ([`ScanConfig::head_eye_m`]), metres.
    pub(crate) head_eye_m: Option<f32>,
    /// The angle between the camera's facing and the drawn head's, degrees.
    pub(crate) head_angle_deg: Option<f32>,
}

/// The pitches around a camera sample, degrees.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(crate) struct Pitch {
    /// The body's pitch ([`body::body_pitch_deg`]): positive face down.
    pub(crate) body_deg: Option<f32>,
    /// The camera's: its facing's elevation over the horizon, positive up.
    pub(crate) camera_deg: f32,
    /// The drawn head bone's facing's elevation, positive up.
    pub(crate) head_deg: Option<f32>,
}

impl Pitch {
    /// The camera's pitch from the chest's facing, degrees: the camera's pitch plus the body's,
    /// wrapped to `-180..180`. Zero when the camera looks where the chest faces; the turn a camera
    /// that rode the body's pitch would need to take back.
    pub(crate) fn camera_over_body_deg(&self) -> Option<f32> {
        self.body_deg.map(|body| wrap_deg(self.camera_deg + body))
    }

    /// The camera's pitch less the drawn head's, degrees: positive when the camera looks higher.
    pub(crate) fn camera_over_head_deg(&self) -> Option<f32> {
        self.head_deg.map(|head| wrap_deg(self.camera_deg - head))
    }
}

/// The ray grid across the central view, in the camera's own frame (facing -Z, +Y up).
pub(crate) struct RayGrid {
    directions: Vec<Vec3>,
}

impl RayGrid {
    pub(crate) fn new(config: &ScanConfig) -> Self {
        let steps = |count: usize, half_deg: f32| -> Vec<f32> {
            let half = half_deg.to_radians();
            match count {
                0 => Vec::new(),
                1 => vec![0.0],
                _ => (0..count)
                    .map(|i| (-half + 2.0 * half * i as f32 / (count - 1) as f32).tan())
                    .collect(),
            }
        };
        let across = steps(config.ray_columns, config.ray_half_width_deg);
        let up = steps(config.ray_rows, config.ray_half_height_deg);
        let directions = up
            .iter()
            .flat_map(|&y| {
                across
                    .iter()
                    .map(move |&x| Vec3::new(x, y, -1.0).normalize())
            })
            .collect();
        Self { directions }
    }

    pub(crate) fn len(&self) -> usize {
        self.directions.len()
    }
}

/// Measure the eye `eye` (world space) against the body placed by `frame`.
pub(crate) fn measure(
    eye: &Pose,
    frame: &Pass<'_>,
    grid: &RayGrid,
    config: &ScanConfig,
) -> Measure {
    let to_model = frame.character.inverse();
    let eye_model = to_model.transform_point(eye.position);
    let mut capsules = body::capsules(frame.bones);
    // The camera lives in the neck by design, and the head and neck are not drawn around it: a
    // capsule that reaches into the neck around an eye there is the neck, not the body in the way.
    let in_neck = body::neck_contains(frame.bones, eye_model);
    if in_neck {
        capsules.retain(|capsule| capsule.capsule.clearance(eye_model) > 0.0);
    }
    let nearest_capsule = capsules
        .iter()
        .filter(|capsule| capsule.segment.region.clips())
        .map(|capsule| (capsule.capsule.clearance(eye_model), capsule))
        .min_by(|a, b| a.0.total_cmp(&b.0));
    let facing_model = to_model.orientation * eye.orientation * Vec3::NEG_Z;
    let core_angle_deg = nearest_capsule.map(|(_, capsule)| {
        let core = closest_on_segment(eye_model, capsule.capsule.a, capsule.capsule.b) - eye_model;
        core.try_normalize().map_or(0.0, |core| {
            core.dot(facing_model).clamp(-1.0, 1.0).acos().to_degrees()
        })
    });
    let (clearance_m, nearest) = nearest_capsule.map_or((None, None), |(clearance, capsule)| {
        (Some(clearance), Some(capsule.segment))
    });
    let view = View {
        eye,
        to_model: &to_model,
        facing: body::chest_facing(frame.bones),
    };
    let rays = rays(&view, &capsules, grid, config);
    let camera_facing = eye.orientation * Vec3::NEG_Z;
    let rotation = frame.character.orientation;
    let head_facing = body::head_facing(frame.bones, rotation);
    let eye_in_head = body::in_head_frame(frame.bones, eye_model);
    Measure {
        clearance_m,
        nearest,
        core_angle_deg,
        obscured: rays.obscured,
        obscured_by: rays.obscured_by,
        inside: rays.inside,
        pitch: Pitch {
            body_deg: body::body_pitch_deg(frame.bones, rotation),
            camera_deg: body::elevation_deg(camera_facing),
            head_deg: head_facing.map(body::elevation_deg),
        },
        eye_model,
        in_neck,
        upper_torso_m: body::upper_torso_distance(frame.bones, eye_model),
        eye_from_head: body::head_position(frame.bones).map(|head| eye_model - head),
        eye_in_head,
        head_eye_m: eye_in_head.map(|eye| eye.distance(Vec3::from_array(config.head_eye_m))),
        head_angle_deg: head_facing
            .map(|head| camera_facing.dot(head).clamp(-1.0, 1.0).acos().to_degrees()),
    }
}

/// What most of the rays that count as obscured met.
#[derive(Debug, Copy, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Obscurer {
    /// The torso, from in front or from inside.
    Torso,
    /// The torso's back: the camera is behind it.
    Back,
    Legs,
}

impl Obscurer {
    pub fn name(self) -> &'static str {
        match self {
            Obscurer::Torso => "torso",
            Obscurer::Back => "back",
            Obscurer::Legs => "legs",
        }
    }
}

/// The eye looking at the body.
struct View<'a> {
    /// The eye, world space.
    eye: &'a Pose,
    /// The character's world-to-model transform.
    to_model: &'a Pose,
    /// The chest's facing in model space, when the pass places it.
    facing: Option<Vec3>,
}

/// The scene's near plane, metres: a surface nearer the eye than this is cut away, and the ray goes
/// on into what lies behind it.
pub(crate) const NEAR_PLANE_M: f32 = 0.02;

/// What the grid's rays saw.
#[derive(Debug, Copy, Clone, PartialEq)]
struct Rays {
    /// The share that counts as obscured.
    obscured: f32,
    /// What most of those met.
    obscured_by: Option<Obscurer>,
    /// The share that looks through the inside of a torso, leg, or upper-arm capsule.
    inside: f32,
}

/// What a ray sees first of one capsule.
#[derive(Debug, Copy, Clone, PartialEq)]
enum Sight {
    /// The capsule's outside, at this distance.
    Outside(f32),
    /// Its inside: the ray starts inside it, or enters it within the near plane, and goes on
    /// through at least `inside_view_m` of it.
    Inside,
}

impl Sight {
    fn distance(self) -> f32 {
        match self {
            Sight::Outside(distance) => distance,
            Sight::Inside => 0.0,
        }
    }
}

/// What the grid's rays see of the body.
///
/// Each ray takes the first capsule it sees within `ray_range_m`: the outside of one it enters past
/// the near plane, or the inside of one it starts in or enters within it and goes on through for at
/// least `inside_view_m` (a ray that leaves the body sooner looks straight out of it, and the near
/// plane cuts the thin layer away). A ray on the torso or a leg counts as obscured when it sees the
/// inside, or points no more than `horizon_band_deg` below the world's horizon, or meets the body
/// within `near_hit_m` of the eye, or meets the torso's back (a surface facing within
/// `back_facing_deg` of straight back from the chest's facing). Looking down at one's own chest and
/// legs, as one does standing or walking, puts them well below the horizon, further than that from
/// the eye, and facing it, so it does not count; a body pitched up into the eye-line, legs swung up
/// in front, the camera inside the torso, or the camera behind it does.
fn rays(view: &View<'_>, capsules: &[BodyCapsule], grid: &RayGrid, config: &ScanConfig) -> Rays {
    if grid.len() == 0 {
        return Rays {
            obscured: 0.0,
            obscured_by: None,
            inside: 0.0,
        };
    }
    let origin = view.to_model.transform_point(view.eye.position);
    let back_cos = config.back_facing_deg.to_radians().cos();
    let mut counts = [0usize; 3];
    let mut inside = 0usize;
    for &local in &grid.directions {
        let world = view.eye.orientation * local;
        let direction = view.to_model.orientation * world;
        let Some((sight, capsule)) = capsules
            .iter()
            .filter_map(|capsule| {
                let (entry, exit) = capsule.capsule.span(origin, direction)?;
                let sight = if entry >= NEAR_PLANE_M {
                    Sight::Outside(entry)
                } else if exit - entry >= config.inside_view_m {
                    Sight::Inside
                } else {
                    return None;
                };
                (sight.distance() <= config.ray_range_m).then_some((sight, capsule))
            })
            .min_by(|a, b| a.0.distance().total_cmp(&b.0.distance()))
        else {
            continue;
        };
        let region = capsule.segment.region;
        if sight == Sight::Inside && region.clips() {
            inside += 1;
        }
        if !region.obscures() {
            continue;
        }
        let counted = match sight {
            Sight::Inside => true,
            Sight::Outside(distance) => {
                body::elevation_deg(world) >= -config.horizon_band_deg
                    || distance <= config.near_hit_m
                    || is_back(view, capsule, origin + direction * distance, back_cos)
            }
        };
        if !counted {
            continue;
        }
        let obscurer = match (region, sight) {
            (Region::Legs, _) => Obscurer::Legs,
            (_, Sight::Outside(distance))
                if is_back(view, capsule, origin + direction * distance, back_cos) =>
            {
                Obscurer::Back
            }
            _ => Obscurer::Torso,
        };
        counts[obscurer as usize] += 1;
    }
    let rays = grid.len() as f32;
    Rays {
        obscured: counts.iter().sum::<usize>() as f32 / rays,
        obscured_by: [Obscurer::Torso, Obscurer::Back, Obscurer::Legs]
            .into_iter()
            .filter(|obscurer| counts[*obscurer as usize] > 0)
            .max_by_key(|obscurer| counts[*obscurer as usize]),
        inside: inside as f32 / rays,
    }
}

/// Whether `point`, on the surface of the torso's `capsule`, faces within the back-facing angle of
/// straight back from the chest's facing.
fn is_back(view: &View<'_>, capsule: &BodyCapsule, point: Vec3, back_cos: f32) -> bool {
    if capsule.segment.region != Region::Torso {
        return false;
    }
    let Some(facing) = view.facing else {
        return false;
    };
    let normal = (point - closest_on_segment(point, capsule.capsule.a, capsule.capsule.b))
        .normalize_or_zero();
    normal.dot(-facing) >= back_cos
}

fn wrap_deg(degrees: f32) -> f32 {
    (degrees + 180.0).rem_euclid(360.0) - 180.0
}

#[cfg(test)]
mod tests {
    use glam::Quat;
    use tracking_format::event::BODY_BONES;

    use super::*;
    use crate::body_scan::episodes::Flags;

    /// A standing body facing -Z, 1.8 m tall, with the arms down at the sides and the eye 10 cm
    /// ahead of the head bone; `lean_back_deg` tips it back about the feet (face up), as a body
    /// pitched up into the view, and `legs_up_deg` swings the legs forward and up from the hips.
    fn standing(lean_back_deg: f32, legs_up_deg: f32) -> Vec<Option<Pose>> {
        let positions: [(&str, Vec3); 23] = [
            ("Hips", Vec3::new(0.0, 0.95, 0.0)),
            ("Spine", Vec3::new(0.0, 1.03, 0.0)),
            ("Spine1", Vec3::new(0.0, 1.12, 0.0)),
            ("Spine2", Vec3::new(0.0, 1.22, 0.0)),
            ("Sternum", Vec3::new(0.0, 1.32, 0.0)),
            ("Neck", Vec3::new(0.0, 1.43, 0.02)),
            ("Head", Vec3::new(0.0, 1.52, 0.0)),
            ("LeftShoulder", Vec3::new(-0.05, 1.36, 0.0)),
            ("LeftArm", Vec3::new(-0.18, 1.38, 0.0)),
            ("LeftForeArm", Vec3::new(-0.22, 1.10, 0.02)),
            ("LeftHand", Vec3::new(-0.24, 0.85, 0.0)),
            ("RightShoulder", Vec3::new(0.05, 1.36, 0.0)),
            ("RightArm", Vec3::new(0.18, 1.38, 0.0)),
            ("RightForeArm", Vec3::new(0.22, 1.10, 0.02)),
            ("RightHand", Vec3::new(0.24, 0.85, 0.0)),
            ("LeftUpLeg", Vec3::new(-0.09, 0.88, 0.0)),
            ("LeftLeg", Vec3::new(-0.10, 0.48, 0.0)),
            ("LeftFoot", Vec3::new(-0.10, 0.08, 0.02)),
            ("LeftToeBase", Vec3::new(-0.10, 0.02, -0.12)),
            ("RightUpLeg", Vec3::new(0.09, 0.88, 0.0)),
            ("RightLeg", Vec3::new(0.10, 0.48, 0.0)),
            ("RightFoot", Vec3::new(0.10, 0.08, 0.02)),
            ("RightToeBase", Vec3::new(0.10, 0.02, -0.12)),
        ];
        let lean = Quat::from_rotation_x(lean_back_deg.to_radians());
        let legs = Quat::from_rotation_x(legs_up_deg.to_radians());
        let hips = positions[0].1;
        BODY_BONES
            .iter()
            .map(|name| {
                let (_, mut position) = *positions.iter().find(|(n, _)| n == name).unwrap();
                let leg = name.contains("Leg") && *name != "LeftUpLeg" && *name != "RightUpLeg"
                    || name.contains("Foot")
                    || name.contains("Toe");
                if leg {
                    position = hips + legs * (position - hips);
                }
                Some(Pose {
                    position: lean * position,
                    // The skeleton's bones face along their local -Y.
                    orientation: lean * Quat::from_rotation_x(std::f32::consts::FRAC_PI_2),
                })
            })
            .collect()
    }

    /// The eye 10 cm ahead of and 8 cm over the head bone (after the body's lean), pitched by
    /// `pitch_deg` over the horizon.
    fn eye_over(bones: &[Option<Pose>], pitch_deg: f32) -> Pose {
        let head = bones[6].unwrap().position;
        Pose {
            position: head + Vec3::new(0.0, 0.08, -0.10),
            orientation: Quat::from_rotation_x(pitch_deg.to_radians()),
        }
    }

    fn frame(bones: &[Option<Pose>]) -> Pass<'_> {
        Pass {
            time_s: 0.0,
            character: Pose {
                position: Vec3::new(100.0, 20.0, -50.0),
                orientation: Quat::from_rotation_y(0.7),
            },
            bones,
        }
    }

    fn world(frame: &Pass<'_>, eye: Pose) -> Pose {
        Pose {
            position: frame.character.transform_point(eye.position),
            orientation: frame.character.orientation * eye.orientation,
        }
    }

    /// Measure the eye at `position` in model space, pitched `pitch_deg` over the horizon and
    /// turned `yaw_deg` from Rico's facing, against `bones` placed off the world's origin.
    fn measure_at(bones: &[Option<Pose>], position: Vec3, pitch_deg: f32, yaw_deg: f32) -> Measure {
        let config = ScanConfig::default();
        let frame = frame(bones);
        let eye = Pose {
            position,
            orientation: Quat::from_rotation_y(yaw_deg.to_radians())
                * Quat::from_rotation_x(pitch_deg.to_radians()),
        };
        measure(&world(&frame, eye), &frame, &RayGrid::new(&config), &config)
    }

    fn flags(measure: &Measure) -> Flags {
        Flags::of(measure, &ScanConfig::default())
    }

    /// The drawn head's eyes in the fixture's head frame: 10 cm forward (the bone's -Y) and 8 cm
    /// up (its -Z, the fixture's bone being turned a quarter about X).
    fn fixture_config() -> ScanConfig {
        ScanConfig {
            head_eye_m: [0.0, -0.10, -0.08],
            ..ScanConfig::default()
        }
    }

    fn measure_with(
        config: &ScanConfig,
        bones: &[Option<Pose>],
        position: Vec3,
        yaw_deg: f32,
    ) -> Measure {
        let frame = frame(bones);
        let eye = Pose {
            position,
            orientation: Quat::from_rotation_y(yaw_deg.to_radians()),
        };
        measure(&world(&frame, eye), &frame, &RayGrid::new(config), config)
    }

    #[test]
    fn an_eye_at_the_drawn_heads_eyes_is_not_detached_and_one_far_from_them_is() {
        let config = fixture_config();
        let bones = standing(0.0, 0.0);
        let at = eye_over(&bones, 0.0).position;
        let home = measure_with(&config, &bones, at, 0.0);
        assert!(home.head_eye_m.unwrap() < 1.0e-4, "{home:?}");
        assert!(!Flags::of(&home, &config).detached);
        // Leaning a little, as a player does, is not detachment.
        let leaning = measure_with(&config, &bones, at + Vec3::new(0.0, -0.1, -0.2), 0.0);
        assert!(
            (leaning.head_eye_m.unwrap() - 0.224).abs() < 1.0e-2,
            "{leaning:?}"
        );
        assert!(!Flags::of(&leaning, &config).detached);
        // A metre to the side, as at the canopy's opening, is.
        let beside = measure_with(&config, &bones, at + Vec3::X, 0.0);
        assert!(
            (beside.head_eye_m.unwrap() - 1.0).abs() < 1.0e-3,
            "{beside:?}"
        );
        assert!(Flags::of(&beside, &config).detached);
    }

    #[test]
    fn the_collar_facing_away_from_the_head_looks_through_it_and_the_head_height_does_not() {
        let config = fixture_config();
        let bones = standing(0.0, 0.0);
        let neck = bones[5].unwrap().position;
        let collar = neck + Vec3::new(0.0, -0.05, -0.1);
        // At the collar facing where the head does, and facing 60 degrees from it.
        let ahead = measure_with(&config, &bones, collar, 0.0);
        assert!(ahead.head_angle_deg.unwrap() < 1.0, "{ahead:?}");
        assert!(!Flags::of(&ahead, &config).through_head);
        let turned = measure_with(&config, &bones, collar, 60.0);
        assert!(
            (turned.head_angle_deg.unwrap() - 60.0).abs() < 0.1,
            "{turned:?}"
        );
        assert!(Flags::of(&turned, &config).through_head);
        // The same turn from the head's own height is a player looking around.
        let high = measure_with(&config, &bones, eye_over(&bones, 0.0).position, 60.0);
        assert!(high.upper_torso_m.unwrap() > config.collar_m, "{high:?}");
        assert!(!Flags::of(&high, &config).through_head);
    }

    #[test]
    fn looking_down_at_ones_own_chest_and_legs_is_not_obscured() {
        let bones = standing(0.0, 0.0);
        for pitch in [0.0, -30.0, -60.0, -80.0] {
            let measure = measure_at(&bones, eye_over(&bones, pitch).position, pitch, 0.0);
            assert_eq!(
                flags(&measure),
                Flags::default(),
                "pitch {pitch}: {measure:?}"
            );
            assert!(measure.clearance_m.unwrap() > 0.0, "{measure:?}");
            assert!(measure.pitch.body_deg.unwrap().abs() < 5.0);
            assert!((measure.pitch.camera_deg - pitch).abs() < 1.0e-3);
        }
    }

    #[test]
    fn legs_swung_up_into_a_level_view_are_obscuring() {
        // Rico lies back 70 degrees with his legs swung up in front, as in a ragdoll or a reel,
        // while the camera's horizon stays level.
        let bones = standing(70.0, 60.0);
        let eye = eye_over(&bones, 0.0).position;
        let up = measure_at(&bones, eye, 0.0, 0.0);
        assert!(flags(&up).obscure, "{up:?}");
        // The body faces up 70 degrees (and the fixture's neck sits 2 cm behind its hips, 2.4 more),
        // so the level camera is that far below the chest's facing.
        let body = up.pitch.body_deg.unwrap();
        assert!((body + 72.4).abs() < 0.5, "{body}");
        assert!((up.pitch.camera_over_body_deg().unwrap() - body).abs() < 1.0e-3);
        // From the same eye, the legs left down along the body fill less of the view.
        let down = measure_at(&standing(70.0, 0.0), eye, 0.0, 0.0);
        assert!(up.obscured > down.obscured + 0.05, "{up:?} {down:?}");
    }

    #[test]
    fn a_camera_inside_the_torso_clips_and_is_obscured() {
        let bones = standing(0.0, 0.0);
        let measure = measure_at(&bones, Vec3::new(0.0, 1.27, 0.0), 0.0, 0.0);
        assert!(measure.clearance_m.unwrap() < -0.1, "{measure:?}");
        assert_eq!(measure.nearest.unwrap().region, Region::Torso);
        assert!(measure.obscured > 0.9, "{measure:?}");
        assert_eq!(
            flags(&measure),
            Flags {
                clip: true,
                obscure: true,
                ..Flags::default()
            }
        );
    }

    #[test]
    fn a_camera_behind_the_back_sees_the_back() {
        let bones = standing(0.0, 0.0);
        // Behind the back, looking ahead through it, and above it looking down at it.
        for (position, pitch) in [
            (Vec3::new(0.0, 1.35, 0.3), 0.0),
            (Vec3::new(0.0, 1.75, 0.45), -50.0),
        ] {
            let measure = measure_at(&bones, position, pitch, 0.0);
            assert!(measure.clearance_m.unwrap() > 0.0);
            assert!(flags(&measure).obscure, "{measure:?}");
            assert_eq!(measure.obscured_by, Some(Obscurer::Back), "{measure:?}");
        }
    }

    #[test]
    fn the_eye_just_inside_the_chest_clips_only_looking_into_it() {
        let bones = standing(0.0, 0.0);
        // A centimetre under the chest's front surface, at the sternum's height.
        let skin = Vec3::new(0.0, 1.28, -0.13);
        let out = measure_at(&bones, skin, 0.0, 0.0);
        assert!(out.clearance_m.unwrap() < 0.0, "{out:?}");
        assert!(
            !flags(&out).clip,
            "looking straight out of the body: {out:?}"
        );
        let back_in = measure_at(&bones, skin, -10.0, 180.0);
        assert!(flags(&back_in).clip, "looking back into it: {back_in:?}");
    }

    #[test]
    fn the_eye_in_the_neck_ignores_the_capsules_reaching_into_it() {
        let bones = standing(0.0, 0.0);
        // Just over the neck's base, inside the collar's capsule, looking up and ahead.
        let neck = Vec3::new(0.0, 1.45, 0.0);
        let measure = measure_at(&bones, neck, 45.0, 0.0);
        assert!(measure.in_neck);
        assert_eq!(flags(&measure), Flags::default(), "{measure:?}");
        // The same place with the neck's base lowered out of reach is inside the collar.
        let mut dropped = bones.clone();
        dropped[5].as_mut().unwrap().position.y = 1.30;
        dropped[6].as_mut().unwrap().position.y = 1.32;
        let measure = measure_at(&dropped, neck, -60.0, 0.0);
        assert!(!measure.in_neck);
        assert!(measure.clearance_m.unwrap() < 0.0, "{measure:?}");
    }
}
