use std::time::{Duration, Instant};

use glam::{Mat4, Quat};

use super::*;
use crate::controllers::weapons::{
    c4::{
        tuning::{CHARGE_CENTRE_M, CHARGE_TOP_M},
        weapon::{held_matrix, settle_detonation},
    },
    in_hand::away_from_palm,
};

fn fresh() -> State {
    State {
        stage: Stage::Idle,
        primed: None,
        thrown: [false; 2],
        status: C4Status::default(),
        grips: [None; 2],
        detonation: None,
        was_detonating: false,
        in_flight: None,
        held_since: None,
        held_since_s: None,
        stick: None,
        preview: None,
        wheel: None,
        placed: PlacedState::NEW,
        detonator: Detonator::NONE,
        act: None,
    }
}

#[test]
fn a_started_detonation_is_credited_to_the_request_or_the_game() {
    let mut state = fresh();
    state.detonation = Some(PendingDetonation {
        source: DetonationSource::Detonator,
        remaining_s: C4.get().detonation.timeout_s,
    });
    settle_detonation(&mut state, true, 3, 0.03);
    assert_eq!(
        state.status.last_detonation,
        Some(Detonation {
            source: DetonationSource::Detonator,
            started: true,
            charges: 3,
        })
    );
    assert!(state.detonation.is_none() && !state.status.detonation_pending);
    settle_detonation(&mut state, true, 2, 0.03);
    assert_eq!(
        state.status.last_detonation.map(|d| d.source),
        Some(DetonationSource::GameInput)
    );
    assert_eq!(state.status.detonations, 2);
}

#[test]
fn an_unanswered_request_times_out() {
    let mut state = fresh();
    state.detonation = Some(PendingDetonation {
        source: DetonationSource::Detonator,
        remaining_s: C4.get().detonation.timeout_s,
    });
    settle_detonation(&mut state, false, 1, 0.1);
    assert!(state.status.detonation_pending);
    for _ in 0..10 {
        settle_detonation(&mut state, false, 1, 0.1);
    }
    assert!(!state.status.detonation_pending);
    assert_eq!(
        state.status.last_detonation,
        Some(Detonation {
            source: DetonationSource::Detonator,
            started: false,
            charges: 1,
        })
    );
    assert_eq!(state.status.detonations, 0);
}

#[test]
fn a_detonation_stays_in_flight_until_its_charges_go_off() {
    assert_eq!(InFlight::start(0), None);
    let started = InFlight::start(2).unwrap();
    // The act has not scheduled them yet, so both still count as placed.
    let held = started.step(2, 0.3).unwrap();
    let one_left = held.step(1, 0.3).unwrap();
    assert_eq!(one_left.lowest, 1);
    assert_eq!(one_left.step(0, 0.1), None);
}

#[test]
fn a_charge_placed_mid_detonation_ends_it() {
    let one_left = InFlight::start(2).unwrap().step(1, 0.2).unwrap();
    assert_eq!(one_left.step(2, 0.1), None);
}

#[test]
fn a_detonation_whose_charges_outlast_the_limit_is_over() {
    let mut flight = InFlight::start(1);
    let mut steps = 0;
    while let Some(f) = flight {
        flight = f.step(1, 0.1);
        steps += 1;
        assert!(steps < 100);
    }
    assert!((steps as f32 * 0.1 - C4.get().detonation.in_flight_s).abs() < 0.15);
}

#[test]
fn the_held_charge_lies_flat_on_the_palm_with_its_sticking_face_out() {
    for hand in Hand::BOTH {
        let local = hold_local(hand, C4.get());
        let away = away_from_palm(hand);
        // The top face's normal points back into the palm, so the sticking face looks out.
        assert!((local.orientation * Vec3::Y).abs_diff_eq(-away, 1e-5));
        // The top face sits just out of the palm, not in it.
        let top = local.position + local.orientation * Vec3::new(0.0, CHARGE_TOP_M, 0.0);
        assert!(top.dot(away) > 0.0 && top.dot(away) < 0.01, "{hand:?}");
    }
    let grip = Pose {
        position: Vec3::new(1.0, 2.0, 3.0),
        orientation: Quat::IDENTITY,
    };
    let m = Mat4::from(held_matrix(grip, hold_local(Hand::Right, C4.get())));
    let centre = m.transform_point3(CHARGE_CENTRE_M);
    // The middle of the brick is half its thickness up from the sticking face, the model's origin.
    let sticking_x = 1.0 + C4.get().hold.offset_m.x;
    assert!((centre.x - (sticking_x + CHARGE_TOP_M / 2.0)).abs() < 1e-5);
}

#[test]
fn one_detonator_is_drawn_in_the_hand_that_holds_it_else_in_the_hand_the_act_plays_for() {
    let now = Instant::now();
    let mut state = fresh();
    assert_eq!(state.detonator_drawn_in(), None);
    // Asked for but not playing, the act shows nothing.
    state.act = Some(Act::asked_by(Hand::Left));
    assert_eq!(state.detonator_drawn_in(), None);
    state.act = act::step(
        state.act,
        true,
        true,
        false,
        now,
        C4.get().detonation.act_start_s,
    )
    .0;
    assert_eq!(state.detonator_drawn_in(), Some(Hand::Left));
    // A detonator already in a hand is the one drawn, in that hand, whichever hand pressed.
    state.detonator.take(Hand::Right, ButtonControl::default());
    assert_eq!(state.detonator_drawn_in(), Some(Hand::Right));
    state.act = None;
    assert_eq!(state.detonator_drawn_in(), Some(Hand::Right));
    state.detonator.put_back();
    assert_eq!(state.detonator_drawn_in(), None);
}

#[test]
fn a_detonator_press_asks_for_an_act_in_the_pressing_hand() {
    let mut state = fresh();
    state.status.charges = Some((3, 5));
    state.status.may_detonate = true;
    let (hand, event) = state.press_detonator(Hand::Right);
    assert_eq!((hand, event), (Hand::Right, Event::DetonatorPress));
    assert_eq!(state.act, Some(Act::asked_by(Hand::Right)));
    // Refused presses ask for nothing.
    let mut none = fresh();
    none.status.charges = Some((0, 5));
    none.press_detonator(Hand::Left);
    assert_eq!(none.act, None);
}

#[test]
fn an_accepted_detonation_keeps_the_pressing_hand_until_playback_begins() {
    let now = Instant::now();
    let timeout_s = C4.get().detonation.act_start_s;
    let mut state = fresh();
    state.status.charges = Some((2, 5));
    state.status.may_detonate = true;
    state.press_detonator(Hand::Left);
    // The weapon accepts the request: the latch rises and the pending request is settled.
    settle_detonation(&mut state, true, 2, 0.016);
    assert!(state.detonation.is_none());
    let (act, change) = act::step(state.act, false, false, true, now, timeout_s);
    state.act = act;
    assert_eq!(change, None);
    assert_eq!(state.act.map(|act| act.hand), Some(Hand::Left));
    // Playback begins later: the pressing hand is still known and the detonator is drawn there.
    let (act, change) = act::step(
        state.act,
        true,
        false,
        false,
        now + Duration::from_millis(100),
        timeout_s,
    );
    state.act = act;
    assert_eq!(change, Some(act::Change::Began));
    assert_eq!(state.detonator_drawn_in(), Some(Hand::Left));
}
