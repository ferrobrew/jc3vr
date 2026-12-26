use glam::Quat;
use jc3vr_core::game_ptr::GamePtr;

use super::*;

fn tick() -> HingeTick {
    HingeTick {
        held: false,
        lid: false,
        angle_rad: 1.0,
        range_rad: 1.2,
        rate_rad_s: Some(0.0),
        rested_s: 0.0,
        released_at_limit: false,
        dt: 1.0 / 30.0,
    }
}

fn config() -> &'static HingeTuning {
    &DOORS.get().hinge
}

#[test]
fn damping_preserves_vehicle_translation_and_rotation_at_the_door_com() {
    for (linear, angular, at_door) in [
        (Vec3::ZERO, Vec3::ZERO, Vec3::ZERO),
        (
            Vec3::new(12.0, -3.0, 5.0),
            Vec3::ZERO,
            Vec3::new(12.0, -3.0, 5.0),
        ),
        (
            Vec3::ZERO,
            Vec3::new(0.0, 2.0, 0.0),
            Vec3::new(-2.0, 0.0, -6.0),
        ),
        (
            Vec3::new(12.0, -3.0, 5.0),
            Vec3::new(1.0, 2.0, 3.0),
            Vec3::new(4.0, 7.0, 1.0),
        ),
    ] {
        let chassis = state(Vec3::new(10.0, -4.0, 8.0), Velocities { linear, angular });
        let carrier = Velocities {
            linear: at_door,
            angular,
        };
        let door = state(Vec3::new(13.0, -2.0, 7.0), carrier);
        for factor in [0.0, 0.25, 1.0] {
            let result =
                hinge_velocities(&door, &chassis, Swing::Damped(factor), 0.1, 9.81).unwrap();
            assert_velocities(result, carrier);
        }
    }
}

#[test]
fn damping_scales_only_the_relative_swing() {
    let relative = Velocities {
        linear: Vec3::new(2.0, -4.0, 6.0),
        angular: Vec3::new(-2.0, 4.0, 1.0),
    };
    for moving in [false, true] {
        let chassis = state(
            Vec3::new(10.0, -4.0, 8.0),
            if moving {
                Velocities {
                    linear: Vec3::new(12.0, -3.0, 5.0),
                    angular: Vec3::new(1.0, 2.0, 3.0),
                }
            } else {
                Velocities::default()
            },
        );
        let carrier = Velocities {
            linear: if moving {
                Vec3::new(4.0, 7.0, 1.0)
            } else {
                Vec3::ZERO
            },
            angular: chassis.velocities.angular,
        };
        let door = state(
            Vec3::new(13.0, -2.0, 7.0),
            Velocities {
                linear: carrier.linear + relative.linear,
                angular: carrier.angular + relative.angular,
            },
        );
        for factor in [0.0, 0.25, 1.0] {
            let result =
                hinge_velocities(&door, &chassis, Swing::Damped(factor), 0.1, 9.81).unwrap();
            assert_velocities(
                result,
                Velocities {
                    linear: carrier.linear + relative.linear * factor,
                    angular: carrier.angular + relative.angular * factor,
                },
            );
        }
    }
}

#[test]
fn strut_preserves_carrier_motion_and_cancels_world_gravity_when_tilted() {
    for orientation in [
        Quat::IDENTITY,
        Quat::from_rotation_z(std::f32::consts::FRAC_PI_2),
        Quat::from_rotation_x(std::f32::consts::PI),
    ] {
        let mut chassis = state(
            Vec3::new(10.0, -4.0, 8.0),
            Velocities {
                linear: Vec3::new(12.0, -3.0, 5.0),
                angular: Vec3::new(1.0, 2.0, 3.0),
            },
        );
        chassis.pose.orientation = orientation;
        let mut door = state(
            Vec3::new(13.0, -2.0, 7.0),
            Velocities {
                linear: Vec3::new(-10.0, 20.0, 4.0),
                angular: Vec3::new(4.0, -2.0, 8.0),
            },
        );
        door.pose.orientation = orientation * Quat::from_rotation_x(0.8);
        let result = hinge_velocities(&door, &chassis, Swing::Strut, 0.1, 9.81).unwrap();
        assert_velocities(
            result,
            Velocities {
                linear: Vec3::new(4.0, 7.981, 1.0),
                angular: chassis.velocities.angular,
            },
        );
        assert_velocities(
            Velocities {
                linear: result.linear + Vec3::NEG_Y * 9.81 * 0.1,
                ..result
            },
            Velocities {
                linear: Vec3::new(4.0, 7.0, 1.0),
                angular: chassis.velocities.angular,
            },
        );
    }
}

#[test]
fn a_stationary_strut_only_compensates_positive_gravity_and_time() {
    let chassis = state(Vec3::ZERO, Velocities::default());
    let door = state(
        Vec3::new(3.0, 2.0, -1.0),
        Velocities {
            linear: Vec3::ONE,
            angular: Vec3::ONE,
        },
    );
    for (dt, g, lift) in [
        (0.1, 10.0, 1.0),
        (0.0, 10.0, 0.0),
        (-0.1, 10.0, 0.0),
        (0.1, -10.0, 0.0),
    ] {
        assert_velocities(
            hinge_velocities(&door, &chassis, Swing::Strut, dt, g).unwrap(),
            Velocities {
                linear: Vec3::Y * lift,
                angular: Vec3::ZERO,
            },
        );
    }
}

#[test]
fn held_free_and_latching_doors_do_not_request_velocity_writes() {
    let body = state(Vec3::ZERO, Velocities::default());
    for swing in [
        Swing::Held,
        Swing::Free,
        Swing::Latch(LatchCause::Shoved),
        Swing::Latch(LatchCause::Settled),
    ] {
        assert_eq!(hinge_velocities(&body, &body, swing, 0.1, 9.81), None);
    }
}

fn state(centre: Vec3, velocities: Velocities) -> BodyState {
    BodyState {
        pose: BodyPose {
            centre,
            orientation: Quat::IDENTITY,
        },
        velocities,
        mass_kg: Some(10.0),
        inverse_inertia: Vec3::ONE,
    }
}

fn assert_velocities(actual: Velocities, expected: Velocities) {
    assert!(
        actual.linear.abs_diff_eq(expected.linear, 1e-5),
        "{actual:?} != {expected:?}"
    );
    assert!(
        actual.angular.abs_diff_eq(expected.angular, 1e-5),
        "{actual:?} != {expected:?}"
    );
}

#[test]
fn a_held_door_never_latches() {
    let held = HingeTick {
        held: true,
        angle_rad: 0.0,
        rate_rad_s: Some(-10.0),
        rested_s: 10.0,
        ..tick()
    };
    assert_eq!(swing(&held, config()), Swing::Held);
}

#[test]
fn a_rebound_does_not_latch_but_a_shove_does() {
    // The controller's own latch would take a door closing at a tenth of this.
    let rebound = HingeTick {
        angle_rad: 0.01,
        rate_rad_s: Some(-(config().latch_speed_deg_s * 0.5).to_radians()),
        ..tick()
    };
    assert!(matches!(swing(&rebound, config()), Swing::Damped(_)));
    let shove = HingeTick {
        rate_rad_s: Some(-(config().latch_speed_deg_s * 2.0).to_radians()),
        ..rebound
    };
    assert_eq!(swing(&shove, config()), Swing::Latch(LatchCause::Shoved));
    // Fast but well open is just a swing.
    let swinging = HingeTick {
        angle_rad: 0.5,
        ..shove
    };
    assert!(matches!(swing(&swinging, config()), Swing::Damped(_)));
}

#[test]
fn a_door_resting_shut_latches_after_a_while() {
    let resting = HingeTick {
        angle_rad: 0.01,
        rested_s: config().settle_s * 0.5,
        ..tick()
    };
    assert!(matches!(swing(&resting, config()), Swing::Damped(_)));
    let settled = HingeTick {
        rested_s: config().settle_s,
        ..resting
    };
    assert_eq!(swing(&settled, config()), Swing::Latch(LatchCause::Settled));
}

#[test]
fn a_side_door_is_damped() {
    let Swing::Damped(factor) = swing(&tick(), config()) else {
        panic!("a free side door is damped");
    };
    assert!(factor > 0.9 && factor < 1.0, "{factor}");
}

#[test]
fn a_lid_stays_up_above_the_strut_and_falls_below_it() {
    let lid = HingeTick {
        lid: true,
        ..tick()
    };
    assert_eq!(swing(&lid, config()), Swing::Strut);
    let falling = HingeTick {
        rate_rad_s: Some(-1.0),
        ..lid
    };
    assert_eq!(swing(&falling, config()), Swing::Strut);
    let thrown = HingeTick {
        rate_rad_s: Some(2.0),
        ..lid
    };
    assert!(matches!(swing(&thrown, config()), Swing::Damped(_)));
    let low = HingeTick {
        angle_rad: config().strut_fraction * lid.range_rad * 0.5,
        ..lid
    };
    assert_eq!(swing(&low, config()), Swing::Free);
}

#[test]
fn a_known_canopy_in_the_front_left_slot_gets_lid_support() {
    let canopy = table::by_part("fighterjet_door_f").cloned().unwrap();
    let lid = HingeTick {
        lid: is_lid(DoorSlot::FRONT_LEFT, Some(canopy.part_hash)),
        ..tick()
    };
    assert_eq!(swing(&lid, config()), Swing::Strut);
    let side = HingeTick {
        lid: is_lid(DoorSlot::FRONT_LEFT, None),
        ..tick()
    };
    assert!(matches!(swing(&side, config()), Swing::Damped(_)));
}

#[test]
fn canopy_support_does_not_drop_out_at_the_angle_or_rising_threshold() {
    let mut support = CanopySupport::Free;
    let mut canopy = HingeTick {
        lid: true,
        ..tick()
    };
    assert_eq!(support.swing(&canopy, config()), Swing::Strut);
    for (angle, rate) in [(0.35, 0.3), (0.37, -0.03), (0.34, 0.0)] {
        canopy.angle_rad = angle;
        canopy.rate_rad_s = Some(rate);
        assert_eq!(support.swing(&canopy, config()), Swing::Strut);
    }
}

#[test]
fn a_palm_impulse_yields_support_until_closing_has_stopped() {
    let mut support = CanopySupport::Free;
    let mut canopy = HingeTick {
        lid: true,
        ..tick()
    };
    assert_eq!(support.swing(&canopy, config()), Swing::Strut);
    support.yield_for_input(&config().canopy);
    for _ in 0..60 {
        canopy.rate_rad_s = Some(-0.4);
        assert_eq!(support.swing(&canopy, config()), Swing::Free);
    }
    canopy.rate_rad_s = Some(0.0);
    for _ in 0..3 {
        assert_eq!(support.swing(&canopy, config()), Swing::Free);
    }
    canopy.rate_rad_s = Some(-0.1);
    assert_eq!(support.swing(&canopy, config()), Swing::Free);
    canopy.rate_rad_s = None;
    assert_eq!(support.swing(&canopy, config()), Swing::Free);
    canopy.rate_rad_s = Some(0.0);
    for _ in 0..4 {
        assert_eq!(support.swing(&canopy, config()), Swing::Free);
    }
    assert_eq!(support.swing(&canopy, config()), Swing::Strut);
}

#[test]
fn renewed_palm_input_extends_the_minimum_yield_time() {
    let mut support = CanopySupport::Free;
    let canopy = HingeTick {
        lid: true,
        ..tick()
    };
    for _ in 0..30 {
        support.yield_for_input(&config().canopy);
        assert_eq!(support.swing(&canopy, config()), Swing::Free);
    }
    for _ in 0..6 {
        assert_eq!(support.swing(&canopy, config()), Swing::Free);
    }
    assert_eq!(support.swing(&canopy, config()), Swing::Strut);
}

#[test]
fn a_closing_release_or_hold_does_not_lock_the_canopy_open() {
    let mut support = CanopySupport::Free;
    let canopy = HingeTick {
        lid: true,
        rate_rad_s: Some(-0.5),
        ..tick()
    };
    assert_eq!(support.swing(&canopy, config()), Swing::Free);
    let closed = HingeTick {
        angle_rad: 0.01,
        rested_s: config().settle_s,
        ..canopy
    };
    assert_eq!(
        support.swing(&closed, config()),
        Swing::Latch(LatchCause::Settled)
    );
    let held = HingeTick {
        held: true,
        ..canopy
    };
    support = CanopySupport::Supported { pose: None };
    assert_eq!(support.swing(&held, config()), Swing::Held);
    assert_eq!(support, CanopySupport::Free);
    assert_eq!(support.swing(&canopy, config()), Swing::Free);
}

#[test]
fn a_canopy_let_go_at_its_stop_is_held_through_the_rebound() {
    let mut support = CanopySupport::Free;
    let canopy = HingeTick {
        lid: true,
        held: true,
        ..tick()
    };
    assert_eq!(support.swing(&canopy, config()), Swing::Held);
    // Let go at the stop, the stop pushes it back the way it came: that is not a hard closing.
    let released = HingeTick {
        held: false,
        released_at_limit: true,
        rate_rad_s: Some(-0.5),
        ..canopy
    };
    assert_eq!(support.swing(&released, config()), Swing::Strut);
    assert_eq!(support.kind(), SupportKind::Settling);
    let rebound = HingeTick {
        released_at_limit: false,
        ..released
    };
    let ticks = (config().canopy.release_settle_s / rebound.dt).ceil() as usize + 1;
    let mut settling = 0;
    while support.kind() == SupportKind::Settling {
        assert_eq!(support.swing(&rebound, config()), Swing::Strut);
        settling += 1;
        assert!(settling <= ticks, "the settle ends");
    }
    assert!(
        settling + 1 >= ticks - 1,
        "the rebound is held for the settle: {settling}"
    );
    // Settled, it is held where it came to rest, and still yields to a later hard closing.
    assert_eq!(support.kind(), SupportKind::Supported);
    let still = HingeTick {
        rate_rad_s: Some(0.0),
        ..rebound
    };
    assert_eq!(support.swing(&still, config()), Swing::Strut);
    assert_eq!(support.swing(&rebound, config()), Swing::Free);
    assert_eq!(
        support.kind(),
        SupportKind::Yielding(YieldCause::HardClosing)
    );
}

#[test]
fn a_palm_still_moves_a_canopy_settling_at_its_stop() {
    let mut support = CanopySupport::Free;
    let released = HingeTick {
        lid: true,
        released_at_limit: true,
        ..tick()
    };
    assert_eq!(support.swing(&released, config()), Swing::Strut);
    // The settle captures no pose, so nothing pulls the canopy anywhere while it lasts.
    let chassis = state(Vec3::ZERO, Velocities::default());
    let door = state(Vec3::Y, Velocities::default());
    assert_velocities(
        support.correction(&door, &chassis, 0.1, &config().canopy),
        Velocities::default(),
    );
    support.yield_for_input(&config().canopy);
    assert_eq!(support.kind(), SupportKind::Yielding(YieldCause::Palm));
    let pushed = HingeTick {
        released_at_limit: false,
        rate_rad_s: Some(-0.4),
        ..released
    };
    assert_eq!(support.swing(&pushed, config()), Swing::Free);
}

#[test]
fn supported_canopy_yields_to_physical_closing_but_retains_small_drift() {
    let mut support = CanopySupport::Supported { pose: None };
    let canopy = HingeTick {
        lid: true,
        rate_rad_s: Some(-0.02),
        ..tick()
    };
    assert_eq!(support.swing(&canopy, config()), Swing::Strut);
    let closing = HingeTick {
        rate_rad_s: Some(-0.5),
        ..canopy
    };
    assert_eq!(support.swing(&closing, config()), Swing::Free);
    assert!(matches!(support, CanopySupport::Yielding { .. }));
    for _ in 0..30 {
        assert_eq!(support.swing(&closing, config()), Swing::Free);
    }
    let closed = HingeTick {
        angle_rad: 0.01,
        rested_s: config().settle_s,
        ..closing
    };
    assert_eq!(
        support.swing(&closed, config()),
        Swing::Latch(LatchCause::Settled)
    );
}

#[test]
fn canopy_pose_correction_is_carrier_relative_bounded_and_cleared_by_input() {
    let chassis = state(Vec3::ZERO, Velocities::default());
    let mut door = state(Vec3::Y, Velocities::default());
    let mut support = CanopySupport::Supported { pose: None };
    assert_velocities(
        support.correction(&door, &chassis, 0.1, &config().canopy),
        Velocities::default(),
    );
    let mut moved = chassis;
    moved.pose.centre = Vec3::new(100.0, 20.0, -50.0);
    moved.pose.orientation = Quat::from_rotation_z(1.0);
    door.pose.centre = moved.pose.centre + moved.pose.orientation * Vec3::Y;
    door.pose.orientation = moved.pose.orientation;
    assert_velocities(
        support.correction(&door, &moved, 0.1, &config().canopy),
        Velocities::default(),
    );
    door.pose.centre += Vec3::X * 10.0;
    door.pose.orientation *= Quat::from_rotation_x(1.0);
    let correction = support.correction(&door, &moved, 0.1, &config().canopy);
    assert!((correction.linear.length() - config().canopy.restore_mps).abs() < 1e-5);
    assert!((correction.angular.length() - config().canopy.restore_rad_s).abs() < 1e-5);
    assert!(correction.linear.x < 0.0);
    for dt in [0.0, -0.1] {
        assert_velocities(
            support.correction(&door, &moved, dt, &config().canopy),
            Velocities::default(),
        );
    }
    support.yield_for_input(&config().canopy);
    assert_velocities(
        support.correction(&door, &moved, 0.1, &config().canopy),
        Velocities::default(),
    );
}

#[test]
fn canopy_target_bounds_accumulated_closing_drift_while_the_carrier_turns() {
    for hz in [30, 60, 120] {
        let dt = 1.0 / hz as f32;
        let mut chassis = state(Vec3::ZERO, Velocities::default());
        let mut door = state(Vec3::Y, Velocities::default());
        let mut support = CanopySupport::Supported { pose: None };
        support.correction(&door, &chassis, dt, &config().canopy);
        let mut offset = Vec3::ZERO;
        let mut angle = 0.0;
        for step in 0..hz * 20 {
            chassis.pose.centre = Vec3::new(step as f32 * dt * 20.0, 10.0, 0.0);
            chassis.pose.orientation = Quat::from_rotation_y(step as f32 * dt);
            door.pose.centre = chassis.pose.centre + chassis.pose.orientation * (Vec3::Y + offset);
            door.pose.orientation = chassis.pose.orientation * Quat::from_rotation_x(angle);
            let correction = support.correction(&door, &chassis, dt, &config().canopy);
            offset += chassis.pose.orientation.inverse() * correction.linear * dt;
            offset.y -= 0.01 * dt;
            angle += (chassis.pose.orientation.inverse() * correction.angular).x * dt;
            angle -= 0.01 * dt;
        }
        assert!(offset.length() < 0.003, "{hz}: {offset:?}");
        assert!(angle.abs() < 0.003, "{hz}: {angle}");
    }
}

#[test]
fn yielded_support_does_not_reengage_below_its_opening_threshold() {
    let mut support = CanopySupport::Supported { pose: None };
    support.yield_for_input(&config().canopy);
    let low = HingeTick {
        lid: true,
        angle_rad: config().strut_fraction * tick().range_rad * 0.5,
        ..tick()
    };
    for _ in 0..30 {
        assert_eq!(support.swing(&low, config()), Swing::Free);
    }
    assert_eq!(support, CanopySupport::Free);
    assert_eq!(
        support.swing(
            &HingeTick {
                angle_rad: 1.0,
                ..low
            },
            config()
        ),
        Swing::Strut
    );
}

#[test]
fn canopy_restore_uses_the_shortest_rotation_for_both_quaternion_signs() {
    let chassis = state(Vec3::ZERO, Velocities::default());
    for angle in [0.0, 0.1, -0.1, 3.5, -3.5] {
        let mut support = CanopySupport::Supported { pose: None };
        let mut door = state(Vec3::Y, Velocities::default());
        support.correction(&door, &chassis, 0.1, &config().canopy);
        door.pose.orientation = Quat::from_rotation_x(angle);
        let positive = support.correction(&door, &chassis, 0.1, &config().canopy);
        door.pose.orientation = -door.pose.orientation;
        assert_velocities(
            support.correction(&door, &chassis, 0.1, &config().canopy),
            positive,
        );
        let shortest = if angle > std::f32::consts::PI {
            angle - std::f32::consts::TAU
        } else if angle < -std::f32::consts::PI {
            angle + std::f32::consts::TAU
        } else {
            angle
        };
        assert!(
            (positive.angular.x
                + (shortest * config().canopy.restore_per_s).clamp(
                    -config().canopy.restore_rad_s,
                    config().canopy.restore_rad_s
                ))
            .abs()
                < 1e-5
        );
    }
}

#[test]
fn invalid_or_replaced_bodies_discard_the_cached_support_target() {
    let body = state(Vec3::Y, Velocities::default());
    for (door, chassis) in [(None, Some(&body)), (Some(&body), None), (None, None)] {
        let mut support = CanopySupport::Supported {
            pose: Some(body.pose),
        };
        assert_eq!(
            support.velocities(door, chassis, 0.1, 9.81, &config().canopy),
            None
        );
        assert_eq!(support, CanopySupport::Free);
    }
    let original = (GamePtr::new(0x10 as *const _).unwrap(), 10);
    for replacement in [
        None,
        Some((original.0, 11)),
        Some((GamePtr::new(0x20 as *const _).unwrap(), 10)),
    ] {
        let mut support = CanopySupport::Supported {
            pose: Some(body.pose),
        };
        let mut previous = Some(original);
        support.observe_body(&mut previous, Some(original));
        assert!(matches!(support, CanopySupport::Supported { .. }));
        support.observe_body(&mut previous, replacement);
        assert_eq!(support, CanopySupport::Free);
        assert_eq!(previous, replacement);
    }
}

#[test]
fn the_lids_are_the_slots_hinged_across_the_vehicle() {
    assert!(is_lid(DoorSlot::HOOD, None));
    assert!(is_lid(DoorSlot::TRUNK, None));
    assert!(!is_lid(DoorSlot::FRONT_LEFT, None));
    assert!(!is_lid(DoorSlot::REAR_RIGHT, None));
}

#[test]
fn only_a_held_door_near_its_largest_angle_stands_at_it() {
    let config = config();
    let range = 0.5;
    let margin = config.limit_margin_deg.to_radians();
    assert!(at_largest_angle(true, range, range, config));
    assert!(at_largest_angle(true, range - margin * 0.5, range, config));
    assert!(!at_largest_angle(true, range - margin * 2.0, range, config));
    // A door nobody holds stands wherever it is, and a hinge with no travel has no largest angle.
    assert!(!at_largest_angle(false, range, range, config));
    assert!(!at_largest_angle(true, 0.0, 0.0, config));
}
