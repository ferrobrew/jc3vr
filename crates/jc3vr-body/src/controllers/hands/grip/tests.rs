use super::*;

fn pose(position: Vec3, orientation: Quat) -> Pose {
    Pose {
        position,
        orientation,
    }
}

#[test]
fn a_gun_slides_until_its_snap_ends_or_its_slide_turns_it_onto_the_grip() {
    assert!(!sliding(None, None));
    let snap = SnapView {
        start: SnapStart::World(pose(Vec3::ZERO, Quat::IDENTITY)),
        toward_hand: 1.0,
    };
    assert!(
        sliding(Some(snap), None),
        "a snap lasts only while it moves"
    );
    let slide = |aligned| GripSlide {
        anchor: Vec3::ZERO,
        turn: Quat::IDENTITY,
        aligned,
    };
    assert!(sliding(None, Some(slide(0.6))));
    assert!(
        !sliding(None, Some(slide(1.0))),
        "a slide that has ended stays with the gun at rest on its grip"
    );
}

#[test]
fn the_pinned_attach_rides_the_wrist_at_the_bind_offset() {
    let bind_wrist = Mat4::from_rotation_translation(Quat::from_rotation_y(0.4), Vec3::Y);
    let offset = pose(Vec3::new(0.1, 0.0, 0.02), Quat::from_rotation_x(0.3));
    let bind_attach = bind_wrist * offset.to_mat4();
    let grip = relative_pose(bind_wrist, bind_attach).unwrap();
    assert!(grip.position.distance(offset.position) < 1e-5);
    assert!(angle_between(grip.orientation, offset.orientation).to_degrees() < 1e-2);

    let wrist = pose(Vec3::new(3.0, 1.0, -2.0), Quat::from_rotation_z(1.2));
    let attach = pinned_attach(wrist, Vec3::ONE, grip);
    let back = wrist.inverse().compose(attach);
    assert!(back.position.distance(offset.position) < 1e-5);
    assert!(angle_between(back.orientation, offset.orientation).to_degrees() < 1e-2);
}

#[test]
fn a_gun_on_a_body_is_drawn_where_its_body_strays() {
    let held = pose(Vec3::new(0.2, 1.1, -0.3), Quat::from_rotation_y(1.0));
    assert_eq!(seat_on_body(held, Pose::IDENTITY), held);
    // A gun body sagging 2 cm along its own down axis is drawn 2 cm down that axis.
    let sag = pose(Vec3::new(0.0, -0.02, 0.0), Quat::from_rotation_x(-0.05));
    let drawn = seat_on_body(held, sag);
    assert!(drawn.position.abs_diff_eq(
        held.position + held.orientation * Vec3::new(0.0, -0.02, 0.0),
        1e-6
    ));
    assert!(angle_between(drawn.orientation, held.orientation).to_degrees() > 2.0);
}

#[test]
fn the_pin_blends_from_the_animation_by_the_hand_weight() {
    let animated = pose(Vec3::new(0.1, 0.0, 0.0), Quat::from_rotation_y(1.2));
    let pinned = pose(Vec3::new(0.0, 0.05, 0.0), Quat::from_rotation_x(0.4));
    let at = |w| blend_pin(animated, pinned, w);
    assert!(at(0.0).position.distance(animated.position) < 1e-6);
    assert!(angle_between(at(0.0).orientation, animated.orientation).to_degrees() < 1e-2);
    assert!(at(1.0).position.distance(pinned.position) < 1e-6);
    assert!(angle_between(at(1.0).orientation, pinned.orientation).to_degrees() < 1e-2);
    // Part way, the gun is part way between, and the turn grows steadily with the weight.
    let whole = angle_between(animated.orientation, pinned.orientation).to_degrees();
    let mut last = 0.0;
    for step in 1..=10 {
        let w = step as f32 / 10.0;
        let turned = angle_between(animated.orientation, at(w).orientation).to_degrees();
        assert!((turned - whole * w).abs() < 0.1, "{w}: {turned}");
        assert!(turned > last);
        last = turned;
    }
    // Out-of-range and non-finite weights stay within the two poses.
    assert!(at(2.0).position.distance(pinned.position) < 1e-6);
    assert!(at(f32::NAN).position.distance(animated.position) < 1e-6);
}

#[test]
fn a_turned_wrist_carries_the_attach_bone_rigidly() {
    let grip = pose(Vec3::new(0.1, 0.0, 0.0), Quat::from_rotation_x(0.2));
    let wrist = pose(Vec3::ZERO, Quat::from_rotation_y(0.7));
    let a = pinned_attach(wrist, Vec3::ONE, grip);
    let turned = pose(Vec3::ZERO, Quat::from_rotation_x(1.0) * wrist.orientation);
    let c = pinned_attach(turned, Vec3::ONE, grip);
    let in_wrist = |w: Pose, p: Pose| w.inverse().compose(p);
    assert!(
        angle_between(
            in_wrist(wrist, a).orientation,
            in_wrist(turned, c).orientation
        )
        .to_degrees()
            < 1e-2
    );
}

#[test]
fn a_grip_slides_from_where_the_gun_was_to_the_hand() {
    let dock = pose(Vec3::new(0.2, 1.2, -0.1), Quat::from_rotation_z(0.6));
    let offset = pose(Vec3::new(0.0, 0.1, 0.0), Quat::from_rotation_x(0.3));
    let held = pose(Vec3::new(0.4, 1.0, 0.3), Quat::from_rotation_y(1.0));
    let on_dock = dock.compose(offset);
    let at = |t| slide_grip(on_dock, held, t);
    assert!(at(0.0).position.distance(on_dock.position) < 1e-5);
    assert!(angle_between(at(0.0).orientation, on_dock.orientation).to_degrees() < 1e-2);
    assert!(at(1.0).position.distance(held.position) < 1e-5);
    let half = at(0.5).position;
    assert!(half.distance((on_dock.position + held.position) / 2.0) < 1e-5);
    // A bad progress puts the gun in the hand.
    assert!(at(f32::NAN).position.distance(held.position) < 1e-5);
}

#[test]
fn a_scaled_wrist_scales_the_offset() {
    let grip = pose(Vec3::new(0.1, 0.0, 0.0), Quat::IDENTITY);
    let attach = pinned_attach(Pose::IDENTITY, Vec3::splat(2.0), grip);
    assert!(attach.position.distance(Vec3::new(0.2, 0.0, 0.0)) < 1e-6);
}

#[test]
fn hand_attach_bones_map_to_their_hands() {
    assert_eq!(
        hand_attach(SafeBoneIndex::ATTACH_HAND_RIGHT2 as u32),
        Some((Hand::Right, SafeBoneIndex::ATTACH_HAND_RIGHT2))
    );
    assert_eq!(
        hand_attach(SafeBoneIndex::ATTACH_HAND_LEFT as u32),
        Some((Hand::Left, SafeBoneIndex::ATTACH_HAND_LEFT))
    );
    assert_eq!(hand_attach(SafeBoneIndex::RIGHT_HOLSTER as u32), None);
    assert_eq!(
        bone_label(SafeBoneIndex::RIGHT_HOLSTER as u32),
        "RightHolster"
    );
}

fn matrix(p: Pose) -> Mat4 {
    p.to_mat4()
}

/// A rig symmetric across X: the left side's pose and the right's, its mirror.
fn symmetric(left: Pose) -> (Mat4, Mat4) {
    (matrix(left), matrix(mirror_pose(left, 0)))
}

#[test]
fn a_symmetric_rig_mirrors_onto_its_own_right_grip() {
    let (left_wrist, right_wrist) = symmetric(pose(
        Vec3::new(-0.35, 1.2, 0.1),
        Quat::from_euler(glam::EulerRot::XYZ, 0.3, -0.7, 0.2),
    ));
    let offset = pose(Vec3::new(0.08, -0.02, 0.03), Quat::from_rotation_z(0.4));
    let left_attach = left_wrist * matrix(offset);
    let right_attach = matrix(mirror_pose(
        relative_pose(Mat4::IDENTITY, left_attach).unwrap(),
        0,
    ));
    let own = relative_pose(right_wrist, right_attach).unwrap();
    let axis = lateral_axis(left_wrist.w_axis.truncate(), right_wrist.w_axis.truncate());
    assert_eq!(axis, 0);
    let mirrored = mirrored_grip(right_wrist, left_attach, axis).unwrap();
    assert!(mirrored.position.distance(own.position) < 1e-4);
    assert!(angle_between(mirrored.orientation, own.orientation).to_degrees() < 0.05);
    // The automatic choice keeps the right hand's own grip when the two agree.
    assert_eq!(pick_right_grip(own, mirrored), (own, false));
}

/// A rig whose right side is the left side mirrored across X with every local axis flipped:
/// the mirror image turned half round about its own lateral axis. Each side's pose is
/// `(wrist, attach)`, model space.
fn flipped_axes(left_wrist: Pose, left_attach: Pose) -> [(Mat4, Mat4); 2] {
    let flip = |p: Pose| {
        let m = mirror_pose(p, 0);
        pose(
            m.position,
            (m.orientation * Quat::from_rotation_x(std::f32::consts::PI)).normalize(),
        )
    };
    [
        (matrix(left_wrist), matrix(left_attach)),
        (matrix(flip(left_wrist)), matrix(flip(left_attach))),
    ]
}

/// A flipped-axes rig with a grip of the size and turn seen in play.
fn logged_rig() -> [(Mat4, Mat4); 2] {
    let left_wrist = pose(
        Vec3::new(-0.4, 1.3, 0.05),
        Quat::from_euler(glam::EulerRot::YXZ, 0.9, -0.3, 1.4),
    );
    let grip = pose(
        Vec3::new(0.0628, -0.0340, 0.0037),
        Quat::from_axis_angle(Vec3::new(1.0, 1.0, 1.0).normalize(), 120f32.to_radians()),
    );
    flipped_axes(left_wrist, left_wrist.compose(grip))
}

#[test]
fn a_flipped_axes_rig_relates_its_grips_as_the_log_shows() {
    let [(lw, la), (rw, ra)] = logged_rig();
    let left = relative_pose(lw, la).unwrap();
    let right = relative_pose(rw, ra).unwrap();
    // The right grip's offset is the left's negated, and its rotation the same.
    assert!(right.position.distance(-left.position) < 1e-4);
    assert!(angle_between(right.orientation, left.orientation).to_degrees() < 0.05);
}

#[test]
fn the_right_hand_on_a_flipped_axes_rig_takes_the_true_mirror_of_the_left() {
    let [(lw, la), (rw, ra)] = logged_rig();
    let own = relative_pose(rw, ra).unwrap();
    let axis = lateral_axis(lw.w_axis.truncate(), rw.w_axis.truncate());
    assert_eq!(axis, 0);
    let mirrored = mirrored_grip(rw, la, axis).unwrap();
    // The right hand's own grip is turned half round from the mirror, so the automatic choice
    // takes the mirror.
    assert!(angle_between(own.orientation, mirrored.orientation).to_degrees() > 179.0);
    assert_eq!(pick_right_grip(own, mirrored), (mirrored, true));
    // On the right wrist's bind pose, the mirrored grip holds the gun as the left hand's
    // reflected across the body: its forward and up axes, which lie in its symmetry plane, are
    // the left gun's reflected, and its attach point the left one's.
    let reflect = |v: Vec3| Vec3::new(-v.x, v.y, v.z);
    let (_, left_gun, left_at) = la.to_scale_rotation_translation();
    let right_gun = pinned_attach(
        relative_pose(Mat4::IDENTITY, rw).unwrap(),
        Vec3::ONE,
        mirrored,
    );
    for axis in [Vec3::NEG_Z, Vec3::Y, Vec3::new(0.0, 0.6, -0.8)] {
        let want = reflect(left_gun * axis);
        assert!(
            (right_gun.orientation * axis).distance(want) < 1e-4,
            "{axis}"
        );
    }
    assert!(right_gun.position.distance(reflect(left_at)) < 1e-4);
}

#[test]
fn mirroring_twice_gives_the_pose_back() {
    let p = pose(
        Vec3::new(0.1, -0.2, 0.3),
        Quat::from_euler(glam::EulerRot::YXZ, 0.5, 0.2, -1.1),
    );
    for axis in 0..3 {
        let back = mirror_pose(mirror_pose(p, axis), axis);
        assert!(back.position.distance(p.position) < 1e-6);
        assert!(angle_between(back.orientation, p.orientation).to_degrees() < 1e-2);
    }
}

#[test]
fn the_automatic_grip_turns_to_the_mirror_only_for_a_turned_right_grip() {
    let own = pose(Vec3::ZERO, Quat::IDENTITY);
    let near = pose(Vec3::X * 0.01, Quat::from_rotation_y(0.2));
    let flipped = pose(Vec3::ZERO, Quat::from_rotation_x(std::f32::consts::PI));
    assert_eq!(pick_right_grip(own, near), (own, false));
    assert_eq!(pick_right_grip(own, flipped), (flipped, true));
}

#[test]
fn the_lateral_axis_is_the_widest_span() {
    assert_eq!(
        lateral_axis(Vec3::new(-0.3, 1.0, 0.0), Vec3::new(0.3, 1.0, 0.0)),
        0
    );
    assert_eq!(
        lateral_axis(Vec3::new(0.0, 1.0, 0.4), Vec3::new(0.0, 1.1, -0.4)),
        2
    );
}
