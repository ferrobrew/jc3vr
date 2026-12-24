use jc3vr_body::controllers::facts::climb::BodyIdentity;
use jc3vr_input::motion::{ReleaseShape, shaped_release};

use super::*;
use crate::controllers::physical_hands::climb::solve::is_ledge;

fn grip(hand: Hand, body: u32, height: f32) -> Grip {
    Grip {
        hand,
        hold: Hold {
            point: Vec3::Y * height,
            normal: Vec3::Y,
            body,
            moving: true,
            identity: BodyIdentity {
                world: 3,
                bodies: 4,
                owner: body as usize,
                instance: body as usize,
                ..Default::default()
            },
        },
        ledge: true,
        body: Vec3::ZERO,
        palm: Vec3::ZERO,
        pin: (Vec3::ZERO, Quat::IDENTITY),
        frame: Some(Affine3A::IDENTITY),
        rig_epoch: 0,
        missing_steps: 0,
    }
}

fn context() -> Context {
    Context {
        character: 1,
        proxy: 2,
        world: 3,
        bodies: 4,
        epoch: 5,
    }
}

fn tuning() -> MantleTuning {
    MantleTuning {
        start_m: 0.4,
        clearance_m: 0.2,
        forward_m: 0.5,
        speed_mps: 2.0,
        min_speed_mps: 0.1,
        min_climb_m: 0.2,
        land_past_m: 0.3,
        land_speed_mps: 1.0,
        arrived_m: 0.05,
        over_below_clearance_share: 0.5,
        landed_below_m: 0.15,
        pull_start_m: 0.6,
        jump_start_m: 0.7,
        stall_steps: 9,
        pull_m: 0.12,
        step_s: 1.0 / 30.0,
    }
}

fn push_off() -> PushOffTuning {
    PushOffTuning {
        enabled: true,
        out_mps: 4.0,
        up_mps: 3.0,
        min_face_level: 0.5,
    }
}

fn tick(tuning: &MantleTuning, feet: Vec3) -> MantleTick<'_> {
    MantleTick {
        feet,
        supported: false,
        stands: false,
        tuning,
        push_off: push_off(),
        ground: &|_| true,
        max_steps: CLIMB.get().climb.max_mantle_steps,
        max_carry_speed_mps: 50.0,
        context: Some(context()),
    }
}

fn frame(transform: Affine3A) -> BodyFrame {
    BodyFrame {
        transform,
        is_static: false,
        is_keyframed: false,
        mass_kg: Some(100.0),
        centre: Vec3::ZERO,
        linear: Vec3::ZERO,
        angular: Vec3::ZERO,
    }
}

fn captured() -> (State, Grip, Grip) {
    let mut state = State::new();
    let a = grip(Hand::Left, 10, 1.0);
    let b = grip(Hand::Right, 20, 2.0);
    state.grips = [Some(a), None];
    state.smoothed = Vec3::Y;
    assert!(matches!(
        state.step_mantle(tick(&tuning(), Vec3::new(0.0, 0.8, 1.0)), |hold| {
            assert_eq!(hold, a.hold);
            (true, Some(frame(Affine3A::IDENTITY)))
        }),
        MantleStep::Move(_)
    ));
    assert_eq!(state.status.mantles, 1);
    assert_eq!(state.mantle_frame.unwrap().owner, a.hold);
    (state, a, b)
}

/// Only a hold taken after the line took the player is caught off it, and only until the line is gone.
#[test]
fn a_hold_taken_on_the_line_is_caught_off_it() {
    let mut line = Line::new();
    assert!(!line.step(false));
    assert!(!line.note_grip() && !line.caught, "no line to catch from");
    assert!(line.step(true), "the line takes the player once");
    assert!(!line.step(true));
    assert!(!line.caught);
    assert!(line.note_grip() && line.caught);
    assert!(!line.step(true) && line.caught);
    assert!(!line.step(false) && !line.caught);
    assert!(line.step(true) && !line.caught, "a later line is a new one");
}

/// A catch by the left hand, with the body at the origin and the palm there in the rig.
fn caught() -> State {
    let mut state = State::new();
    let mut held = grip(Hand::Left, 1, 0.0);
    held.frame = None;
    state.grips[0] = Some(held);
    state.palms[0] = Some(Vec3::ZERO);
    state.note_catch();
    state
}

/// Where the climb would have the body: where the grip holds it, against the hand's motion in the rig.
fn wanted(state: &State) -> Vec3 {
    let grip = state.grips[0].unwrap();
    grip.body + grip.palm - state.palms[0].unwrap()
}

/// Settle over `ticks`, with the rig `rose` off the body and the hand `pulled` at each, and the body
/// going where it is wanted as far as `allowed` lets it.
fn settle(
    state: &mut State,
    ticks: u32,
    motion: impl Fn(f32) -> (Vec3, Vec3),
    allowed: impl Fn(Vec3) -> Vec3,
) -> Vec3 {
    let tuning = CLIMB.get().climb;
    let slack = Vec3::new(0.01, 0.0, 0.02);
    let mut body = Vec3::ZERO;
    for tick in 0..ticks {
        let (rose, pulled) = motion(tick as f32);
        state.palms[0] = Some(pulled);
        let tracked = [Some(slack + body + rose + pulled), None];
        // SAFETY: a static grip reads no body.
        unsafe { state.settle_hands(tracked, body, &tuning) };
        let wants = wanted(state);
        assert!(
            wants.distance(body) < tuning.break_distance_m,
            "the hands would let go at tick {tick}"
        );
        body = allowed(wants);
    }
    body
}

/// As the rig rises over the body after a catch, the body is let down until the controllers are back on
/// the hands that hold on, each as far off as when it took hold, and a pull in between is kept.
#[test]
fn the_body_settles_under_the_hands_after_a_catch() {
    let motion = |tick: f32| {
        let rose = Vec3::new(0.0, 0.6, -0.5) * (tick / 8.0).min(1.0);
        let pulled = Vec3::NEG_Y * ((tick - 40.0) / 10.0).clamp(0.0, 1.0) * 0.2;
        (rose, pulled)
    };
    let mut state = caught();
    let body = settle(&mut state, 90, motion, |wants| wants);
    assert!(body.distance(Vec3::new(0.0, -0.4, 0.5)) < 0.01, "{body}");
    // The mantle still knows how far the hand has pulled since it took hold.
    assert_eq!(state.grips[0].unwrap().palm, Vec3::ZERO);
}

/// A floor that holds the body up leaves the settling nothing to build up, so the hands hold on, and the
/// body moves with the first pull after.
#[test]
fn a_blocked_settling_neither_lets_go_nor_builds_up() {
    let motion = |tick: f32| {
        (
            Vec3::Y * 0.6,
            Vec3::NEG_Y * if tick >= 60.0 { 0.7 } else { 0.0 },
        )
    };
    let floor = |wants: Vec3| wants.max(Vec3::Y * -0.1);
    let mut state = caught();
    // The rig rises after the hand has taken hold.
    let rises = |tick: f32| {
        if tick == 0.0 {
            Default::default()
        } else {
            motion(tick)
        }
    };
    let body = settle(&mut state, 60, rises, floor);
    assert!((body.y + 0.1).abs() < 1e-3, "{body}");
    let mut state = caught();
    let body = settle(&mut state, 90, rises, floor);
    assert!(
        (body.y - 0.1).abs() < 0.02,
        "0.7 m of pull less 0.6 m of rise: {body}"
    );
}

/// A snap turn moves the controllers without the hands moving, which is nothing to settle.
#[test]
fn a_snap_turn_settles_nothing() {
    let tuning = CLIMB.get().climb;
    let mut state = caught();
    // SAFETY: a static grip reads no body.
    unsafe { state.settle_hands([Some(Vec3::ZERO), None], Vec3::ZERO, &tuning) };
    state.rig_epoch += 1;
    unsafe { state.settle_hands([Some(Vec3::X * 0.4), None], Vec3::ZERO, &tuning) };
    assert_eq!(wanted(&state), Vec3::ZERO);
}

/// A second hand's catch keeps what the first has left to settle.
#[test]
fn a_second_catch_keeps_the_firsts_settling() {
    let mut state = caught();
    // SAFETY: a static grip reads no body.
    unsafe {
        state.settle_hands([Some(Vec3::ZERO), None], Vec3::ZERO, &CLIMB.get().climb);
    }
    let before = state.settling.unwrap().held_off;
    state.note_catch();
    assert_eq!(state.settling.unwrap().held_off, before);
    assert!(before[0].is_some());
}

#[test]
fn native_movement_ownership_discards_climb_mantle_and_release_carry() {
    let (mut state, _, _) = captured();
    state.climbing = true;
    state.carry = Some(Carry {
        kept: Vec3::X * 10.0,
        steps: 0,
    });
    state.observe_movement_owner(true);
    assert!(state.held_by_game);
    assert!(!state.climbing);
    assert!(state.mantle.is_none());
    assert!(state.carry.is_none());
    assert_eq!(state.grips.map(|g| g.is_some()), [false; 2]);
    assert_eq!(state.smoothed, Vec3::ZERO);
    assert_eq!(state.smoothed_carry, Vec3::ZERO);
}

#[test]
fn mantle_trajectory_and_handoff_keep_the_captured_owner_when_the_handset_changes() {
    let (mut state, a, b) = captured();
    let tuning = tuning();
    for (hands, translation) in [([Some(a), Some(b)], 1.0), ([None, Some(b)], 2.0)] {
        state.grips = hands;
        assert_eq!(state.ledge_grip().unwrap().hold, b.hold);
        let moved = Affine3A::from_rotation_translation(
            Quat::from_rotation_y(std::f32::consts::FRAC_PI_2),
            Vec3::X * translation,
        );
        let result = state.step_mantle(tick(&tuning, Vec3::new(translation, 1.2, 0.0)), |hold| {
            assert_eq!(
                hold, a.hold,
                "advancement must not reselect the higher grip"
            );
            (true, Some(frame(moved)))
        });
        assert_eq!(state.mantle.unwrap().top, Vec3::new(translation, 1.0, 0.0));
        let over = state.mantle.unwrap().over;
        assert!((over - glam::Vec2::new(-1.0, 0.0)).length() < 1e-5);
        let MantleStep::Move(ClimbMotion { velocity, .. }) = result else {
            panic!("mantle must keep moving")
        };
        assert!(velocity.x < 0.0);
        assert!(velocity.z.abs() < 1e-5);
        assert_eq!(state.mantle_frame.unwrap().owner, a.hold);
    }
    // Standing on the top, past its edge along the way over.
    let feet = Vec3::new(1.6, 1.0, 0.0);
    let MantleStep::Completed(Some((owner, landing))) = state.step_mantle(
        MantleTick {
            stands: true,
            ..tick(&tuning, feet)
        },
        |hold| {
            assert_eq!(hold, a.hold);
            (true, Some(frame(state_frame())))
        },
    ) else {
        panic!("mantle must complete")
    };
    assert_eq!(owner, a.hold);
    assert_eq!(landing.body, a.hold.body);
    assert_eq!(landing.identity, a.hold.identity);
    assert_ne!(landing.identity.owner, b.hold.identity.owner);
    assert_eq!(landing.feet, feet);
    assert_eq!((landing.character, landing.proxy, landing.epoch), (1, 2, 5));
}

#[test]
fn standing_on_the_edges_corner_beside_the_wall_keeps_the_mantle_going() {
    let (mut state, a, _) = captured();
    let tuning = tuning();
    let top = state.mantle.unwrap().top;
    // Level with the top but still outside the wall: the capsule rests on the corner.
    let feet = Vec3::new(top.x, top.y - 0.05, top.z + 0.2);
    let result = state.step_mantle(
        MantleTick {
            stands: true,
            ..tick(&tuning, feet)
        },
        |hold| {
            assert_eq!(hold, a.hold);
            (true, Some(frame(Affine3A::IDENTITY)))
        },
    );
    assert!(
        matches!(result, MantleStep::Move(_)),
        "the mantle let go at the edge"
    );
    assert!(state.mantle.is_some());
}

#[test]
fn hands_drawn_back_on_a_ledge_start_the_mantle_without_a_rise() {
    let mut state = State::new();
    let mut a = grip(Hand::Left, 10, 1.0);
    a.palm = Vec3::new(0.0, 0.0, -0.4);
    state.grips = [Some(a), None];
    state.climbing = true;
    state.start_feet_y = -2.0;
    // The body is still, its feet 0.5 m below the top and a metre back from it.
    let feet = Vec3::new(0.0, 0.5, 1.0);
    state.palms = [Some(Vec3::new(0.0, 0.0, -0.35)), None];
    let mut body = |_| (true, Some(frame(Affine3A::IDENTITY)));
    assert!(matches!(
        state.step_mantle(tick(&tuning(), feet), &mut body),
        MantleStep::Inactive
    ));
    // Drawn 0.15 m back toward the body.
    state.palms = [Some(Vec3::new(0.0, 0.05, -0.25)), None];
    assert!(matches!(
        state.step_mantle(tick(&tuning(), feet), &mut body),
        MantleStep::Move(_)
    ));
    assert_eq!(state.status.mantles, 1);
}

#[test]
fn a_jump_with_a_ledges_top_in_hand_starts_the_mantle_without_a_pull_or_a_rise() {
    let mut state = State::new();
    let a = grip(Hand::Left, 10, 1.0);
    state.grips = [Some(a), None];
    state.climbing = true;
    // The feet still stand where the climb started, half a metre below the top and a metre back
    // from it, the body still and the palm where it took hold.
    let feet = Vec3::new(0.0, 0.5, 1.0);
    state.start_feet_y = feet.y;
    state.palms = [Some(a.palm), None];
    let tuning = tuning();
    let standing = || MantleTick {
        supported: true,
        stands: true,
        ..tick(&tuning, feet)
    };
    let mut body = |_| (true, Some(frame(Affine3A::IDENTITY)));
    assert!(matches!(
        state.step_mantle(standing(), &mut body),
        MantleStep::Inactive
    ));
    state.jump = true;
    assert!(matches!(
        state.step_mantle(standing(), &mut body),
        MantleStep::Move(_)
    ));
    assert!(!state.jump, "the step spends the jump");
    assert_eq!(state.status.mantles, 1);
    assert_eq!(state.mantle_frame.unwrap().owner, a.hold);
    // A second press while the mantle carries the body over is spent without another.
    state.jump = true;
    assert!(matches!(
        state.step_mantle(tick(&tuning, feet), &mut body),
        MantleStep::Move(_)
    ));
    assert!(!state.jump);
    assert_eq!(state.status.mantles, 1);
}

fn wall(hand: Hand, normal: Vec3, frame: Option<Affine3A>) -> Grip {
    let mut wall = grip(hand, 10, 1.0);
    wall.ledge = false;
    wall.hold.normal = normal;
    wall.hold.moving = frame.is_some();
    wall.frame = frame;
    wall
}

#[test]
fn a_jump_with_only_a_wall_in_hand_pushes_off_it() {
    let mut body = |_| (true, Some(frame(Affine3A::IDENTITY)));
    let mut state = State::new();
    state.grips = [None, Some(wall(Hand::Right, Vec3::Z, None))];
    state.climbing = true;
    let feet = Vec3::new(0.0, 0.5, 1.0);
    assert!(matches!(
        state.step_mantle(tick(&tuning(), feet), &mut body),
        MantleStep::Inactive
    ));
    state.jump = true;
    let MantleStep::PushOff(velocity) = state.step_mantle(tick(&tuning(), feet), &mut body) else {
        panic!("the jump must push off the wall");
    };
    assert!(!state.jump, "the step spends the jump");
    assert!(
        velocity.abs_diff_eq(Vec3::new(0.0, 3.0, 4.0), 1e-5),
        "{velocity}"
    );
    assert!(state.mantle.is_none());
    assert_eq!(state.status.mantles, 0);
    // Switched off, the press is spent and nothing happens.
    state.jump = true;
    let tuning = tuning();
    let off = MantleTick {
        push_off: PushOffTuning {
            enabled: false,
            ..push_off()
        },
        ..tick(&tuning, feet)
    };
    assert!(matches!(
        state.step_mantle(off, &mut body),
        MantleStep::Inactive
    ));
    assert!(!state.jump);
}

#[test]
fn a_push_off_a_moving_wall_leaves_along_the_wall_as_it_faces_now() {
    // A truck's side faced +Z when the hand took hold, and the truck has since turned a quarter
    // turn about the vertical, so it faces +X.
    let turned = Affine3A::from_rotation_y(std::f32::consts::FRAC_PI_2);
    let mut state = State::new();
    state.grips = [
        Some(wall(Hand::Left, Vec3::Z, Some(Affine3A::IDENTITY))),
        None,
    ];
    state.climbing = true;
    state.jump = true;
    let MantleStep::PushOff(velocity) = state
        .step_mantle(tick(&tuning(), Vec3::new(0.0, 0.5, 1.0)), |_| {
            (true, Some(frame(turned)))
        })
    else {
        panic!("the jump must push off the wall");
    };
    assert!(
        velocity.abs_diff_eq(Vec3::new(4.0, 3.0, 0.0), 1e-5),
        "{velocity}"
    );
    // A moving wall whose body is gone gives no way off, and the press is spent.
    state.jump = true;
    assert!(matches!(
        state.step_mantle(tick(&tuning(), Vec3::new(0.0, 0.5, 1.0)), |_| (false, None)),
        MantleStep::Inactive
    ));
    assert!(!state.jump);
}

#[test]
fn a_jump_too_far_below_a_ledges_top_does_nothing_even_with_a_wall_in_hand() {
    let mut body = |_| (true, Some(frame(Affine3A::IDENTITY)));
    let mut state = State::new();
    state.grips = [
        Some(wall(Hand::Left, Vec3::Z, None)),
        Some(grip(Hand::Right, 10, 1.0)),
    ];
    state.climbing = true;
    state.jump = true;
    // The feet 0.8 m below the top, past the jump's 0.7 m: a hang the press cannot mantle from.
    assert!(matches!(
        state.step_mantle(tick(&tuning(), Vec3::new(0.0, 0.2, 1.0)), &mut body),
        MantleStep::Inactive
    ));
    assert!(!state.jump, "the step spends the jump");
    assert!(state.mantle.is_none());
    assert_eq!(state.status.mantles, 0);
}

#[test]
fn a_jump_the_climb_ended_before_is_dropped() {
    let mut state = State::new();
    state.jump = true;
    state.finish_climb_with(Stamp::now(), |_| {});
    assert!(!state.jump);
}

fn state_frame() -> Affine3A {
    Affine3A::from_rotation_translation(
        Quat::from_rotation_y(std::f32::consts::FRAC_PI_2),
        Vec3::X * 2.0,
    )
}

#[test]
fn mantle_motion_carry_and_support_stay_on_a_with_static_b_first_or_a_released() {
    let (mut state, a, mut b) = captured();
    b.hold.moving = false;
    b.frame = None;
    let tuning = tuning();
    for grips in [[Some(b), Some(a)], [Some(b), None]] {
        state.grips = grips;
        let MantleStep::Move(motion) =
            state.step_mantle(tick(&tuning, Vec3::new(0.0, 0.8, 1.0)), |hold| {
                assert_eq!(hold, a.hold);
                let mut moving = frame(Affine3A::IDENTITY);
                moving.linear = Vec3::X * 10.0;
                (true, Some(moving))
            })
        else {
            panic!("mantle must move")
        };
        assert_eq!(motion.ground, a.hold);
        assert_eq!(motion.carry, Vec3::X * 10.0);
        let MantleMotion::Move(relative) = state
            .mantle
            .unwrap()
            .motion(Vec3::new(0.0, 0.8, 1.0), &tuning)
        else {
            panic!("mantle must move")
        };
        assert_eq!(motion.velocity, relative + motion.carry);
    }
}

#[test]
fn captured_point_carry_is_bounded_once_and_responds_to_active_limit_changes() {
    let (mut state, a, _) = captured();
    let tuning = tuning();
    let feet = Vec3::new(0.0, 0.8, 1.0);
    for (linear, angular, limit, expected) in [
        (Vec3::X * 10.0, Vec3::ZERO, 5.0, Vec3::X * 5.0),
        (Vec3::ZERO, Vec3::Z * -10.0, 5.0, Vec3::X * 5.0),
        (Vec3::X * 10.0, Vec3::ZERO, 2.0, Vec3::X * 2.0),
    ] {
        let MantleStep::Move(motion) = state.step_mantle(
            MantleTick {
                max_carry_speed_mps: limit,
                ..tick(&tuning, feet)
            },
            |owner| {
                assert_eq!(owner, a.hold);
                let mut moving = frame(Affine3A::IDENTITY);
                moving.linear = linear;
                moving.angular = angular;
                (true, Some(moving))
            },
        ) else {
            panic!("mantle must move")
        };
        assert_eq!(motion.ground, a.hold);
        assert!(motion.carry.abs_diff_eq(expected, 1e-6));
        let MantleMotion::Move(relative) = state.mantle.unwrap().motion(feet, &tuning) else {
            panic!("mantle must move")
        };
        assert!(motion.velocity.abs_diff_eq(relative + expected, 1e-6));
        let shape = |scale| ReleaseShape {
            scale,
            max_speed_mps: 100.0,
        };
        let released = shaped_release(motion.velocity, motion.carry, shape(1.0));
        assert!(released.abs_diff_eq(expected + relative, 1e-6));
        assert_eq!(
            shaped_release(motion.velocity, motion.carry, shape(0.0)),
            motion.carry
        );
    }
}

#[test]
fn an_invalid_captured_body_cancels_even_when_a_higher_valid_grip_remains() {
    let (mut state, a, b) = captured();
    state.grips = [None, Some(b)];
    assert!(!state.mantle_owner_valid(|hold| {
        assert_eq!(hold, a.hold);
        false
    }));
    assert!(matches!(
        state.step_mantle(tick(&tuning(), Vec3::new(0.0, 0.8, 1.0)), |hold| {
            assert_eq!(hold, a.hold);
            (false, None)
        }),
        MantleStep::Cancelled("the mantle's body changed")
    ));
}

#[test]
fn a_missing_moving_frame_cancels_without_inventing_carry() {
    let (mut state, a, _) = captured();
    let before = state.mantle;
    assert!(matches!(
        state.step_mantle(tick(&tuning(), Vec3::new(0.0, 0.8, 1.0)), |hold| {
            assert_eq!(hold, a.hold);
            (true, None)
        }),
        MantleStep::Cancelled("the mantle's body changed")
    ));
    assert_eq!(state.mantle, before);
    assert_eq!(state.mantle_frame.unwrap().owner, a.hold);
}

/// A climb hanging from the top of a wall, the shipped tuning, and a tick with the feet at `feet`.
fn hanging(jump: bool) -> (State, MantleTuning) {
    let mut state = State::new();
    let mut hand = grip(Hand::Left, 10, 0.0);
    hand.hold.moving = false;
    hand.frame = None;
    state.grips = [Some(hand), None];
    state.palms = [Some(hand.palm), None];
    state.climbing = true;
    state.jump = jump;
    (state, CLIMB.get().climb.mantle(1.0 / 30.0))
}

#[test]
fn a_jump_from_a_dead_hang_carries_the_feet_up_over_the_edge_and_onto_the_ledge() {
    // The top at the origin, the wall's face at `z = 0` with the ledge behind it at `z < 0`, and
    // the feet 2.15 m below, where the arms hang at full stretch.
    let (mut state, tuning) = hanging(true);
    let mut feet = Vec3::new(0.0, -2.15, 0.35);
    let mut steps = 0;
    loop {
        steps += 1;
        assert!(steps < CLIMB.get().climb.max_mantle_steps, "at {feet}");
        // On the ledge, the proxy stands once the feet come down to it.
        let stands = feet.z < 0.0 && feet.y <= 0.02;
        let tick = MantleTick {
            supported: stands,
            stands,
            ..tick(&tuning, feet)
        };
        match state.step_mantle(tick, |_| (true, None)) {
            MantleStep::Move(motion) => {
                feet += motion.velocity * tuning.step_s;
                if stands {
                    feet.y = feet.y.max(0.0);
                }
                // Nothing of the way goes through the wall under the edge.
                assert!(feet.y >= 0.0 || feet.z > 0.3, "through the wall at {feet}");
            }
            MantleStep::Completed(_) => break,
            _ => panic!("the mantle stopped at {feet}"),
        }
    }
    assert!(feet.z <= -tuning.land_past_m + 1e-3, "{feet}");
    let seconds = steps as f32 * tuning.step_s;
    assert!((1.2..2.0).contains(&seconds), "{seconds}");
}

#[test]
fn a_mantle_held_back_by_something_over_the_ledge_gives_up_and_the_hands_hold_on() {
    let (mut state, tuning) = hanging(true);
    // A lintel stops the body 0.6 m up.
    let mut feet = Vec3::new(0.0, -2.0, 0.35);
    let mut steps = 0;
    let epoch = state.rig_epoch;
    loop {
        steps += 1;
        match state.step_mantle(tick(&tuning, feet), |_| (true, None)) {
            MantleStep::Move(motion) => {
                feet.y = (feet.y + motion.velocity.y * tuning.step_s).min(-1.4);
            }
            MantleStep::Blocked => break,
            _ => panic!("the mantle must give up"),
        }
    }
    // Nine steps to the lintel, and the stall after them: well under a second, where giving up only
    // at the last step held the player for three and then dropped him.
    assert!(steps <= 20, "{steps}");
    assert!(state.mantle.is_none());
    assert!(state.grips[0].is_some(), "the hand holds on");
    // The grips hold the body from where it got to, and nothing starts the mantle again.
    assert_eq!(state.rig_epoch, epoch + 1);
    assert!(matches!(
        state.step_mantle(tick(&tuning, feet), |_| (true, None)),
        MantleStep::Inactive
    ));
}

#[test]
fn nothing_climbs_over_a_railing_with_a_drop_behind_it() {
    let feet = Vec3::new(0.0, -0.95, 0.35);
    let step = |jump: bool, drawn_back: bool, ground: bool| {
        let (mut state, tuning) = hanging(jump);
        state.smoothed = Vec3::Y;
        state.start_feet_y = feet.y - 1.0;
        if drawn_back {
            state.palms = [Some(Vec3::Z * 0.2), None];
            state.smoothed = Vec3::ZERO;
        }
        let probe = |_: &Mantle| ground;
        let tick = MantleTick {
            ground: &probe,
            ..tick(&tuning, feet)
        };
        matches!(
            state.step_mantle(tick, |_| (true, None)),
            MantleStep::Move(_)
        )
    };
    // Rising to the top, drawn over it, and jumping: each goes over onto ground, and none into a
    // drop.
    for (jump, drawn_back) in [(false, false), (false, true), (true, false)] {
        assert!(step(jump, drawn_back, true), "{jump} {drawn_back}");
        assert!(!step(jump, drawn_back, false), "{jump} {drawn_back}");
    }
}

#[test]
fn the_step_says_who_the_next_jump_goes_to() {
    let mut body = |_| (true, Some(frame(Affine3A::IDENTITY)));
    let feet = Vec3::new(0.0, 0.5, 1.0);
    let mut route = |grip: Grip, standing: bool| {
        let mut state = State::new();
        state.grips = [Some(grip), None];
        state.climbing = true;
        let tuning = tuning();
        let tick = MantleTick {
            supported: standing,
            stands: standing,
            ..tick(&tuning, feet)
        };
        let _ = state.step_mantle(tick, &mut body);
        state.jump_route
    };
    let wall = wall(Hand::Left, Vec3::Z, None);
    assert_eq!(route(wall, false), Some(JumpRoute::Leaves));
    assert_eq!(route(wall, true), Some(JumpRoute::Game));
    let ledge = grip(Hand::Left, 10, 1.0);
    assert_eq!(route(ledge, true), Some(JumpRoute::Leaves));
    let high = grip(Hand::Left, 10, 2.0);
    assert_eq!(route(high, false), Some(JumpRoute::Nothing));
    assert_eq!(route(high, true), Some(JumpRoute::Game));
}

#[test]
fn a_press_the_climb_was_given_as_the_feet_came_to_stand_is_spent_and_moves_nothing() {
    let mut state = State::new();
    state.grips = [Some(wall(Hand::Left, Vec3::Z, None)), None];
    state.climbing = true;
    state.jump = true;
    let tuning = tuning();
    let tick = MantleTick {
        supported: true,
        stands: true,
        ..tick(&tuning, Vec3::new(0.0, 0.5, 1.0))
    };
    assert!(matches!(
        state.step_mantle(tick, |_| (true, None)),
        MantleStep::Inactive
    ));
    assert!(!state.jump, "the step spends the jump");
    assert_eq!(state.jump_route, Some(JumpRoute::Game));
}

#[test]
fn a_waist_high_top_is_no_ledge_for_either_hand_of_a_player_who_stands() {
    let tuning = CLIMB.get().climb.mantle(1.0 / 30.0);
    let min_normal = CLIMB.get().climb.min_ledge_normal_y;
    // The proxy stands beside the table while the first hand holds it, so the second hand's grip is
    // judged as the first's was.
    let ledge = |standing| is_ledge(1.0, 0.95, 0.0, standing, min_normal, &tuning);
    assert!(!ledge(true));
    // Taken for hanging, the same top was a ledge, and drawing the hands back vaulted onto it.
    assert!(ledge(false));
}
