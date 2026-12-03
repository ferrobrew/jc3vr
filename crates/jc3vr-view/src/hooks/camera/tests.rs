use super::*;
use crate::headpose::xr::CockpitPose;

#[test]
fn scene_near_clip_marks_projection_dirty_and_preserves_other_flags() {
    for initial in [Camera::DEFAULT_NEAR_PLANE, 0.005, f32::NAN] {
        let mut near = initial;
        let mut state = CameraState::m_ComputeView | CameraState::m_UseOffCenter;
        set_scene_near_clip(&mut near, &mut state);
        assert_eq!(near, SCENE_NEAR_CLIP_M);
        assert_eq!(
            state,
            CameraState::m_ComputeView
                | CameraState::m_UseOffCenter
                | CameraState::m_DirtyProjection
        );
    }
}

#[test]
fn scene_near_clip_does_not_dirty_an_unchanged_projection() {
    for initial in [CameraState::empty(), CameraState::m_DirtyProjection] {
        let mut near = SCENE_NEAR_CLIP_M;
        let mut state = initial;
        set_scene_near_clip(&mut near, &mut state);
        assert_eq!(near, SCENE_NEAR_CLIP_M);
        assert_eq!(state, initial);
    }
}

#[test]
fn scene_planes_use_shared_near_before_camera_publication() {
    assert!(main_camera_planes().is_none());
    let far = 40_000.0;
    assert_eq!(main_camera_planes_or(far), (SCENE_NEAR_CLIP_M, far));
}

/// The identity cockpit pose (looking straight ahead at the recenter neutral, no room-scale
/// translation) reproduces the engine base transform exactly, so the relative composition adds
/// nothing on its own.
#[test]
fn identity_cockpit_reproduces_base() {
    let base = glam::Mat4::from_rotation_translation(
        glam::Quat::from_rotation_y(0.7),
        glam::Vec3::new(3.0, 1.0, -4.0),
    );
    let cockpit = CockpitPose {
        position: glam::Vec3::ZERO,
        orientation: glam::Quat::IDENTITY,
    };
    let composed = compose_relative(base, &cockpit, 1.0);
    assert!((composed - base).abs_diff_eq(glam::Mat4::ZERO, 1e-5));
}

/// The cockpit orientation rotates relative to the base orientation, and the room-scale head
/// translation is applied in the base frame (a 90° base yaw carries the cockpit's forward lean
/// into the base's facing).
#[test]
fn cockpit_delta_composes_in_base_frame() {
    let base_rotation = glam::Quat::from_rotation_y(std::f32::consts::FRAC_PI_2);
    let base = glam::Mat4::from_rotation_translation(base_rotation, glam::Vec3::ZERO);
    let cockpit = CockpitPose {
        position: glam::Vec3::new(0.0, 0.0, -1.0),
        orientation: glam::Quat::from_rotation_x(0.3),
    };
    let composed = compose_relative(base, &cockpit, 1.0);
    let (_, orientation, position) = composed.to_scale_rotation_translation();
    // +Y yaw of 90° maps the cockpit's forward -Z to -X.
    assert!((position - glam::Vec3::new(-1.0, 0.0, 0.0)).length() < 1e-5);
    assert!(orientation.abs_diff_eq(base_rotation * cockpit.orientation, 1e-5));
}

/// The world scale multiplies only the room-scale translation, not the orientation.
#[test]
fn world_scale_scales_translation_only() {
    let base = glam::Mat4::IDENTITY;
    let cockpit = CockpitPose {
        position: glam::Vec3::new(0.0, 0.0, -0.5),
        orientation: glam::Quat::IDENTITY,
    };
    let composed = compose_relative(base, &cockpit, 2.0);
    let (_, orientation, position) = composed.to_scale_rotation_translation();
    assert!((position - glam::Vec3::new(0.0, 0.0, -1.0)).length() < 1e-6);
    assert!(orientation.abs_diff_eq(glam::Quat::IDENTITY, 1e-6));
}

/// A rig shaped like a standing character: the neck a little below and behind the head anchor,
/// the eyes forward of and above the neck.
fn standing_rig() -> EyeRig {
    EyeRig {
        neck_delta: glam::Vec3::new(0.0, -0.08, 0.02),
        arm: glam::Vec3::new(0.0, 0.12, -0.1),
        view_turn: glam::Quat::IDENTITY,
    }
}

fn pose(position: glam::Vec3, orientation: glam::Quat) -> HeadPose {
    HeadPose {
        position,
        orientation,
    }
}

/// Under the VR source, looking down must not move the eye point: the tracked translation already
/// carries the player's neck pivot, so the orientation alone contributes nothing.
#[test]
fn tracked_pitch_does_not_move_the_eye() {
    let body = glam::Quat::from_rotation_y(0.9);
    let rig = standing_rig();
    let position = glam::Vec3::new(5.0, 1.7, -2.0);
    let level = eye_position(&pose(position, body), body, &rig, NeckModel::Tracked);
    for pitch in [
        -std::f32::consts::FRAC_PI_4,
        -std::f32::consts::FRAC_PI_2,
        0.6,
    ] {
        let pitched = eye_position(
            &pose(position, body * glam::Quat::from_rotation_x(pitch)),
            body,
            &rig,
            NeckModel::Tracked,
        );
        assert!(
            pitched.distance(level) < 1e-6,
            "a pitch of {pitch} rad moved the tracked eye by {:?}",
            pitched - level
        );
    }
}

/// Under the VR source the eye point follows the tracked translation one to one: a pose that
/// dropped and moved forward (as a real head does when looking down) moves the eye by exactly
/// that much and no further.
#[test]
fn tracked_eye_follows_the_pose_translation_exactly() {
    let body = glam::Quat::from_rotation_y(-0.4);
    let rig = standing_rig();
    let rest = glam::Vec3::new(1.0, 1.7, 3.0);
    let tracked_delta = body * glam::Vec3::new(0.0, -0.06, -0.08);
    let looking_down = body * glam::Quat::from_rotation_x(-std::f32::consts::FRAC_PI_4);
    let neutral_eye = eye_position(&pose(rest, body), body, &rig, NeckModel::Tracked);
    let down_eye = eye_position(
        &pose(rest + tracked_delta, looking_down),
        body,
        &rig,
        NeckModel::Tracked,
    );
    assert!((down_eye - neutral_eye - tracked_delta).length() < 1e-6);
}

/// The tracked arm is the rest-pose anchor-to-eyes offset carried by the body frame, so it turns
/// with the character's facing.
#[test]
fn tracked_arm_rides_the_body_frame() {
    let body = glam::Quat::from_rotation_y(std::f32::consts::FRAC_PI_2);
    let rig = standing_rig();
    let eye = eye_position(
        &pose(glam::Vec3::ZERO, glam::Quat::IDENTITY),
        body,
        &rig,
        NeckModel::Tracked,
    );
    assert!((eye - (rig.neck_delta + body * rig.arm)).length() < 1e-6);
}

/// A body turned under the view leaves the tracked arm where the view has it: the headset's
/// translation already carries the player's eyes round with a torso turn.
#[test]
fn tracked_arm_stays_in_the_view_frame_when_the_body_turns_under_it() {
    let view = glam::Quat::from_rotation_y(0.3);
    let body = glam::Quat::from_rotation_y(1.4);
    let rig = EyeRig {
        view_turn: body.inverse() * view,
        ..standing_rig()
    };
    let eye = eye_position(
        &pose(glam::Vec3::ZERO, glam::Quat::IDENTITY),
        body,
        &rig,
        NeckModel::Tracked,
    );
    assert!((eye - (rig.neck_delta + view * rig.arm)).length() < 1e-5);
}

/// The flatscreen sim keeps its synthetic neck: pitching the head down swings the eyes forward
/// and down about the neck, which its anchor-only position cannot otherwise express.
#[test]
fn synthetic_pitch_swings_the_eye_about_the_neck() {
    let rig = standing_rig();
    let position = glam::Vec3::new(0.0, 1.7, 0.0);
    let level = eye_position(
        &pose(position, glam::Quat::IDENTITY),
        glam::Quat::IDENTITY,
        &rig,
        NeckModel::Synthetic,
    );
    let down = eye_position(
        &pose(
            position,
            glam::Quat::from_rotation_x(-std::f32::consts::FRAC_PI_4),
        ),
        glam::Quat::IDENTITY,
        &rig,
        NeckModel::Synthetic,
    );
    assert!(down.y < level.y, "the eye drops when looking down");
    let neck = position + rig.neck_delta;
    assert!(
        (down.distance(neck) - level.distance(neck)).abs() < 1e-6,
        "the eye stays on the arm's sphere about the neck"
    );
}

#[test]
fn probe_pose_is_held_only_in_gameplay_during_a_visual_full_camera_freeze() {
    assert!(holds_probe_pose(true, true, FreezeMode::FullCamera));
    assert!(!holds_probe_pose(false, true, FreezeMode::FullCamera));
    assert!(!holds_probe_pose(true, false, FreezeMode::FullCamera));
    assert!(!holds_probe_pose(true, true, FreezeMode::Off));
    assert!(!holds_probe_pose(true, true, FreezeMode::CockpitPose));
}

#[test]
fn probe_world_is_the_frozen_pose_rotation_and_translation() {
    let pose = pose_control::PoseValues {
        position: glam::Vec3::new(1.0, 2.0, 3.0),
        yaw_deg: 70.0,
        pitch_deg: -12.0,
        roll_deg: 7.5,
    };
    let world = glam::Mat4::from(probe_world(pose));
    let (scale, rotation, translation) = world.to_scale_rotation_translation();
    assert!((scale - glam::Vec3::ONE).length() < 1e-6);
    assert!((translation - pose.position).length() < 1e-6);
    let expected = glam::Quat::from_euler(
        pose_control::EULER,
        pose.yaw_deg.to_radians(),
        pose.pitch_deg.to_radians(),
        pose.roll_deg.to_radians(),
    );
    assert!(rotation.dot(expected).abs() > 1.0 - 1e-6);
}
