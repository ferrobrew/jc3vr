use std::f32::consts::PI;

use glam::{Vec2, Vec3};
use proptest::prelude::*;
use test_case::test_case;

use super::*;
use crate::{
    math::angle::{forward, right},
    stick_gait::turn::{legs_turn, run_turn, walk_turn},
    yaw::{YawFollow, YawInput, YawTuning},
};

const DT: f32 = 1.0 / 60.0;

fn tuning() -> GaitTuning {
    GaitTuning::new()
}

/// The horizontal velocity of `speed` along the heading `heading`.
fn velocity(heading: f32, speed: f32) -> Vec2 {
    forward(heading) * speed
}

#[test_case(0.0, 0.0; "straight ahead")]
#[test_case(30.0, 30.0; "inside the forward band")]
#[test_case(45.0, 45.0; "the forward edge")]
#[test_case(90.0, 0.0; "square to the side")]
#[test_case(135.0, -45.0; "the back edge")]
#[test_case(160.0, -20.0; "inside the back band")]
#[test_case(180.0, 0.0; "straight back")]
#[test_case(-90.0, 0.0; "square to the other side")]
#[test_case(-135.0, 45.0; "the other back edge")]
fn the_walk_turn_faces_the_travel_forward_and_away_from_it_backward(travel: f32, turn: f32) {
    let got = walk_turn(travel.to_radians(), &tuning()).to_degrees();
    assert!(
        (got - turn).abs() < 1.0e-3,
        "{travel}: {got} against {turn}"
    );
}

#[test]
fn the_walk_turn_is_continuous_and_the_travel_against_the_legs_runs_forward_to_back() {
    let tuning = tuning();
    let mut last_turn = walk_turn(0.0, &tuning);
    let mut last_off = 0.0f32;
    for step in 1..=1800 {
        let travel = (step as f32 * 0.1).to_radians();
        let turn = walk_turn(travel, &tuning);
        assert!(
            (turn - last_turn).abs() < 0.2_f32.to_radians(),
            "a jump at {travel}"
        );
        assert!(turn.abs() <= tuning.forward_deg.to_radians() + 1.0e-5);
        let off = wrap(travel - turn).abs();
        assert!(
            off + 1.0e-4 >= last_off,
            "the travel against the legs turned back at {travel}"
        );
        last_turn = turn;
        last_off = off;
    }
    assert!((last_off - PI).abs() < 1.0e-4);
}

#[test]
fn the_run_turn_reaches_toward_the_travel_and_holds_its_side_across_straight_back() {
    let tuning = tuning();
    let reach = tuning.run_reach_deg.to_radians();
    assert!((run_turn(1.0, 0.0, &tuning) - 1.0).abs() < 1.0e-6);
    assert!((run_turn(2.5, 0.0, &tuning) - reach).abs() < 1.0e-6);
    // Just past straight back on the right, the legs already reached round the left stay there.
    assert!((run_turn(-(PI - 0.05), 1.0, &tuning) - reach).abs() < 1.0e-6);
    // Well clear of straight back, the travel's own side wins.
    assert!((run_turn(-2.2, 1.0, &tuning) + reach).abs() < 1.0e-6);
}

#[test]
fn the_twist_leaves_the_neck_what_the_chest_cannot_take() {
    let tuning = tuning();
    let twist = Twist::between(0.0, 100.0_f32.to_radians(), &tuning);
    assert!((twist.chest.to_degrees() - tuning.torso_limit_deg).abs() < 1.0e-3);
    assert!((twist.neck.to_degrees() - (100.0 - tuning.torso_limit_deg)).abs() < 1.0e-3);
    assert!(!twist.neck_strained(&tuning));
    let strained = Twist::between(0.0, -170.0_f32.to_radians(), &tuning);
    assert!(strained.neck_strained(&tuning));
    assert!(strained.chest < 0.0 && strained.neck < 0.0);
}

#[test_case(10.0, Band::Forward)]
#[test_case(-60.0, Band::Side)]
#[test_case(150.0, Band::Back)]
fn the_band_follows_the_travel(travel: f32, band: Band) {
    assert_eq!(Band::of(travel.to_radians(), &tuning()), band);
}

/// What a stepper driven along a straight line did.
#[derive(Debug, Default)]
struct Walked {
    /// The most a planted foot moved over the ground in one frame.
    planted_slide_m: f32,
    /// The least spread of the feet across the legs, right minus left.
    closest_m: f32,
    landings: Vec<(f32, Landing)>,
}

/// Drive a stepper with its legs facing -Z at `speed` along `travel` (a heading) for `seconds`,
/// then stand for `stand_s`.
fn walk(travel: f32, speed: f32, seconds: f32, stand_s: f32) -> (Stepper, Walked, StepContext) {
    let tuning = StepperTuning::new();
    let legs = 0.0;
    let half = tuning.stance_width_m * 0.5;
    let mut context = StepContext {
        dt_s: DT,
        root: Vec3::ZERO,
        velocity: velocity(travel, speed),
        legs,
        moving: true,
        handback: None,
        ground: [None; 2],
        reach: None,
    };
    let start = [Vec3::new(-half, 0.0, 0.0), Vec3::new(half, 0.0, 0.0)];
    let mut stepper = Stepper::new(start, &context, &tuning);
    let mut walked = Walked {
        closest_m: f32::INFINITY,
        ..Walked::default()
    };
    let mut last: Option<StepOutput> = None;
    let frames = ((seconds + stand_s) / DT) as usize;
    for frame in 0..frames {
        let time = frame as f32 * DT;
        if time >= seconds {
            context.velocity = Vec2::ZERO;
            context.moving = false;
        }
        let step = context.velocity * DT;
        context.root += Vec3::new(step.x, 0.0, step.y);
        let out = stepper.advance(&context, &tuning);
        if let Some(last) = last {
            for side in Side::BOTH {
                let i = side.index();
                if last.planted[i] && out.planted[i] {
                    let slide = (out.ankles[i] - last.ankles[i]).length();
                    walked.planted_slide_m = walked.planted_slide_m.max(slide);
                }
            }
        }
        let across = right(legs);
        let spread = Vec2::new(
            out.ankles[1].x - out.ankles[0].x,
            out.ankles[1].z - out.ankles[0].z,
        )
        .dot(across);
        walked.closest_m = walked.closest_m.min(spread);
        walked
            .landings
            .extend(out.landed.iter().flatten().map(|landing| (time, *landing)));
        last = Some(out);
    }
    (stepper, walked, context)
}

#[test_case(-90.0; "to the right")]
#[test_case(90.0; "to the left")]
#[test_case(180.0; "backward")]
#[test_case(-135.0; "diagonally back")]
#[test_case(0.0; "forward")]
fn the_stepper_keeps_planted_feet_still_and_never_crosses_them(travel: f32) {
    let tuning = StepperTuning::new();
    let (_, walked, _) = walk(travel.to_radians(), 1.4, 4.0, 0.0);
    assert!(
        walked.planted_slide_m < 1.0e-5,
        "slide {}",
        walked.planted_slide_m
    );
    assert!(
        walked.closest_m >= tuning.min_gap_m - 1.0e-3,
        "the feet came {} apart",
        walked.closest_m
    );
    assert!(
        walked
            .landings
            .iter()
            .all(|(_, landing)| landing.cause == StepCause::Phase),
        "an unphased step: {:?}",
        walked.landings
    );
}

#[test]
fn the_stepper_steps_at_its_cadence_and_alternates_its_feet() {
    let tuning = StepperTuning::new();
    let speed = 1.2;
    let (_, walked, _) = walk(-90.0_f32.to_radians(), speed, 6.0, 0.0);
    let steady: Vec<_> = walked.landings.iter().filter(|(t, _)| *t > 1.0).collect();
    let cycle_hz = tuning.cycle_base_hz + tuning.cycle_per_mps * speed;
    let span = steady.last().unwrap().0 - steady.first().unwrap().0;
    let rate = (steady.len() - 1) as f32 / span;
    assert!(
        (rate - 2.0 * cycle_hz).abs() < 0.15,
        "{rate} steps a second"
    );
    for pair in steady.windows(2) {
        assert_ne!(
            pair[0].1.side, pair[1].1.side,
            "the same foot stepped twice"
        );
    }
}

#[test]
fn the_stepper_settles_the_feet_under_the_body_once_it_stands() {
    let tuning = StepperTuning::new();
    let (stepper, walked, context) = walk(-90.0_f32.to_radians(), 1.4, 3.0, 2.0);
    assert!(stepper.settled(&context, &tuning));
    assert!(
        walked.landings.iter().all(|(t, landing)| *t < 3.0
            || matches!(landing.cause, StepCause::Phase | StepCause::Settle))
    );
}

/// Drive the gait at `speed` along a travel turning from `from_deg` to `to_deg` off a facing of
/// zero over `seconds`, with the clip's ankles standing at rest under the root.
fn drive(speed: f32, from_deg: f32, to_deg: f32, seconds: f32) -> Vec<GaitOutput> {
    let tuning = tuning();
    let mut gait = StickGait::new();
    let mut root = Vec3::ZERO;
    let frames = (seconds / DT) as usize;
    (0..frames)
        .map(|frame| {
            let share = frame as f32 / frames as f32;
            let travel = (from_deg + (to_deg - from_deg) * share).to_radians();
            let velocity = velocity(travel, speed);
            root += Vec3::new(velocity.x, 0.0, velocity.y) * DT;
            gait.advance(
                &GaitFrame {
                    dt_s: DT,
                    root,
                    velocity,
                    facing: 0.0,
                    head: 0.0,
                    capped: None,
                    legs: None,
                    clip_ankles: [root - Vec3::X * 0.12, root + Vec3::X * 0.12],
                    held: None,
                    ground: [None; 2],
                    hold_at_stop: false,
                },
                &tuning,
            )
        })
        .collect()
}

#[test]
fn near_forward_the_clip_keeps_the_feet_with_its_legs_turned_to_the_travel() {
    let outputs = drive(1.4, 30.0, 30.0, 2.0);
    let last = outputs.last().unwrap();
    assert!(outputs.iter().all(|out| out.stepper.is_none()));
    assert!((last.clip_turn.to_degrees() - 30.0).abs() < 0.5);
    assert!((last.twist.chest.to_degrees() + 30.0).abs() < 0.5);
}

#[test_case(90.0; "sideways")]
#[test_case(180.0; "backward")]
fn at_a_walk_off_forward_the_stepper_takes_the_feet(travel: f32) {
    let outputs = drive(1.2, travel, travel, 2.0);
    let engaged = outputs
        .iter()
        .position(|out| out.handover == Some(Handover::Engaged))
        .unwrap();
    assert_eq!(outputs[engaged].holder(), Holder::Stepper);
    assert!(
        outputs[engaged..]
            .iter()
            .all(|out| out.holder() == Holder::Stepper)
    );
    assert!(outputs.last().unwrap().clip_turn.abs() < 0.01);
}

#[test]
fn handing_back_into_a_run_never_crosses_the_feet() {
    // From a sideways walk the stick pushes on to a run: the legs swing round toward the travel
    // and the stepper hands the feet back to the clip, whose ankles stand apart across the legs.
    let tuning = tuning();
    let mut gait = StickGait::new();
    let mut root = Vec3::ZERO;
    let mut handed_back = false;
    for frame in 0..(4.0 / DT) as usize {
        let time = frame as f32 * DT;
        let speed = if time < 1.5 {
            1.2
        } else {
            (1.2 + (time - 1.5) * 8.0).min(5.5)
        };
        let velocity = velocity(-PI / 2.0, speed);
        root += Vec3::new(velocity.x, 0.0, velocity.y) * DT;
        let out = gait.advance(
            &GaitFrame {
                dt_s: DT,
                root,
                velocity,
                facing: 0.0,
                head: 0.0,
                capped: None,
                legs: None,
                clip_ankles: [root - Vec3::X * 0.12, root + Vec3::X * 0.12],
                held: None,
                ground: [None; 2],
                hold_at_stop: false,
            },
            &tuning,
        );
        handed_back |= out.handover == Some(Handover::Released);
        let across = right(out.legs);
        let spread = Vec2::new(
            out.ankles[1].x - out.ankles[0].x,
            out.ankles[1].z - out.ankles[0].z,
        )
        .dot(across);
        assert!(spread > 0.0, "the feet crossed by {spread} at {time}");
    }
    assert!(handed_back);
}

#[test]
fn passing_a_foot_between_the_clip_and_the_stepper_never_jumps_it() {
    // Up to a run sideways and back down, so the stepper takes the feet, hands them back as the
    // run turns the legs to the travel, and takes them again.
    let tuning = tuning();
    let mut gait = StickGait::new();
    let mut root = Vec3::ZERO;
    let mut clip_phase = 0.0f32;
    let mut last: Option<GaitOutput> = None;
    let mut switches = 0;
    for frame in 0..(8.0 / DT) as usize {
        let time = frame as f32 * DT;
        let speed = 0.6 + 4.4 * (1.0 - (time / 4.0 - 1.0).abs());
        let velocity = velocity(PI / 2.0, speed);
        root += Vec3::new(velocity.x, 0.0, velocity.y) * DT;
        // A clip whose ankles swing to and fro along the facing, as a walk's do.
        clip_phase += speed * DT / 1.5;
        let swing = Vec3::Z * (0.4 * (clip_phase * std::f32::consts::TAU).sin());
        let out = gait.advance(
            &GaitFrame {
                dt_s: DT,
                root,
                velocity,
                facing: 0.0,
                head: 0.0,
                capped: None,
                legs: None,
                clip_ankles: [
                    root - Vec3::X * 0.12 + swing + Vec3::Y * 0.08,
                    root + Vec3::X * 0.12 - swing + Vec3::Y * 0.08,
                ],
                held: None,
                ground: [None; 2],
                hold_at_stop: false,
            },
            &tuning,
        );
        if let Some(last) = last {
            for side in Side::BOTH {
                let i = side.index();
                if last.stepper_feet[i] != out.stepper_feet[i] {
                    switches += 1;
                    let jump = (out.ankles[i] - last.ankles[i]).length();
                    let clip = (out.clip_ankles[i] - last.clip_ankles[i]).length();
                    assert!(
                        jump <= clip + 0.03,
                        "the {} ankle jumped {jump} at {time} (the clip's moved {clip})",
                        side.label()
                    );
                }
            }
        }
        last = Some(out);
    }
    assert!(switches >= 4, "only {switches} switches");
}

#[test]
fn at_a_run_sideways_the_legs_face_the_travel_and_the_neck_takes_what_the_chest_cannot() {
    let tuning = tuning();
    let outputs = drive(5.5, 90.0, 90.0, 2.0);
    let last = outputs.last().unwrap();
    assert!(outputs.iter().all(|out| out.stepper.is_none()));
    assert!((last.clip_turn.to_degrees() - 90.0).abs() < 0.5);
    assert!((last.twist.chest.to_degrees() + tuning.torso_limit_deg).abs() < 0.5);
    assert!((last.twist.neck.to_degrees() + (90.0 - tuning.torso_limit_deg)).abs() < 0.5);
}

#[test]
fn sweeping_the_travel_round_at_a_walk_moves_the_feet_and_legs_without_a_jump() {
    let tuning = tuning();
    let outputs = drive(1.2, 0.0, 360.0, 16.0);
    let slew = tuning.leg_slew_deg_s.to_radians() * DT;
    for pair in outputs.windows(2) {
        let turn = wrap(pair[1].legs - pair[0].legs).abs();
        assert!(turn <= slew + 1.0e-4, "the legs turned {turn} in a frame");
        for side in Side::BOTH {
            let i = side.index();
            let moved = (pair[1].ankles[i] - pair[0].ankles[i]).length();
            // A swinging ankle moves at a few times the body's speed; a teleport moves far more.
            assert!(
                moved < 6.0 * 1.2 * DT + 0.02,
                "the {} ankle jumped {moved}",
                side.label()
            );
        }
    }
    assert!(outputs.iter().any(|out| out.holder() == Holder::Stepper));
    assert!(outputs.iter().any(|out| out.holder() == Holder::Clip));
}

#[test]
fn at_a_run_the_legs_change_sides_through_the_front_not_the_back() {
    let tuning = tuning();
    let reach = tuning.run_reach_deg.to_radians();
    // Twice round each way, so the reach changes sides behind Rico in both directions.
    for to_deg in [720.0, -720.0] {
        let outputs = drive(5.0, 0.0, to_deg, 24.0);
        for out in &outputs {
            assert!(
                out.clip_turn.abs() <= reach + 1.0e-4,
                "the legs turned {} degrees from the facing",
                out.clip_turn.to_degrees()
            );
        }
    }
}

#[test]
fn a_stop_settles_the_stepper_and_hands_the_feet_back() {
    let tuning = tuning();
    let mut gait = StickGait::new();
    let mut root = Vec3::ZERO;
    let mut released = false;
    let mut last = None;
    for frame in 0..(5.0 / DT) as usize {
        let moving = (frame as f32) * DT < 2.0;
        let velocity = if moving {
            velocity(-PI / 2.0, 1.2)
        } else {
            Vec2::ZERO
        };
        root += Vec3::new(velocity.x, 0.0, velocity.y) * DT;
        let out = gait.advance(
            &GaitFrame {
                dt_s: DT,
                root,
                velocity,
                facing: 0.0,
                head: 0.0,
                capped: None,
                legs: None,
                clip_ankles: [root - Vec3::X * 0.12, root + Vec3::X * 0.12],
                held: None,
                ground: [None; 2],
                hold_at_stop: false,
            },
            &tuning,
        );
        released |= out.handover == Some(Handover::Released);
        last = Some(out);
    }
    assert!(released);
    assert_eq!(last.unwrap().holder(), Holder::Clip);
}

#[test]
fn held_through_a_stop_the_feet_settle_under_the_body_and_stay_the_stepper_s() {
    let tuning = tuning();
    let mut gait = StickGait::new();
    let mut root = Vec3::ZERO;
    let mut last: Option<GaitOutput> = None;
    for frame in 0..(5.0 / DT) as usize {
        let moving = (frame as f32) * DT < 2.0;
        let velocity = if moving {
            velocity(-PI / 2.0, 1.2)
        } else {
            Vec2::ZERO
        };
        root += Vec3::new(velocity.x, 0.0, velocity.y) * DT;
        let out = gait.advance(
            &GaitFrame {
                dt_s: DT,
                root,
                velocity,
                facing: 0.0,
                head: 0.0,
                // The stop clip's feet stand well apart from where the stepper's settle.
                capped: None,
                legs: None,
                clip_ankles: [root - Vec3::X * 0.4, root + Vec3::X * 0.4],
                held: None,
                ground: [None; 2],
                hold_at_stop: true,
            },
            &tuning,
        );
        assert_ne!(out.handover, Some(Handover::Released));
        if let Some(last) = last
            && !moving
            && out.stepper.is_some_and(|step| step.planted == [true; 2])
            && last.stepper.is_some_and(|step| step.planted == [true; 2])
        {
            assert_eq!(out.ankles, last.ankles, "a planted foot moved");
        }
        last = Some(out);
    }
    let last = last.unwrap();
    assert_eq!(last.holder(), Holder::Stepper);
    let spread = (last.ankles[1] - last.ankles[0]).length();
    assert!(
        (spread - tuning.stepper.stance_width_m).abs() <= 2.0 * tuning.stepper.settle_m,
        "the feet settled {spread} m apart"
    );
}

#[test]
fn a_hand_back_at_speed_lifts_the_feet_one_close_behind_the_other() {
    // A sideways walk pushed on to a run: the stepper hands the feet back at speed. The clip's
    // ankles swing in turn, as a run's do.
    let tuning = tuning();
    let mut gait = StickGait::new();
    let mut root = Vec3::ZERO;
    let mut clip_phase = 0.0f32;
    let mut last: Option<GaitOutput> = None;
    let mut lifts: Vec<(usize, f32)> = Vec::new();
    for frame in 0..(4.0 / DT) as usize {
        let time = frame as f32 * DT;
        let speed = if time < 1.5 {
            1.2
        } else {
            (1.2 + (time - 1.5) * 8.0).min(5.5)
        };
        let velocity = velocity(-PI / 2.0, speed);
        root += Vec3::new(velocity.x, 0.0, velocity.y) * DT;
        clip_phase += speed * DT / 2.5;
        let lift = |offset: f32| {
            Vec3::Y
                * (0.08
                    + 0.15
                        * ((clip_phase + offset) * std::f32::consts::TAU)
                            .sin()
                            .max(0.0))
        };
        let out = gait.advance(
            &GaitFrame {
                dt_s: DT,
                root,
                velocity,
                facing: 0.0,
                head: 0.0,
                capped: None,
                legs: None,
                clip_ankles: [
                    root - Vec3::X * 0.12 + lift(0.0),
                    root + Vec3::X * 0.12 + lift(0.5),
                ],
                held: None,
                ground: [None; 2],
                hold_at_stop: false,
            },
            &tuning,
        );
        if let (Some(last), Some(step)) = (last.and_then(|out| out.stepper), out.stepper)
            && out.handing_back
        {
            for side in Side::BOTH {
                let i = side.index();
                if last.planted[i] && !step.planted[i] {
                    lifts.push((frame, time));
                }
            }
        }
        last = Some(out);
    }
    // A foot already in the air when the hand-back began turns its swing into the hand-back
    // rather than lifting again.
    assert!(!lifts.is_empty() && lifts.len() <= 2, "{lifts:?}");
    if let [first, second] = lifts[..] {
        assert_ne!(first.0, second.0, "both feet lifted on one frame");
        let apart = second.1 - first.1;
        assert!(
            apart <= tuning.stepper.handback_stagger_s + 2.0 * DT,
            "the second foot followed {apart} s later"
        );
    }
    assert_eq!(last.unwrap().holder(), Holder::Clip);
}

#[test]
fn a_landing_stands_on_the_ground_under_it() {
    let tuning = StepperTuning::new();
    let mut context = StepContext {
        dt_s: DT,
        root: Vec3::ZERO,
        velocity: velocity(-PI / 2.0, 1.0),
        legs: 0.0,
        moving: true,
        handback: None,
        ground: [Some(0.25), Some(-0.1)],
        reach: None,
    };
    let half = tuning.stance_width_m * 0.5;
    let mut stepper = Stepper::new(
        [Vec3::new(-half, 0.0, 0.0), Vec3::new(half, 0.0, 0.0)],
        &context,
        &tuning,
    );
    let mut landed = [false; 2];
    for _ in 0..(2.0 / DT) as usize {
        context.root += Vec3::new(context.velocity.x, 0.0, context.velocity.y) * DT;
        let out = stepper.advance(&context, &tuning);
        for side in Side::BOTH {
            let i = side.index();
            if out.landed[i].is_some() {
                landed[i] = true;
                let ground = context.ground[i].unwrap();
                assert!((out.ankles[i].y - (ground + tuning.ankle_height_m)).abs() < 1.0e-5);
            }
        }
    }
    assert_eq!(landed, [true, true]);
}

#[test]
fn the_backward_cap_keeps_the_game_s_speed_forward_and_holds_it_backward() {
    let cap = BackwardCap::new();
    let run = 5.5;
    for deg in [0.0f32, 45.0, 90.0, cap.from_deg] {
        assert_eq!(cap.capped(run, deg.to_radians()), run, "{deg}");
        assert_eq!(cap.capped(run, -deg.to_radians()), run, "{deg}");
    }
    for deg in [cap.full_deg, 150.0, 180.0] {
        assert!((cap.capped(run, deg.to_radians()) - cap.speed_mps).abs() < 1.0e-5);
    }
    // A walk already under the cap is kept, whatever its direction.
    assert_eq!(cap.capped(1.3, PI), 1.3);
    assert!(cap.capped(f32::NAN, PI).is_nan());
}

#[test]
fn sweeping_the_stick_backward_slows_rico_without_a_step() {
    let cap = BackwardCap::new();
    let run = 5.5;
    let steps = 3600;
    let mut last = cap.capped(run, 0.0);
    let mut biggest = 0.0f32;
    for step in 1..=steps {
        let travel = PI * step as f32 / steps as f32;
        let speed = cap.capped(run, travel);
        assert!(speed <= last + 1.0e-6, "the speed rose at {travel}");
        biggest = biggest.max(last - speed);
        last = speed;
    }
    // Smoothstep's steepest slope is one and a half times the average over the ease.
    let average = (run - cap.speed_mps) / (cap.full_deg - cap.from_deg) * (180.0 / steps as f32);
    assert!(
        biggest <= average * 1.5 + 1.0e-4,
        "{biggest} against {average}"
    );
}

#[test]
fn the_defaults_mirror_the_shipped_files() {
    use std::path::Path;

    let read = |file: &str, table: &str| -> toml::Value {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../data")
            .join(file);
        let text = std::fs::read_to_string(&path).unwrap();
        let mut file: toml::Table = toml::from_str(&text).unwrap();
        file.remove(table).unwrap()
    };
    let gait: GaitTuning = read("body/stick_gait.toml", "gait").try_into().unwrap();
    assert_eq!(gait, GaitTuning::new());
    let cap: BackwardCap = read("locomotion/input.toml", "backward_cap")
        .try_into()
        .unwrap();
    assert_eq!(cap, BackwardCap::new());
    // The stepper, not the run clip, holds the feet at the cap's speed.
    assert!(cap.speed_mps < gait.stepper_max_mps);
}

proptest! {
    #[test]
    fn the_walk_turn_never_turns_the_legs_past_the_bands_edges(travel in -PI..PI) {
        let tuning = tuning();
        let limit = tuning.forward_deg.max(180.0 - tuning.back_deg).to_radians();
        prop_assert!(walk_turn(travel, &tuning).abs() <= limit + 1.0e-5);
    }

    #[test]
    fn the_stepper_never_crosses_the_feet(travel in -PI..PI, speed in 0.3f32..2.4) {
        let tuning = StepperTuning::new();
        let (_, walked, _) = walk(travel, speed, 3.0, 1.0);
        prop_assert!(walked.closest_m >= tuning.min_gap_m - 1.0e-3, "{}", walked.closest_m);
        prop_assert!(walked.planted_slide_m < 1.0e-5);
    }
}

/// Rico's leg, hip to ankle with the knee straight, and his hips' half-width and usual height over
/// the root under the walk clip, metres.
const LEG_M: f32 = 0.88;
const HIP_HALF_M: f32 = 0.091;
const HIP_M: f32 = 0.905;
/// The clip's ankles' height over the root as they stand, metres.
const ANKLE_M: f32 = 0.09;

/// Travel, a heading, and speed, at a time.
type Travel<'a> = &'a dyn Fn(f32) -> (f32, f32);

/// What a gait driven on known legs did.
#[derive(Debug, Default)]
struct Strode {
    outputs: Vec<GaitOutput>,
    /// Steps a second, from `from_s` on.
    steps_hz: f32,
    /// The most a planted foot's target stood past the leg's length from its lowered hip, metres.
    beyond_m: f32,
}

/// Drive the gait at `hz` frames a second for `seconds` along `travel`, facing ahead with the stick
/// turned by the facing, on Rico's legs with his hips `hip_m` over the root, measuring from
/// `from_s` on.
fn stride(hz: f32, seconds: f32, from_s: f32, hip_m: f32, travel: Travel<'_>) -> Strode {
    let tuning = tuning();
    let mut gait = StickGait::new();
    let mut root = Vec3::ZERO;
    let mut strode = Strode::default();
    let mut steps = 0;
    for frame in 0..(seconds * hz) as usize {
        let time = frame as f32 / hz;
        let (heading, speed) = travel(time);
        let velocity = velocity(heading, speed);
        root += Vec3::new(velocity.x, 0.0, velocity.y) / hz;
        let hips = [-HIP_HALF_M, HIP_HALF_M].map(|x| root + Vec3::new(x, hip_m, 0.0));
        let out = gait.advance(
            &GaitFrame {
                dt_s: 1.0 / hz,
                root,
                velocity,
                facing: 0.0,
                head: 0.0,
                capped: Some(Capped {
                    cap: BackwardCap::new(),
                    stick_forward: 0.0,
                }),
                clip_ankles: [-0.12, 0.12].map(|x| root + Vec3::new(x, ANKLE_M, 0.0)),
                legs: Some(Legs { hips, leg_m: LEG_M }),
                held: None,
                ground: [None; 2],
                hold_at_stop: false,
            },
            &tuning,
        );
        if let Some(step) = out.stepper
            && time >= from_s
        {
            steps += step.landed.iter().flatten().count();
            let turned = Quat::from_rotation_y(out.clip_turn);
            for side in Side::BOTH {
                let i = side.index();
                if step.planted[i] {
                    let hip = root + turned * (hips[i] - root) + Vec3::NEG_Y * out.pelvis_drop_m;
                    strode.beyond_m = strode.beyond_m.max(hip.distance(out.ankles[i]) - LEG_M);
                }
            }
        }
        strode.outputs.push(out);
    }
    strode.steps_hz = steps as f32 / (seconds - from_s);
    strode
}

#[test_case(1.28, 1.8, 2.3; "a walk")]
#[test_case(2.0, 2.5, 3.0; "a slow jog")]
#[test_case(2.5, 2.7, 3.3; "the cap s jog")]
fn backward_the_stepper_steps_as_quickly_as_a_person_does(speed: f32, least: f32, most: f32) {
    for hz in [30.0, 90.0] {
        let strode = stride(hz, 12.0, 2.0, HIP_M, &|_| (PI, speed));
        assert!(
            (least..=most).contains(&strode.steps_hz),
            "{} steps a second at {speed} m/s and {hz} frames a second",
            strode.steps_hz
        );
    }
}

#[test]
fn speeding_up_from_a_stand_leaves_no_foot_out_of_reach() {
    for heading in [PI, 0.75 * PI, PI / 2.0] {
        for hz in [30.0, 90.0] {
            let top = if heading > 2.0 { 2.5 } else { 1.5 };
            let strode = stride(hz, 3.0, 0.0, HIP_M, &|time| {
                (heading, (time * 10.0).min(top))
            });
            assert!(strode.beyond_m <= 0.0, "{} m past the leg", strode.beyond_m);
        }
    }
}

#[test]
fn the_hips_come_down_for_the_stride_without_dipping_each_step() {
    let strode = stride(90.0, 6.0, 0.0, 0.93, &|time| {
        (PI, if (1.0..4.0).contains(&time) { 2.0 } else { 0.0 })
    });
    let drops: Vec<f32> = strode.outputs.iter().map(|out| out.pelvis_drop_m).collect();
    let most = drops.iter().copied().fold(0.0, f32::max);
    assert!(most > 0.03, "the hips came down {most}");
    // Settled into the stride, one height holds.
    let steady = &drops[(2.5 * 90.0) as usize..(3.9 * 90.0) as usize];
    let spread = steady.iter().copied().fold(0.0, f32::max)
        - steady.iter().copied().fold(f32::INFINITY, f32::min);
    assert!(spread < 0.01, "the hips bob by {spread}");
    for pair in drops.windows(2) {
        assert!((pair[1] - pair[0]).abs() < 0.02, "the hips jump: {pair:?}");
    }
    assert!(*drops.last().unwrap() < 1.0e-3);
}

#[test]
fn a_foot_stepping_down_lands_nearer_the_body() {
    let landing = |drop_m: f32| {
        let tuning = StepperTuning::new();
        let mut context = StepContext {
            dt_s: DT,
            root: Vec3::ZERO,
            velocity: velocity(PI, 2.0),
            legs: 0.0,
            moving: true,
            handback: None,
            ground: [Some(-drop_m); 2],
            reach: Some(LegReach {
                leg_m: LEG_M,
                hip_half_m: HIP_HALF_M,
            }),
        };
        let feet = [-0.14, 0.14].map(|x| Vec3::new(x, 0.09, 0.0));
        let mut stepper = Stepper::new(feet, &context, &tuning);
        let mut furthest = 0.0f32;
        for _ in 0..180 {
            context.root += Vec3::Z * 2.0 * DT;
            let out = stepper.advance(&context, &tuning);
            for side in Side::BOTH {
                let i = side.index();
                if out.landed[i].is_some() {
                    furthest = furthest.max(out.ankles[i].z - context.root.z);
                }
            }
        }
        furthest
    };
    let (level, down) = (landing(0.0), landing(0.06));
    assert!(down < level - 0.05, "{down} against {level}");
}

#[test]
fn backward_the_legs_keep_the_walk_s_turn_at_every_speed() {
    let tuning = tuning();
    let cap = BackwardCap::new();
    for travel_deg in [cap.full_deg, 150.0, 170.0, 180.0] {
        let travel = travel_deg.to_radians();
        for speed in [0.8, 1.9, 2.5, 5.5] {
            let turn = legs_turn(travel, speed, 0.0, cap.backpedal(travel), &tuning);
            assert!((turn - walk_turn(travel, &tuning)).abs() < 1.0e-5);
        }
    }
    // Sideways, a run still faces its travel.
    let side = PI / 2.0;
    let turn = legs_turn(side, 5.5, 0.0, cap.backpedal(side), &tuning);
    assert!((turn - side).abs() < 1.0e-5);
    // Between the two the turn has no jump, at the speeds the cap leaves.
    let at = |deg: f32| {
        let travel = deg.to_radians();
        legs_turn(
            travel,
            cap.capped(5.5, travel),
            0.0,
            cap.backpedal(travel),
            &tuning,
        )
    };
    for step in 0..1799 {
        let deg = step as f32 * 0.1;
        let moved = (at(deg + 0.1) - at(deg)).abs().to_degrees();
        assert!(moved < 3.0, "{moved} degrees in a tenth at {deg}");
    }
}

/// The legs' heading at its furthest from the way the body started, and from the travel, degrees,
/// as the player walks ahead at a run and looks `look_deg` aside over a quarter second, the rig's
/// facing following: with the stick turned by the head, or keeping its way in the world.
fn glance(hz: f32, look_deg: f32, by_head: bool) -> (f32, f32) {
    let tuning = tuning();
    let dt = 1.0 / hz;
    let (mut yaw, mut gait) = (YawFollow::new(), StickGait::new());
    let mut root = Vec3::ZERO;
    let (mut furthest, mut past) = (0.0f32, 0.0f32);
    for frame in 0..(3.0 * hz) as usize {
        let time = frame as f32 * dt;
        let head = look_deg.to_radians() * ((time - 1.0) / 0.25).clamp(0.0, 1.0);
        let facing = yaw.update(
            &YawInput {
                head_yaw: head,
                head_pitch: 0.0,
                hands: None,
                moving: true,
                dt,
            },
            &YawTuning::new(),
        );
        let travel = if by_head { head } else { 0.0 };
        let velocity = velocity(travel, 5.5);
        root += Vec3::new(velocity.x, 0.0, velocity.y) * dt;
        let out = gait.advance(
            &GaitFrame {
                dt_s: dt,
                root,
                velocity,
                facing,
                head,
                capped: None,
                clip_ankles: [root - Vec3::X * 0.12, root + Vec3::X * 0.12],
                legs: None,
                held: None,
                ground: [None; 2],
                hold_at_stop: false,
            },
            &tuning,
        );
        furthest = furthest.max(out.legs.to_degrees());
        past = past.max((out.legs - travel).to_degrees());
    }
    (furthest, past)
}

#[test_case(20.0)]
#[test_case(30.0)]
#[test_case(45.0)]
#[test_case(60.0)]
fn a_glance_on_a_walk_does_not_swing_the_legs_past_the_travel(look_deg: f32) {
    for hz in [30.0, 90.0] {
        let (furthest, past) = glance(hz, look_deg, true);
        assert!(
            furthest <= look_deg + 1.0,
            "{furthest} for a {look_deg} look"
        );
        assert!(past <= 1.0, "{past} past the travel");
        // With the travel keeping its way, the body turns over legs that do not move.
        let (furthest, _) = glance(hz, look_deg, false);
        assert!(furthest <= 1.0, "{furthest} with the travel straight on");
    }
}

#[test]
fn turning_the_whole_view_carries_the_legs_with_it() {
    let tuning = tuning();
    let mut gait = StickGait::new();
    let mut root = Vec3::ZERO;
    for frame in 0..90 {
        let heading = (120.0 * frame as f32 / 30.0).to_radians();
        let velocity = velocity(heading, 5.5);
        root += Vec3::new(velocity.x, 0.0, velocity.y) / 30.0;
        let out = gait.advance(
            &GaitFrame {
                dt_s: 1.0 / 30.0,
                root,
                velocity,
                facing: wrap(heading),
                head: wrap(heading),
                capped: None,
                clip_ankles: [root - Vec3::X * 0.12, root + Vec3::X * 0.12],
                legs: None,
                held: None,
                ground: [None; 2],
                hold_at_stop: false,
            },
            &tuning,
        );
        assert!(
            out.clip_turn.abs() < 1.0f32.to_radians(),
            "the legs trail by {} degrees",
            out.clip_turn.to_degrees()
        );
    }
}

#[test]
fn a_glance_on_a_sideways_run_keeps_the_legs_on_the_travel() {
    // The stick held square to the left at a run, by the head's heading; the head looks a further
    // 40 degrees left, so the travel stands 130 degrees off a facing that has not followed.
    let tuning = tuning();
    let mut gait = StickGait::new();
    let mut root = Vec3::ZERO;
    let cap = BackwardCap::new();
    let mut least = f32::INFINITY;
    for frame in 0..90 {
        let head = 40.0f32.to_radians() * ((frame as f32 / 30.0 - 1.0) / 0.25).clamp(0.0, 1.0);
        let travel = head + PI / 2.0;
        assert_eq!(cap.capped(5.5, travel - head), 5.5);
        let velocity = velocity(travel, 5.5);
        root += Vec3::new(velocity.x, 0.0, velocity.y) / 30.0;
        let out = gait.advance(
            &GaitFrame {
                dt_s: 1.0 / 30.0,
                root,
                velocity,
                facing: 0.0,
                head,
                capped: Some(Capped {
                    cap,
                    stick_forward: head,
                }),
                clip_ankles: [root - Vec3::X * 0.12, root + Vec3::X * 0.12],
                legs: None,
                held: None,
                ground: [None; 2],
                hold_at_stop: false,
            },
            &tuning,
        );
        if frame > 20 {
            least = least.min(out.clip_turn.to_degrees());
        }
    }
    assert!(
        least >= tuning.run_reach_deg - 1.0,
        "the legs swung back to {least} degrees"
    );
}

#[test]
fn stepping_onto_another_support_leaves_the_feet_where_they_are() {
    let strode = |carried: bool| {
        let tuning = tuning();
        let mut gait = StickGait::new();
        // A deck turned and set off from the world, both at rest.
        let deck =
            Mat4::from_rotation_translation(Quat::from_rotation_y(0.7), Vec3::new(4.0, 0.0, -3.0));
        let turn = -0.7;
        let to_deck = deck.inverse();
        let mut root = Vec3::ZERO;
        let mut feet = Vec::new();
        for frame in 0..120 {
            let on_deck = carried && frame >= 60;
            if carried && frame == 60 {
                gait.carry(&to_deck, turn);
            }
            let heading = 0.9 * PI;
            let travel = velocity(heading, 1.4);
            root += Vec3::new(travel.x, 0.0, travel.y) / 30.0;
            let (into, by) = if on_deck {
                (to_deck, turn)
            } else {
                (Mat4::IDENTITY, 0.0)
            };
            let at = |p: Vec3| into.transform_point3(p);
            let out = gait.advance(
                &GaitFrame {
                    dt_s: 1.0 / 30.0,
                    root: at(root),
                    velocity: velocity(heading + by, 1.4),
                    facing: by,
                    head: by,
                    capped: None,
                    clip_ankles: [-0.12, 0.12].map(|x| at(root + Vec3::X * x)),
                    legs: None,
                    held: None,
                    ground: [None; 2],
                    hold_at_stop: false,
                },
                &tuning,
            );
            feet.push(
                out.ankles
                    .map(|ankle| into.inverse().transform_point3(ankle)),
            );
        }
        feet
    };
    for (frame, (still, carried)) in strode(false).iter().zip(strode(true)).enumerate() {
        for side in Side::BOTH {
            let i = side.index();
            let moved = still[i].distance(carried[i]);
            assert!(moved < 1.0e-3, "a foot moved {moved} at frame {frame}");
        }
    }
}

proptest! {
    #[test]
    fn a_planted_foot_is_always_within_its_leg(
        travel in -PI..PI,
        speed in 0.3f32..3.4,
        hip_m in 0.82f32..0.96,
        slow in proptest::bool::ANY,
    ) {
        let hz = if slow { 30.0 } else { 90.0 };
        let cap = BackwardCap::new();
        let strode = stride(hz, 4.0, 0.0, hip_m, &|_| (travel, cap.capped(speed, travel)));
        prop_assert!(strode.beyond_m <= 0.0, "{} m past the leg", strode.beyond_m);
    }
}
