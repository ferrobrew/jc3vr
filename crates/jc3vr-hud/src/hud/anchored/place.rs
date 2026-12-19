//! Where the hand- and wrist-anchored readouts go, and when they show. Pure.

use body_rig::math::smooth::half_life_factor;
use glam::{Mat3, Mat4, Quat, Vec2, Vec3};
use jc3vr_input::frame::{Hand, Pose};
use jc3vr_weapons::controllers::weapons::hud_feed::hand_ammo::ModelBox;

use crate::{controllers::summary::glance::PanelPose, hud::tuning::HAND_ANCHORED};

/// The ammunition quad's corners in the rendered gun's frame, with its lower edge `clearance`
/// above the model's local top and centred along its length. Its text axes follow the gun's +X
/// and +Y, without a view-facing turn or an independent follow filter. With no model box, the
/// lower edge sits `clearance` above the gun's origin. `None` for invalid geometry.
pub(crate) fn gun_ammo_corners(
    gun: Mat4,
    model: Option<ModelBox>,
    size: Vec2,
    clearance: f32,
) -> Option<[Vec3; 4]> {
    if !gun.is_finite()
        || !size.is_finite()
        || !size.cmpgt(Vec2::ZERO).all()
        || !clearance.is_finite()
        || clearance < 0.0
    {
        return None;
    }
    let (scale, rotation, _) = gun.to_scale_rotation_translation();
    if !scale.is_finite() || !scale.cmpgt(Vec3::ZERO).all() || !rotation.is_finite() {
        return None;
    }
    let local = match model {
        Some(model) => {
            if !model.min.is_finite() || !model.max.is_finite() || !model.max.cmpge(model.min).all()
            {
                return None;
            }
            Vec3::new(
                (model.min.x + model.max.x) * 0.5,
                model.max.y,
                (model.min.z + model.max.z) * 0.5,
            )
        }
        None => Vec3::ZERO,
    };
    let up = rotation * Vec3::Y;
    let right = rotation * Vec3::X;
    let center = gun.transform_point3(local) + up * (clearance + size.y * 0.5);
    let (r, u) = (right * (size.x * 0.5), up * (size.y * 0.5));
    Some([
        center - r + u,
        center + r + u,
        center - r - u,
        center + r - u,
    ])
}

/// Whether the gun is raised to the eye to sight along it: the gun hand's `grip` within the
/// tuning's `anchored.sight_reach_m` of the `eye`, and the hand's aim `aim_forward` within
/// `anchored.sight_cone_deg` of the `gaze`. A counter above the hand would then sit in the sight
/// picture.
pub(crate) fn sighting(grip: Vec3, aim_forward: Vec3, eye: Vec3, gaze: Vec3) -> bool {
    let (Some(aim), Some(gaze)) = (aim_forward.try_normalize(), gaze.try_normalize()) else {
        return false;
    };
    let tuning = &HAND_ANCHORED.get().anchored;
    grip.distance(eye) <= tuning.sight_reach_m
        && aim.dot(gaze) >= tuning.sight_cone_deg.to_radians().cos()
}

/// The point `back` metres along the forearm from the `wrist`, whose +Z points toward the elbow.
pub(crate) fn forearm_point(wrist: Pose, back: f32) -> Vec3 {
    wrist.position + wrist.orientation * Vec3::new(0.0, 0.0, back)
}

/// The centre of a quad `height` metres tall standing straight up in the world from `point`, its
/// lower edge `clearance` metres above it.
pub(crate) fn above(point: Vec3, clearance: f32, height: f32) -> Vec3 {
    point + WORLD_UP * (clearance + height * 0.5)
}

/// Ease `current` toward `target` with a critically damped exponential of `halflife` seconds over
/// `dt`. `None`, or a jump farther than `snap` metres (a hand change, a teleport), snaps.
pub(crate) fn follow(
    current: Option<Vec3>,
    target: Vec3,
    dt: f32,
    halflife: f32,
    snap: f32,
) -> Vec3 {
    let Some(current) = current.filter(|c| c.is_finite() && c.distance(target) <= snap) else {
        return target;
    };
    current.lerp(target, half_life_factor(dt, halflife))
}

/// The corners (top left, top right, bottom left, bottom right) of a `width` by `height` quad
/// centred on `center`, facing `head`, with its up following the head's up so it rolls with the
/// view. `None` when the head is at the centre.
pub(crate) fn facing_corners(
    center: Vec3,
    head: Vec3,
    head_up: Vec3,
    width: f32,
    height: f32,
) -> Option<[Vec3; 4]> {
    let back = (head - center).try_normalize()?;
    let right = head_up.cross(back).try_normalize()?;
    let up = back.cross(right);
    let (r, u) = (right * (width * 0.5), up * (height * 0.5));
    Some([
        center - r + u,
        center + r + u,
        center - r - u,
        center + r - u,
    ])
}

/// The corners of a `width` by `height` quad centred on `center`, facing `eye` and upright: its top
/// edge stays level in the world, so it reads like a sign held up rather than rolling with the
/// head. Seen from nearly straight above or below, where the world's up leaves no level to keep,
/// its up blends to `head_up` (over the tuning's `anchored.upright_blend`). `None` when the eye is
/// at the centre.
pub(crate) fn upright_corners(
    center: Vec3,
    eye: Vec3,
    head_up: Vec3,
    width: f32,
    height: f32,
) -> Option<[Vec3; 4]> {
    let back = (eye - center).try_normalize()?;
    let (level, vertical) = HAND_ANCHORED.get().anchored.upright_blend;
    let steep = ((back.y.abs() - level) / (vertical - level)).clamp(0.0, 1.0);
    facing_corners(center, eye, WORLD_UP.lerp(head_up, steep), width, height)
}

/// The wrist readout's pose on the inside of `hand`'s wrist: `offset` in the grip frame with +X
/// out of the palm of either hand (OpenXR's grip +X points out of the left palm and into the right
/// one, so X is mirrored for the right hand), facing out of the palm, its text running across the
/// forearm and its top toward the fingers, as read with the palm turned up.
pub(crate) fn inner_wrist_pose(grip: Pose, hand: Hand, offset: Vec3) -> PanelPose {
    PanelPose {
        center: grip.position + grip.orientation * hand.mirror_from_left(offset),
        rotation: (grip.orientation * inner_face(hand)).normalize(),
    }
}

/// The corners of quads stacked top to bottom on `panel`, each as wide and as tall as its entry in
/// `sizes`, centred across the panel, `gap` apart, the stack centred on the panel.
pub(crate) fn stacked_corners(panel: &PanelPose, sizes: &[Vec2], gap: f32) -> Vec<[Vec3; 4]> {
    let total =
        sizes.iter().map(|size| size.y).sum::<f32>() + gap * sizes.len().saturating_sub(1) as f32;
    let up = panel.rotation * Vec3::Y;
    let mut top = total * 0.5;
    sizes
        .iter()
        .map(|&size| {
            let center = panel.center + up * (top - size.y * 0.5);
            top -= size.y + gap;
            PanelPose {
                center,
                rotation: panel.rotation,
            }
            .corners(size.x, size.y)
        })
        .collect()
}

/// What makes the wrist readout show on its own, without a glance.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(crate) struct Attention {
    /// The health fraction, when known.
    pub health: Option<f32>,
    /// Seconds since health last dropped, when it has.
    pub(crate) since_damage_s: Option<f32>,
    /// The heat level (zero without heat).
    pub heat_level: i32,
}

/// Whether the player's state wants the wrist readout shown: low health, recent damage, or heat.
pub(crate) fn wants_attention(state: &Attention, low_health: f32, after_damage_s: f32) -> bool {
    let low = state.health.is_some_and(|h| h <= low_health);
    let hurt = state.since_damage_s.is_some_and(|s| s <= after_damage_s);
    low || hurt || state.heat_level > 0
}

/// `point` moved `pull` metres toward `eye`, never past it.
pub(crate) fn pull_toward(point: Vec3, eye: Vec3, pull: f32) -> Vec3 {
    let to_eye = eye - point;
    let distance = to_eye.length();
    if distance <= f32::EPSILON {
        return point;
    }
    point + to_eye * (pull.max(0.0).min(distance) / distance)
}

/// The opacity of a readout `closed_s` seconds into a `linger_s` fade-out.
pub(crate) fn fade_out(closed_s: f32, linger_s: f32) -> f32 {
    if linger_s <= 0.0 {
        return 0.0;
    }
    (1.0 - closed_s / linger_s).clamp(0.0, 1.0)
}

/// The world's up.
const WORLD_UP: Vec3 = Vec3::Y;

/// The inner-wrist readout's rotation in the grip frame: +X along its text, +Y up its page, +Z out
/// of its face. With the palm turned up toward the face, out of the palm is grip +X for the left
/// hand and -X for the right; the text runs left to right across the forearm and the page's top
/// points toward the fingers (grip -Z).
fn inner_face(hand: Hand) -> Quat {
    let (right, normal) = match hand {
        Hand::Left => (Vec3::NEG_Y, Vec3::X),
        Hand::Right => (Vec3::Y, Vec3::NEG_X),
    };
    Quat::from_mat3(&Mat3::from_cols(right, Vec3::NEG_Z, normal))
}

#[cfg(test)]
mod tests {
    use std::f32::consts::FRAC_PI_2;

    use super::*;

    #[test]
    fn a_gun_raised_along_the_gaze_is_sighted() {
        let eye = Vec3::new(0.0, 1.7, 0.0);
        let gaze = Vec3::NEG_Z;
        let raised = eye + Vec3::new(0.05, -0.08, -0.25);
        assert!(sighting(raised, Vec3::NEG_Z, eye, gaze));
        // Held at the hip, or pointed off to the side, it is not.
        let hip = eye + Vec3::new(0.2, -0.7, -0.3);
        assert!(!sighting(hip, Vec3::NEG_Z, eye, gaze));
        let aside = Vec3::new(1.0, 0.0, -1.0);
        assert!(!sighting(raised, aside, eye, gaze));
        assert!(!sighting(raised, Vec3::ZERO, eye, gaze));
    }

    #[test]
    fn the_ammo_quad_is_fixed_to_the_rendered_gun() {
        let model = ModelBox {
            min: Vec3::new(-0.03, -0.15, -0.8),
            max: Vec3::new(0.03, 0.08, 0.2),
        };
        let size = Vec2::new(0.08, 0.02);
        let local = gun_ammo_corners(Mat4::IDENTITY, Some(model), size, 0.04).unwrap();
        let [tl, tr, bl, br] = local;
        assert!(((tl + br) * 0.5).abs_diff_eq(Vec3::new(0.0, 0.13, -0.3), 1e-6));
        assert!((tr - tl).abs_diff_eq(Vec3::X * size.x, 1e-6));
        assert!((tl - bl).abs_diff_eq(Vec3::Y * size.y, 1e-6));
        for rotation in [
            Quat::from_rotation_z(FRAC_PI_2),
            Quat::from_rotation_x(-FRAC_PI_2),
            Quat::from_euler(glam::EulerRot::YXZ, 0.8, 0.6, -1.2),
        ] {
            let gun = Mat4::from_rotation_translation(rotation, Vec3::new(0.2, 1.3, -0.7));
            let corners = gun_ammo_corners(gun, Some(model), size, 0.04).unwrap();
            for (actual, local) in corners.into_iter().zip(local) {
                assert!(actual.abs_diff_eq(gun.transform_point3(local), 1e-6));
            }
        }
    }

    #[test]
    fn ammo_clearance_and_text_size_stay_in_metres_when_the_gun_is_scaled() {
        let model = ModelBox {
            min: Vec3::splat(-0.1),
            max: Vec3::splat(0.1),
        };
        let gun = Mat4::from_scale(Vec3::splat(0.5));
        let size = Vec2::new(0.08, 0.02);
        let [tl, tr, bl, _] = gun_ammo_corners(gun, Some(model), size, 0.04).unwrap();
        assert!((bl.y - 0.09).abs() < 1e-6);
        assert!(((tr - tl).length() - size.x).abs() < 1e-6);
        assert!(((tl - bl).length() - size.y).abs() < 1e-6);
        let fallback = gun_ammo_corners(gun, None, size, 0.1).unwrap();
        assert!((fallback[2].y - 0.1).abs() < 1e-6);
    }

    #[test]
    fn invalid_ammo_geometry_has_no_quad() {
        let model = ModelBox {
            min: Vec3::splat(-0.1),
            max: Vec3::splat(0.1),
        };
        let size = Vec2::new(0.08, 0.02);
        for gun in [Mat4::ZERO, Mat4::from_translation(Vec3::NAN)] {
            assert_eq!(gun_ammo_corners(gun, Some(model), size, 0.04), None);
        }
        let inverted = ModelBox {
            min: model.max,
            max: model.min,
        };
        assert_eq!(
            gun_ammo_corners(Mat4::IDENTITY, Some(inverted), size, 0.04),
            None
        );
        assert_eq!(
            gun_ammo_corners(Mat4::IDENTITY, Some(model), Vec2::ZERO, 0.04),
            None
        );
    }

    /// The tether readout follows the forearm back from the wrist, and rises straight up however
    /// the forearm is turned.
    #[test]
    fn the_forearm_anchor_sits_above_the_forearm() {
        let wrist = Pose {
            position: Vec3::new(-0.2, 1.2, -0.3),
            orientation: Quat::from_rotation_z(FRAC_PI_2) * Quat::from_rotation_y(FRAC_PI_2),
        };
        let placed = above(forearm_point(wrist, 0.12), 0.06, 0.04);
        let expected = wrist.position + wrist.orientation * Vec3::Z * 0.12 + Vec3::Y * 0.08;
        assert!(placed.abs_diff_eq(expected, 1e-6), "{placed} {expected}");
    }

    /// An upright quad keeps its top edge level while the head rolls and faces the eye, and takes
    /// the head's up when seen from straight above.
    #[test]
    fn upright_corners_stay_level() {
        let center = Vec3::new(0.0, 0.0, -0.5);
        let rolled = Quat::from_rotation_z(0.4) * Vec3::Y;
        let [tl, tr, bl, br] = upright_corners(center, Vec3::ZERO, rolled, 0.1, 0.05).unwrap();
        assert!((tl.y - tr.y).abs() < 1e-6, "the top edge is level");
        assert!(tl.y > bl.y, "top is up");
        let normal = (tr - tl).cross(tl - bl).normalize();
        assert!(normal.abs_diff_eq(Vec3::Z, 1e-5), "{normal}");
        assert!(((tl + br) * 0.5).abs_diff_eq(center, 1e-6));
        let below = Vec3::new(0.0, -0.5, 0.0);
        let [tl, tr, bl, _] = upright_corners(below, Vec3::ZERO, Vec3::NEG_Z, 0.1, 0.05).unwrap();
        assert!(tr.x > tl.x, "right is to the right");
        assert!(tl.z < bl.z, "the top points along the head's up");
        assert_eq!(
            upright_corners(Vec3::ZERO, Vec3::ZERO, Vec3::Y, 1.0, 1.0),
            None
        );
    }

    #[test]
    fn the_follow_eases_and_snaps() {
        let target = Vec3::new(1.0, 0.0, 0.0);
        assert_eq!(follow(None, target, 0.01, 0.05, 0.5), target);
        // One halflife covers half the way.
        let eased = follow(Some(Vec3::ZERO), Vec3::new(0.2, 0.0, 0.0), 0.05, 0.05, 0.5);
        assert!((eased.x - 0.1).abs() < 1e-5, "{eased}");
        // A jump past the snap distance snaps.
        assert_eq!(follow(Some(Vec3::ZERO), target, 0.01, 0.05, 0.5), target);
        assert_eq!(
            follow(Some(Vec3::ZERO), Vec3::X * 0.1, 0.01, 0.0, 0.5),
            Vec3::X * 0.1
        );
    }

    /// Eased in the head's frame, the tether readout keeps its place on a forearm that travels with
    /// the head at a reel's speed. Eased in the world, it trailed the forearm by tens of
    /// centimetres and snapped back every other frame.
    #[test]
    fn easing_against_the_head_rides_a_fast_body() {
        let (dt, halflife, snap) = (1.0 / 78.0, 0.05, 0.5);
        let velocity = Vec3::new(0.0, 23.0, 0.0);
        let offset = Vec3::new(-0.15, -0.05, -0.3);
        let (mut world, mut relative) = (None, None);
        let mut trail = Vec::new();
        for frame in 0..40 {
            let head = velocity * dt * frame as f32;
            let target = head + offset;
            let eased = follow(world, target, dt, halflife, snap);
            world = Some(eased);
            trail.push(eased.distance(target));
            let eased = follow(relative, offset, dt, halflife, snap);
            relative = Some(eased);
            assert!((head + eased).abs_diff_eq(target, 1e-5));
        }
        let worst = trail.iter().copied().fold(0.0_f32, f32::max);
        let snapped = trail.iter().filter(|d| **d < 1e-6).count();
        assert!(worst > 0.2, "{worst}");
        assert!(snapped > 10, "{snapped}");
    }

    /// The quad faces the head and keeps its size.
    #[test]
    fn facing_corners_face_the_head() {
        let center = Vec3::new(0.0, 0.0, -0.5);
        let [tl, tr, bl, br] = facing_corners(center, Vec3::ZERO, Vec3::Y, 0.1, 0.05).unwrap();
        assert!((tr - tl).length() - 0.1 < 1e-5);
        assert!(((tl - bl).length() - 0.05).abs() < 1e-5);
        assert!(tr.x > tl.x, "right is to the right");
        assert!(tl.y > bl.y, "top is up");
        let normal = (tr - tl).cross(tl - bl).normalize();
        assert!(normal.abs_diff_eq(Vec3::Z, 1e-5), "{normal}");
        assert!(((tl + br) * 0.5).abs_diff_eq(center, 1e-6));
        assert_eq!(
            facing_corners(Vec3::ZERO, Vec3::ZERO, Vec3::Y, 1.0, 1.0),
            None
        );
    }

    /// Both hands' readouts face out of the palm, with a proper rotation, and the offset is
    /// mirrored so +X is the palm side of either hand.
    #[test]
    fn the_wrist_readout_faces_out_of_the_palm() {
        let offset = Vec3::new(0.045, 0.0, 0.1);
        let left = inner_wrist_pose(Pose::IDENTITY, Hand::Left, offset);
        let right = inner_wrist_pose(Pose::IDENTITY, Hand::Right, offset);
        assert!(left.normal().abs_diff_eq(Vec3::X, 1e-5));
        assert!(right.normal().abs_diff_eq(Vec3::NEG_X, 1e-5));
        assert!(left.center.abs_diff_eq(offset, 1e-6));
        assert!(right.center.abs_diff_eq(Vec3::new(-0.045, 0.0, 0.1), 1e-6));
        for pose in [left, right] {
            let (x, y) = (pose.rotation * Vec3::X, pose.rotation * Vec3::Y);
            assert!(x.cross(y).abs_diff_eq(pose.normal(), 1e-5));
            // The page's top points toward the fingers.
            assert!(y.abs_diff_eq(Vec3::NEG_Z, 1e-5));
        }
    }

    /// With the left palm turned up in front of the face, the readout faces up and reads left to
    /// right.
    #[test]
    fn the_left_wrist_reads_left_to_right_palm_up() {
        // Palm up: grip +X (out of the left palm) points up, -Z (the fingers) points forward.
        let orientation = Quat::from_mat3(&Mat3::from_cols(Vec3::Y, Vec3::NEG_X, Vec3::Z));
        let grip = Pose {
            position: Vec3::ZERO,
            orientation,
        };
        let pose = inner_wrist_pose(grip, Hand::Left, Vec3::ZERO);
        assert!(
            pose.normal().abs_diff_eq(Vec3::Y, 1e-5),
            "{}",
            pose.normal()
        );
        assert!((pose.rotation * Vec3::X).abs_diff_eq(Vec3::X, 1e-5));
        assert!((pose.rotation * Vec3::Y).abs_diff_eq(Vec3::NEG_Z, 1e-5));
    }

    #[test]
    fn stacked_quads_fill_the_panel_top_down() {
        let panel = PanelPose {
            center: Vec3::ZERO,
            rotation: Quat::IDENTITY,
        };
        let sizes = [
            Vec2::new(0.08, 0.01),
            Vec2::new(0.08, 0.03),
            Vec2::new(0.02, 0.04),
        ];
        let quads = stacked_corners(&panel, &sizes, 0.002);
        assert_eq!(quads.len(), 3);
        let total = 0.084;
        // The first quad's top is the stack's top; the last's bottom is its bottom.
        assert!((quads[0][0].y - total * 0.5).abs() < 1e-6);
        assert!((quads[2][2].y + total * 0.5).abs() < 1e-6);
        // The gap separates them.
        assert!((quads[0][2].y - quads[1][0].y - 0.002).abs() < 1e-6);
        assert!(((quads[0][1] - quads[0][0]).length() - 0.08).abs() < 1e-6);
        // A narrower quad keeps its own width, centred across the panel.
        assert!(((quads[2][1] - quads[2][0]).length() - 0.02).abs() < 1e-6);
        assert!((quads[2][0].x + quads[2][1].x).abs() < 1e-6);
    }

    #[test]
    fn pulling_toward_the_eye_stops_at_it() {
        let point = Vec3::new(0.0, 0.0, -1.0);
        assert!(pull_toward(point, Vec3::ZERO, 0.25).abs_diff_eq(Vec3::new(0.0, 0.0, -0.75), 1e-6));
        assert_eq!(pull_toward(point, Vec3::ZERO, 5.0), Vec3::ZERO);
        assert_eq!(pull_toward(point, Vec3::ZERO, -1.0), point);
        assert_eq!(pull_toward(Vec3::ZERO, Vec3::ZERO, 1.0), Vec3::ZERO);
    }

    #[test]
    fn the_fade_out_runs_over_the_linger() {
        assert_eq!(fade_out(0.0, 0.5), 1.0);
        assert!((fade_out(0.25, 0.5) - 0.5).abs() < 1e-6);
        assert_eq!(fade_out(1.0, 0.5), 0.0);
        assert_eq!(fade_out(0.0, 0.0), 0.0);
    }

    #[test]
    fn attention_follows_health_damage_and_heat() {
        let calm = Attention {
            health: Some(1.0),
            since_damage_s: None,
            heat_level: 0,
        };
        assert!(!wants_attention(&calm, 0.35, 4.0));
        let low = Attention {
            health: Some(0.3),
            ..calm
        };
        assert!(wants_attention(&low, 0.35, 4.0));
        let hurt = Attention {
            since_damage_s: Some(1.0),
            ..calm
        };
        assert!(wants_attention(&hurt, 0.35, 4.0));
        let healed = Attention {
            since_damage_s: Some(5.0),
            ..calm
        };
        assert!(!wants_attention(&healed, 0.35, 4.0));
        let wanted = Attention {
            heat_level: 2,
            ..calm
        };
        assert!(wants_attention(&wanted, 0.35, 4.0));
    }
}
