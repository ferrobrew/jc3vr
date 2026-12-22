//! The jump and the move stick while the hand climb holds the player: neither reaches the game, and
//! the jump's press goes to the climb.

use super::*;

const FALLING: Mode = Mode::Airborne(AirborneVariant::Falling);

/// Every game action the jump's virtual gamepad button drives.
const JUMPS: [Action; 4] = [JUMP, STUNT_JUMP, OPEN_PARACHUTE, BTN_A];

const MOVES: [Action; 5] = [MOVE_FORWARD, MOVE_BACKWARD, MOVE_LEFT, MOVE_RIGHT, MOVE_ALL];

/// A climb that takes the jump: hanging, or with a mantle to take.
const CLIMBING: ClimbHold = ClimbHold {
    climbing: true,
    jump_is_games: false,
};

/// Standing with a hand on something that offers no mantle.
const STANDING: ClimbHold = ClimbHold {
    climbing: true,
    jump_is_games: true,
};

fn held() -> ButtonControl {
    ButtonControl {
        down: true,
        ..Default::default()
    }
}

#[test]
fn a_jump_under_the_climb_goes_to_the_climb_and_not_the_game() {
    for mode in [ON_FOOT, FALLING] {
        let mut b = Bindings::new();
        b.set_climbing(CLIMBING);
        let step = b.sim_step(mode, &controls(Hand::Right, |dom, _| dom.a = down()), DT);
        assert_eq!(
            step.climb_jump,
            Some(ClimbPress::Climb),
            "{mode:?}: the press goes to the climb"
        );
        for action in JUMPS {
            assert_eq!(player(&step, action), None, "{mode:?} {action:?}");
        }
        // Held on: the climb took the press once, and the game still sees nothing.
        let step = b.sim_step(mode, &controls(Hand::Right, |dom, _| dom.a = held()), DT);
        assert_eq!(step.climb_jump, None);
        for action in JUMPS {
            assert_eq!(player(&step, action), None, "{mode:?} {action:?}");
        }
    }
}

#[test]
fn a_jump_held_from_the_climb_waits_for_its_release() {
    let mut b = Bindings::new();
    b.set_climbing(CLIMBING);
    let _ = b.sim_step(ON_FOOT, &controls(Hand::Right, |dom, _| dom.a = down()), DT);
    // The mantle lands, or the hands let go, with the button still down: no jump.
    b.set_climbing(ClimbHold::default());
    let step = b.sim_step(ON_FOOT, &controls(Hand::Right, |dom, _| dom.a = held()), DT);
    assert_eq!(step.climb_jump, None);
    assert_eq!(player(&step, JUMP), None);
    let step = b.sim_step(FALLING, &controls(Hand::Right, |dom, _| dom.a = held()), DT);
    assert_eq!(player(&step, OPEN_PARACHUTE), None);
    // Released off the climb, a fresh press jumps.
    let _ = b.sim_step(ON_FOOT, &controls(Hand::Right, |dom, _| dom.a = up()), DT);
    let step = b.sim_step(ON_FOOT, &controls(Hand::Right, |dom, _| dom.a = down()), DT);
    assert_eq!(step.climb_jump, None);
    assert_eq!(player(&step, JUMP), Some(Want::Hold(1.0)));
}

#[test]
fn a_jump_released_on_the_wall_jumps_at_once_off_it() {
    let mut b = Bindings::new();
    b.set_climbing(CLIMBING);
    let _ = b.sim_step(ON_FOOT, &controls(Hand::Right, |dom, _| dom.a = down()), DT);
    let _ = b.sim_step(ON_FOOT, &controls(Hand::Right, |dom, _| dom.a = up()), DT);
    b.set_climbing(ClimbHold::default());
    let step = b.sim_step(ON_FOOT, &controls(Hand::Right, |dom, _| dom.a = down()), DT);
    assert_eq!(player(&step, JUMP), Some(Want::Hold(1.0)));
}

#[test]
fn a_jump_masked_under_the_climb_waits_for_a_release_after_it() {
    let mut b = Bindings::new();
    b.set_climbing(CLIMBING);
    let mut c = controls(Hand::Right, |dom, _| dom.a = held());
    c.masked_inputs[Hand::Right.index()] = PhysicalSet::of(Physical::LowerFace);
    let step = b.sim_step(ON_FOOT, &c, DT);
    assert_eq!(step.climb_jump, None);
    // Unmasked off the climb while still held: the press began under it, so it must not jump.
    b.set_climbing(ClimbHold::default());
    c.masked_inputs = [PhysicalSet::EMPTY; 2];
    let step = b.sim_step(ON_FOOT, &c, DT);
    assert_eq!(player(&step, JUMP), None);
    c.hands[Hand::Right.index()].a = up();
    let _ = b.sim_step(ON_FOOT, &c, DT);
    c.hands[Hand::Right.index()].a = down();
    let step = b.sim_step(ON_FOOT, &c, DT);
    assert_eq!(player(&step, JUMP), Some(Want::Hold(1.0)));
}

#[test]
fn the_move_stick_is_held_back_under_the_climb_and_the_turn_is_not() {
    let c = controls(Hand::Right, |dom, off| {
        off.stick = Vec2::new(0.3, 0.9);
        dom.stick_raw = Vec2::new(0.8, 0.0);
        dom.stick = Vec2::new(0.76, 0.0);
    });
    for mode in [ON_FOOT, FALLING] {
        let mut b = Bindings::new();
        let free = b.sim_step(mode, &c, DT);
        assert!(
            player(&free, MOVE_FORWARD).is_some(),
            "{mode:?}: the stick walks off the climb"
        );
        b.set_climbing(CLIMBING);
        let climbing = b.sim_step(mode, &c, DT);
        for action in MOVES {
            assert_eq!(player(&climbing, action), None, "{mode:?} {action:?}");
        }
        assert_eq!(climbing.body_turn, free.body_turn, "{mode:?}");
        // Off the climb the stick reaches the game at once.
        b.set_climbing(ClimbHold::default());
        let after = b.sim_step(mode, &c, DT);
        assert_eq!(
            player(&after, MOVE_FORWARD),
            player(&free, MOVE_FORWARD),
            "{mode:?}"
        );
    }
}

#[test]
fn a_jump_that_pushes_off_a_wall_falls_with_the_stick_live_and_waits_for_a_fresh_press() {
    let pressed = |a: ButtonControl| {
        controls(Hand::Right, move |dom, off| {
            off.stick = Vec2::new(0.0, 0.9);
            dom.a = a;
        })
    };
    let mut b = Bindings::new();
    b.set_climbing(CLIMBING);
    // With only a wall in hand the press goes to the climb, which pushes off it.
    let step = b.sim_step(ON_FOOT, &pressed(down()), DT);
    assert_eq!(step.climb_jump, Some(ClimbPress::Climb));
    // The climb lets go on its next step and the game starts its fall, the button still down:
    // neither the jump nor the parachute, and the stick steers the fall at once.
    b.set_climbing(ClimbHold::default());
    let step = b.sim_step(FALLING, &pressed(held()), DT);
    assert_eq!(step.climb_jump, None);
    for action in JUMPS {
        assert_eq!(player(&step, action), None, "{action:?}");
    }
    assert!(
        player(&step, MOVE_FORWARD).is_some(),
        "the stick reaches the fall"
    );
    // Released in the fall, a fresh press opens the parachute.
    let _ = b.sim_step(FALLING, &pressed(up()), DT);
    let step = b.sim_step(FALLING, &pressed(down()), DT);
    assert_eq!(player(&step, OPEN_PARACHUTE), Some(Want::Hold(1.0)));
}

#[test]
fn a_jump_pressed_standing_with_nothing_to_mantle_is_the_games() {
    let mut b = Bindings::new();
    b.set_climbing(STANDING);
    let step = b.sim_step(ON_FOOT, &controls(Hand::Right, |dom, _| dom.a = down()), DT);
    assert_eq!(step.climb_jump, Some(ClimbPress::Game));
    assert_eq!(player(&step, JUMP), Some(Want::Hold(1.0)));
    // The hands let go for it, and the press stays the game's while it is held.
    b.set_climbing(ClimbHold::default());
    let step = b.sim_step(ON_FOOT, &controls(Hand::Right, |dom, _| dom.a = held()), DT);
    assert_eq!(player(&step, JUMP), Some(Want::Hold(1.0)));
}

#[test]
fn a_jump_the_climb_took_does_not_become_the_games_when_the_feet_come_to_stand() {
    let mut b = Bindings::new();
    b.set_climbing(CLIMBING);
    let _ = b.sim_step(ON_FOOT, &controls(Hand::Right, |dom, _| dom.a = down()), DT);
    b.set_climbing(STANDING);
    let step = b.sim_step(ON_FOOT, &controls(Hand::Right, |dom, _| dom.a = held()), DT);
    assert_eq!(player(&step, JUMP), None);
    // Released and pressed again, it is.
    let _ = b.sim_step(ON_FOOT, &controls(Hand::Right, |dom, _| dom.a = up()), DT);
    let step = b.sim_step(ON_FOOT, &controls(Hand::Right, |dom, _| dom.a = down()), DT);
    assert_eq!(step.climb_jump, Some(ClimbPress::Game));
    assert_eq!(player(&step, JUMP), Some(Want::Hold(1.0)));
}
