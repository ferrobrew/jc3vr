use glam::Quat;

use super::*;
use crate::controllers::hands::late::bones::ArmJoints;

fn pose(x: f32, yaw: f32) -> Pose {
    Pose {
        position: Vec3::new(x, 1.0, 0.0),
        orientation: Quat::from_rotation_y(yaw),
    }
}

#[test]
fn a_wingsuit_target_is_not_corrected_toward_the_controller() {
    let mut f = frame(pose(0.2, 0.3), pose(0.0, 0.0), pose(0.1, 0.1), 1.0);
    f.ticks.current[Hand::Right.index()].as_mut().unwrap().owner = ik::TargetOwner::Wingsuit;
    assert!(f.hand_delta(Hand::Right, 1.0).is_none());
    assert_eq!(f.drawn(Hand::Right, 1.0).unwrap().wrist, pose(0.1, 0.1));
    assert_eq!(f.reference(Hand::Right, 0.0), Some(pose(0.1, 0.1)));
}

#[test]
fn explicit_wingsuit_target_preserves_its_owner_frame_and_weight() {
    let mut f = frame(pose(0.3, 0.8), pose(0.0, 0.0), pose(0.1, 0.1), 0.6);
    f.ticks.current[1].as_mut().unwrap().owner = ik::TargetOwner::Wingsuit;
    assert_eq!(f.arm_target(Hand::Right, 1.0), Some((pose(0.1, 0.1), 0.6)));
    assert_eq!(f.arm_target(Hand::Right, 0.0), Some((pose(0.1, 0.1), 0.6)));
}

#[test]
fn explicit_controller_target_does_not_inherit_a_forearm_cap_or_solve_miss() {
    let f = with_miss(
        frame(pose(0.2, 0.3), pose(0.0, 0.0), pose(0.1, 0.1), 1.0),
        Vec3::new(0.0, 0.25, 0.0),
    );
    assert_eq!(f.arm_target(Hand::Right, 1.0), Some((pose(0.2, 0.3), 1.0)));
}

fn frame(now: Pose, previous_tick: Pose, current_tick: Pose, weight: f32) -> LateFrame {
    let still = PosePair {
        previous: now,
        current: now,
        transport: None,
    };
    let target = |wrist| {
        Some(ik::TickTarget {
            wrist,
            weight,
            owner: ik::TargetOwner::Controller,
        })
    };
    LateFrame {
        hands: [
            None,
            Some(RenderHand {
                wrist: still,
                grip: still,
                aim: still,
            }),
        ],
        shoulders: [None; 2],
        ticks: ik::TickRecords {
            previous: [None, target(previous_tick)],
            current: [None, target(current_tick)],
        },
        transport: None,
        solved: Solved::default(),
        reach: HANDS.get().reach,
    }
}

/// `f` with the right wrist solved `miss` short of its targets on both ticks.
fn with_miss(mut f: LateFrame, miss: Vec3) -> LateFrame {
    let joints = Some(ArmJoints {
        elbow: Vec3::ZERO,
        wrist: Vec3::X,
        miss: Some(miss),
    });
    f.solved.previous[Hand::Right.index()] = joints;
    f.solved.current[Hand::Right.index()] = joints;
    f
}

#[test]
fn character_transport_requires_the_current_local_ik_identity() {
    // Pointers to no object, which nothing here dereferences.
    let at = |address: usize| GamePtr::new(address as *const Character);
    assert!(!matches_local_character(None, None));
    assert!(!matches_local_character(None, at(17)));
    assert!(!matches_local_character(at(17), None));
    assert!(!matches_local_character(at(17), at(23)));
    assert!(matches_local_character(at(17), at(17)));
}

#[test]
fn a_turning_platform_uses_the_same_parent_frame_for_the_reference_and_correction() {
    let parent = [
        Mat4::IDENTITY,
        Mat4::from_rotation_translation(Quat::from_rotation_y(0.8), Vec3::X * 3.0),
    ];
    let local = Pose {
        position: Vec3::new(0.4, 1.0, -0.5),
        orientation: Quat::IDENTITY,
    };
    let from_matrix = |matrix: Mat4| {
        let (_, orientation, position) = matrix.to_scale_rotation_translation();
        Pose {
            position,
            orientation,
        }
    };
    let ticks = [
        from_matrix(parent[0] * pose_matrix(local)),
        from_matrix(parent[1] * pose_matrix(local)),
    ];
    let pair = PosePair {
        previous: ticks[0],
        current: ticks[1],
        transport: Some(parent),
    };
    let mut f = frame(ticks[1], ticks[0], ticks[1], 1.0);
    f.transport = Some(parent);
    f.hands[Hand::Right.index()] = Some(RenderHand {
        wrist: pair,
        grip: pair,
        aim: pair,
    });
    for t in [0.0, 0.25, 0.5, 1.0] {
        let expected = lerp_transform(parent[0], parent[1], t) * pose_matrix(local);
        let reference = f.reference(Hand::Right, t).unwrap();
        assert!(pose_matrix(reference).abs_diff_eq(expected, 1e-5));
        let delta = f.hand_delta(Hand::Right, t).unwrap();
        assert!(pose_matrix(delta).abs_diff_eq(Mat4::IDENTITY, 1e-5));
        assert!(pose_matrix(f.drawn(Hand::Right, t).unwrap().grip).abs_diff_eq(expected, 1e-5));
    }
}

#[test]
fn a_short_solve_detaches_the_hand_beyond_the_threshold() {
    let p = pose(0.3, 0.0);
    let f = with_miss(frame(p, p, p, 1.0), Vec3::new(0.05, 0.0, 0.0));
    let d = f.hand_delta(Hand::Right, 0.5).unwrap();
    assert!((d.position.x - 0.04).abs() < 1e-5);
    let status = f.hand_status(Hand::Right, 0.5);
    assert!((status.solve_miss_m.unwrap() - 0.05).abs() < 1e-5);
    assert!((status.detach_m.unwrap() - 0.04).abs() < 1e-5);
}

#[test]
fn the_drawn_hand_is_the_controller_s_when_the_arm_reaches_it() {
    let f = frame(pose(0.5, 0.2), pose(0.3, 0.0), pose(0.4, 0.1), 1.0);
    let drawn = f.drawn(Hand::Right, 0.5).unwrap();
    let now = pose(0.5, 0.2);
    assert!(drawn.wrist.position.abs_diff_eq(now.position, 1e-5));
    assert!(drawn.wrist.orientation.angle_between(now.orientation) < 1e-4);
    assert!(drawn.grip.position.abs_diff_eq(now.position, 1e-5));
    assert!(f.drawn(Hand::Left, 0.5).is_none());
}

#[test]
fn the_drawn_hand_falls_short_where_the_arm_does_and_carries_its_grip() {
    let p = pose(0.3, 0.0);
    let mut f = with_miss(frame(p, p, p, 1.0), Vec3::new(0.05, 0.0, 0.0));
    let grip = Pose {
        position: p.position + Vec3::new(0.0, 0.0, -0.05),
        ..p
    };
    let pair = PosePair {
        previous: grip,
        current: grip,
        transport: None,
    };
    f.hands[Hand::Right.index()].as_mut().unwrap().grip = pair;
    let drawn = f.drawn(Hand::Right, 0.5).unwrap();
    // The detach covers all but its threshold of the miss.
    assert!((drawn.wrist.position.x - 0.29).abs() < 1e-5);
    assert!(
        (drawn.grip.position - drawn.wrist.position).abs_diff_eq(Vec3::new(0.0, 0.0, -0.05), 1e-5)
    );
}

#[test]
fn a_controller_past_the_stretched_forearm_keeps_the_hand_and_its_gun_on_the_arm() {
    // The tick solved the right wrist at its target, a forearm's length out from the elbow;
    // the controller has since gone 40 cm further along the arm.
    let target = pose(0.6, 0.0);
    let mut f = frame(pose(1.0, 0.0), target, target, 1.0);
    f.transport = Some([Mat4::IDENTITY; 2]);
    let joints = Some(ArmJoints {
        elbow: Vec3::new(0.36, 1.0, 0.0),
        wrist: target.position,
        miss: Some(Vec3::ZERO),
    });
    f.solved.previous[Hand::Right.index()] = joints;
    f.solved.current[Hand::Right.index()] = joints;
    let reach = 0.24 * f.reach.max_forearm_stretch;
    let d = f.hand_delta(Hand::Right, 0.5).unwrap();
    assert!((d.position.x - (reach - 0.24)).abs() < 1e-5);
    let drawn = f.drawn(Hand::Right, 0.5).unwrap();
    assert!((drawn.wrist.position.x - (0.36 + reach)).abs() < 1e-5);
    // Within the stretch, the hand still goes all the way to the controller.
    f.hands[Hand::Right.index()] = frame(pose(0.65, 0.0), target, target, 1.0).hands[1];
    let near = f.drawn(Hand::Right, 0.5).unwrap();
    assert!((near.wrist.position.x - 0.65).abs() < 1e-5);
}

#[test]
fn the_detach_is_capped_and_adds_to_the_motion_since_the_tick() {
    let f = with_miss(
        frame(pose(0.5, 0.0), pose(0.4, 0.0), pose(0.4, 0.0), 1.0),
        Vec3::new(0.0, 0.0, -0.5),
    );
    let d = f.hand_delta(Hand::Right, 0.5).unwrap();
    assert!((d.position.x - 0.1).abs() < 1e-5);
    assert!((d.position.z + 0.1).abs() < 1e-5);
}

#[test]
fn a_miss_within_the_threshold_keeps_the_hand_on_the_arm() {
    let p = pose(0.3, 0.0);
    let threshold = HANDS.get().reach.detach_threshold_m;
    let f = with_miss(frame(p, p, p, 1.0), Vec3::new(threshold * 0.5, 0.0, 0.0));
    let d = f.hand_delta(Hand::Right, 0.5).unwrap();
    assert!(d.position.length() < 1e-5);
}

#[test]
fn a_hand_at_its_tick_target_needs_no_correction() {
    let p = pose(0.3, 0.2);
    let d = frame(p, p, p, 1.0).hand_delta(Hand::Right, 0.4).unwrap();
    assert!(d.position.length() < 1e-5);
    assert!(frame(p, p, p, 1.0).hand_delta(Hand::Left, 0.4).is_none());
}

#[test]
fn the_correction_covers_the_motion_since_the_interpolated_ticks() {
    let f = frame(pose(0.5, 0.0), pose(0.3, 0.0), pose(0.4, 0.0), 1.0);
    let d = f.hand_delta(Hand::Right, 0.5).unwrap();
    assert!((d.position.x - 0.15).abs() < 1e-5);
    let half = frame(pose(0.5, 0.0), pose(0.3, 0.0), pose(0.4, 0.0), 0.5)
        .hand_delta(Hand::Right, 0.5)
        .unwrap();
    assert!((half.position.x - 0.075).abs() < 1e-5);
}

#[test]
fn status_reports_physical_metrics_and_applied_reason() {
    let reference = Pose {
        position: Vec3::new(1000.0, 200.0, -300.0),
        orientation: Quat::IDENTITY,
    };
    let now = Pose {
        orientation: -Quat::from_rotation_y(0.4),
        ..reference
    };
    let f = frame(now, reference, reference, 0.5);
    let status = f.hand_status(Hand::Right, 0.5);
    assert_eq!(status.reason, LateReason::Applied);
    assert_eq!(status.physical_displacement_m, Some(0.0));
    assert!((status.relative_rotation_deg.unwrap() - 22.9183).abs() < 1e-3);
    assert_eq!(status.latest_wrist_position, Some(reference.position));
    assert_eq!(status.reference_wrist_position, Some(reference.position));
}

#[test]
fn status_reasons_keep_the_guard_independent_of_weight() {
    let excessive = frame(pose(5.0, 0.0), pose(0.3, 0.0), pose(0.3, 0.0), 0.01);
    assert_eq!(
        excessive.hand_status(Hand::Right, 1.0).reason,
        LateReason::ExcessTranslation
    );
    let excessive_turn = frame(
        pose(0.3, std::f32::consts::PI),
        pose(0.3, 0.0),
        pose(0.3, 0.0),
        0.01,
    );
    assert_eq!(
        excessive_turn.hand_status(Hand::Right, 1.0).reason,
        LateReason::CappedRotation
    );
    assert!(excessive_turn.hand_delta(Hand::Right, 1.0).is_some());
    assert_eq!(
        frame(pose(0.3, 0.0), pose(0.3, 0.0), pose(0.3, 0.0), f32::NAN)
            .hand_status(Hand::Right, 1.0)
            .reason,
        LateReason::InvalidPoseOrWeight
    );
}

#[test]
fn status_reports_missing_inputs() {
    assert_eq!(
        frame(pose(0.3, 0.0), pose(0.3, 0.0), pose(0.3, 0.0), 1.0)
            .hand_status(Hand::Left, 1.0)
            .reason,
        LateReason::NoTrackedRenderHand
    );
    let mut no_target = frame(pose(0.3, 0.0), pose(0.3, 0.0), pose(0.3, 0.0), 1.0);
    no_target.ticks.current[Hand::Right.index()] = None;
    assert_eq!(
        no_target.hand_status(Hand::Right, 1.0).reason,
        LateReason::NoSimTarget
    );
}

#[test]
fn invalid_or_discontinuous_motion_is_not_corrected() {
    let translated = frame(pose(5.0, 0.0), pose(0.3, 0.0), pose(0.3, 0.0), 1.0);
    assert!(translated.hand_delta(Hand::Right, 1.0).is_none());
}

/// The render-time hand lands at the eye midpoint the camera renders from plus the
/// controller's offset from the cockpit head, on both sides of the pair, and rides the camera
/// rigidly across the interpolation: the player sees it where their hand is.
#[test]
fn a_render_hand_lands_at_the_rendered_eyes_plus_the_controller_offset() {
    let cockpit_head = Pose {
        position: Vec3::new(0.05, 1.7, -0.1),
        orientation: Quat::from_rotation_x(-0.2),
    };
    let bodies = [Quat::from_rotation_y(0.4), Quat::from_rotation_y(0.5)];
    let heads = bodies.map(|body| headpose::HeadPose {
        position: Vec3::new(10.0, 2.0, -3.0),
        orientation: body * cockpit_head.orientation,
    });
    // The camera hangs the eyes ahead of and above the published head on each side.
    let eyes = [0, 1].map(|i| heads[i].position + bodies[i] * Vec3::new(0.03, 0.06, -0.1));
    let views = render_views(heads, eyes, cockpit_head, 1.0);
    let controller = Pose {
        position: cockpit_head.position + Vec3::new(0.2, -0.4, -0.35),
        orientation: Quat::IDENTITY,
    };
    for i in 0..2 {
        let world = views[i].cockpit.pose_to_world(controller);
        let expected = eyes[i] + bodies[i] * (controller.position - cockpit_head.position);
        assert!(world.position.distance(expected) < 1e-5, "side {i}");
        assert!(
            views[i]
                .cockpit
                .point_to_world(cockpit_head.position)
                .distance(eyes[i])
                < 1e-5
        );
    }
    let pair = PosePair {
        previous: views[0].cockpit.pose_to_world(controller),
        current: views[1].cockpit.pose_to_world(controller),
        transport: Some([views[0].transport, views[1].transport]),
    };
    let camera = lerp_transform(views[0].transport, views[1].transport, 0.5);
    let local = camera.inverse() * pose_matrix(pair.at(0.5));
    let expected = views[1].transport.inverse() * pose_matrix(pair.current);
    assert!(local.abs_diff_eq(expected, 1e-4));
}
