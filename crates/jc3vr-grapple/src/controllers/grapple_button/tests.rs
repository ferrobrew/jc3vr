use super::*;
use crate::grapple::tuning::GrappleButtonTuning;

#[test]
fn snatch_consumes_cancelled_press_and_release_until_observed_neutral() {
    let mut g = GrappleButton::new();
    assert!(g.claim_snatch(PRESS, true));
    assert_eq!(
        g.current_permissions(TETHERS),
        GrapplePermissions::default()
    );
    assert_eq!(
        g.step(tick(HELD, TETHERS)),
        GrappleOutput {
            gestures: true,
            ..Default::default()
        }
    );
    g.cancel();
    g.observe_snatch_neutral(UP, false);
    assert!(g.claim_snatch(HELD, false));
    assert_eq!(g.step(tick(RELEASE, TETHERS)).fire, None);
    g.observe_snatch_neutral(RELEASE, true);
    assert!(g.claim_snatch(UP, false));
    g.observe_snatch_neutral(UP, true);
    assert!(!g.claim_snatch(UP, false));
    assert!(!g.step(tick(PRESS, GrappleContext::default())).gestures);
}

#[test]
fn b_before_grip_and_pending_ordinary_gestures_cannot_be_claimed() {
    let mut g = GrappleButton::new();
    assert!(!g.step(tick(PRESS, GrappleContext::default())).gestures);
    assert!(!g.claim_snatch(HELD, true));
    assert!(!g.step(tick(RELEASE, GrappleContext::default())).gestures);
    let mut g = GrappleButton::new();
    g.step(tick(PRESS, TETHERS));
    assert!(!g.claim_snatch(PRESS, true));
}

const DT: f32 = 1.0 / 30.0;

fn button() -> &'static GrappleButtonTuning {
    &tuning::GRAPPLE.get().button
}
const UP: ButtonControl = ButtonControl {
    down: false,
    pressed: false,
    released: false,
};
const PRESS: ButtonControl = ButtonControl {
    down: true,
    pressed: true,
    released: false,
};
const HELD: ButtonControl = ButtonControl {
    down: true,
    pressed: false,
    released: false,
};
const RELEASE: ButtonControl = ButtonControl {
    down: false,
    pressed: false,
    released: true,
};
const TETHERS: GrappleContext = GrappleContext {
    tethers: true,
    line: false,
    aim_target: false,
    reeling: false,
    seated: false,
};

fn tick(button: ButtonControl, context: GrappleContext) -> GrappleTick {
    GrappleTick {
        button,
        context,
        yank: false,
        lock_yank: false,
        retarget: false,
        tether_swing: false,
        dt: DT,
    }
}

/// Run `buttons`, one a tick, and return each tick's output.
fn run(
    g: &mut GrappleButton,
    context: GrappleContext,
    buttons: &[ButtonControl],
) -> Vec<GrappleOutput> {
    buttons.iter().map(|&b| g.step(tick(b, context))).collect()
}

fn fires(out: &[GrappleOutput]) -> Vec<Want> {
    out.iter().filter_map(|o| o.fire).collect()
}

const ACTIONS: GrappleActions = GrappleActions {
    fire: &[Action::FIRE_GRAPPLE],
    release: &[Action::RELEASE_GRAPPLE],
};

fn apply(g: &mut GrappleButton, button: ButtonControl, context: GrappleContext) -> GrappleOutput {
    g.apply(tick(button, context), ACTIONS, &mut Vec::new())
}

fn hold(g: &mut GrappleButton, context: GrappleContext) -> GrappleOutput {
    apply(g, PRESS, context);
    let mut out = GrappleOutput::default();
    for _ in 0..(button().tap_s / DT).ceil() as usize + 2 {
        out = apply(g, HELD, context);
    }
    out
}

#[test]
fn current_permissions_follow_idle_and_tap_waiting_context_without_advancing() {
    for phase in [Phase::Idle, Phase::TapWaiting { waited_s: 0.1 }] {
        let g = GrappleButton {
            phase,
            ..Default::default()
        };
        for tethers in [false, true] {
            for aim_target in [false, true] {
                let context = GrappleContext {
                    tethers,
                    aim_target,
                    reeling: false,
                    seated: false,
                    line: false,
                };
                let expected = GrapplePermissions {
                    release: tethers,
                    tighten: tethers && !aim_target,
                    lock: false,
                };
                assert_eq!(g.current_permissions(context), expected);
                assert_eq!(g.current_permissions(context), expected);
                assert_eq!(g.phase, phase);
            }
        }
    }
}

#[test]
fn replacing_traversal_spends_the_grapple_until_release() {
    let mut g = GrappleButton::new();
    apply(&mut g, PRESS, TETHERS);
    g.spend();
    for button in [HELD, HELD, RELEASE] {
        let out = apply(&mut g, button, TETHERS);
        assert_eq!(out.fire, None);
        assert_eq!(out.tighten, None);
        assert!(!out.release);
        assert_eq!(out.lock, None);
        assert!(!g.physical_button_held(true));
    }
    g.observe_snatch_neutral(UP, true);
    apply(&mut g, UP, TETHERS);
    assert_eq!(g.phase, Phase::Idle);
    assert!(g.physical_button_held(true));
}

#[test]
fn traversal_consumption_survives_cancel_until_a_usable_neutral_sample() {
    let mut g = GrappleButton::new();
    g.spend();
    g.cancel();
    for button in [HELD, RELEASE, PRESS] {
        g.observe_snatch_neutral(button, true);
        assert!(!g.physical_button_held(true));
        assert_eq!(apply(&mut g, button, TETHERS).fire, None);
    }
    g.observe_snatch_neutral(UP, false);
    assert!(!g.physical_button_held(true));
    g.observe_snatch_neutral(UP, true);
    apply(&mut g, UP, TETHERS);
    assert!(g.physical_button_held(true));
}

#[test]
fn current_permissions_distinguish_a_new_tether_from_tightening() {
    let aimed = GrappleContext {
        aim_target: true,
        reeling: false,
        ..TETHERS
    };
    for context in [TETHERS, aimed] {
        let mut g = GrappleButton::new();
        apply(&mut g, PRESS, context);
        let permissions = g.current_permissions(context);
        assert!(permissions.release);
        assert_eq!(permissions.tighten, !context.aim_target);
        let mut out = GrappleOutput::default();
        for _ in 0..(button().tap_s / DT).ceil() as usize + 2 {
            out = apply(&mut g, HELD, context);
        }
        assert_eq!(out.tighten.is_some(), permissions.tighten);
        assert_eq!(out.fire, context.aim_target.then_some(Want::Hold(1.0)));
    }
}

#[test]
fn current_permissions_keep_an_active_tightening_hold_when_context_changes() {
    let mut g = GrappleButton::new();
    assert!(hold(&mut g, TETHERS).tighten.is_some());
    for tethers in [true, false] {
        let context = GrappleContext {
            tethers,
            aim_target: true,
            reeling: false,
            seated: false,
            line: false,
        };
        assert_eq!(
            g.current_permissions(context),
            GrapplePermissions {
                release: tethers,
                tighten: true,
                lock: false,
            }
        );
        assert!(apply(&mut g, HELD, context).tighten.is_some());
    }
}

#[test]
fn current_permissions_do_not_reclassify_an_active_new_tether_hold() {
    let mut g = GrappleButton::new();
    let aimed = GrappleContext {
        aim_target: true,
        reeling: false,
        ..TETHERS
    };
    assert_eq!(hold(&mut g, aimed).fire, Some(Want::Hold(1.0)));
    assert_eq!(
        g.current_permissions(TETHERS),
        GrapplePermissions {
            release: true,
            tighten: false,
            lock: false,
        }
    );
    let out = apply(&mut g, HELD, TETHERS);
    assert_eq!(out.fire, Some(Want::Hold(1.0)));
    assert!(out.tighten.is_none());
}

#[test]
fn current_permissions_keep_release_count_gated_independently_of_the_phase() {
    for phase in [
        Phase::Idle,
        Phase::TapWaiting { waited_s: 0.1 },
        Phase::Pressed {
            held_s: 0.0,
            second: false,
        },
        Phase::Firing,
        Phase::Tightening { held_s: 0.0 },
        Phase::Spent,
        Phase::Passing,
    ] {
        let g = GrappleButton {
            phase,
            ..Default::default()
        };
        for tethers in [false, true] {
            assert_eq!(
                g.current_permissions(GrappleContext {
                    tethers,
                    line: true,
                    aim_target: true,
                    reeling: false,
                    seated: false,
                })
                .release,
                tethers
            );
        }
    }
}

#[test]
fn current_permissions_match_the_double_tap_release_count_gate() {
    for tethers in [false, true] {
        let mut g = GrappleButton::new();
        apply(&mut g, PRESS, TETHERS);
        apply(&mut g, RELEASE, TETHERS);
        apply(&mut g, PRESS, TETHERS);
        let context = GrappleContext {
            tethers,
            aim_target: true,
            reeling: false,
            seated: false,
            line: false,
        };
        let permissions = g.current_permissions(context);
        assert_eq!(apply(&mut g, RELEASE, context).release, permissions.release);
    }
}

#[test]
fn with_nothing_attached_the_button_passes_through() {
    let mut g = GrappleButton::new();
    let out = run(
        &mut g,
        GrappleContext::default(),
        &[PRESS, HELD, HELD, RELEASE, UP],
    );
    assert!(out.iter().all(|o| !o.gestures), "{out:?}");
    assert!(fires(&out).is_empty());
}

#[test]
fn with_tethers_a_tap_fires_once_no_second_tap_follows() {
    let mut g = GrappleButton::new();
    let out = run(&mut g, TETHERS, &[PRESS, RELEASE]);
    assert!(fires(&out).is_empty(), "it waits for a second tap");
    let wait = (button().double_tap_s / DT).ceil() as usize + 1;
    let out = run(&mut g, TETHERS, &vec![UP; wait]);
    assert_eq!(fires(&out), vec![Want::Click]);
    assert!(out.iter().all(|o| !o.release));
}

#[test]
fn a_double_tap_releases_every_tether_and_fires_nothing() {
    let mut g = GrappleButton::new();
    let out = run(&mut g, TETHERS, &[PRESS, RELEASE, UP, PRESS, RELEASE, UP]);
    assert_eq!(out.iter().filter(|o| o.release).count(), 1);
    let wait = (button().double_tap_s / DT).ceil() as usize + 1;
    let later = run(&mut g, TETHERS, &vec![UP; wait]);
    assert!(fires(&out).is_empty() && fires(&later).is_empty());
}

#[test]
fn a_hold_on_a_target_is_the_games_tether_hold() {
    let mut g = GrappleButton::new();
    let aimed = GrappleContext {
        aim_target: true,
        reeling: false,
        ..TETHERS
    };
    let hold = (button().tap_s / DT).ceil() as usize + 2;
    let mut buttons = vec![PRESS];
    buttons.extend(vec![HELD; hold]);
    let out = run(&mut g, aimed, &buttons);
    assert!(fires(&out).iter().all(|w| *w == Want::Hold(1.0)));
    assert!(!fires(&out).is_empty());
    assert!(out.iter().all(|o| o.tighten.is_none()));
    // Letting go ends the hold, which the game reads as the tether's second end.
    let out = run(&mut g, aimed, &[RELEASE, UP]);
    assert!(fires(&out).is_empty());
}

#[test]
fn a_hold_with_nothing_new_under_the_aim_tightens_and_ramps() {
    let mut g = GrappleButton::new();
    let hold =
        (button().tap_s / DT).ceil() as usize + (button().tighten_ramp_s / DT).ceil() as usize + 4;
    let mut buttons = vec![PRESS];
    buttons.extend(vec![HELD; hold]);
    let out = run(&mut g, TETHERS, &buttons);
    let tighten: Vec<f32> = out.iter().filter_map(|o| o.tighten).collect();
    assert!(!tighten.is_empty());
    assert!((tighten[0] - button().tighten_start).abs() < 1e-6);
    assert!(tighten.windows(2).all(|w| w[1] >= w[0]), "it ramps up");
    assert!((tighten.last().unwrap() - button().tighten_held).abs() < 1e-6);
    assert!(fires(&out).is_empty(), "a tightening hold fires nothing");
    let out = run(&mut g, TETHERS, &[RELEASE]);
    assert!(out[0].tighten.is_none());
    assert!(!g.holding());
}

#[test]
fn a_sharp_pull_while_held_zips_along_a_line() {
    let mut g = GrappleButton::new();
    let line = GrappleContext {
        line: true,
        ..GrappleContext::default()
    };
    run(&mut g, line, &[PRESS]);
    assert!(g.holding());
    let out = g.step(GrappleTick {
        yank: true,
        ..tick(HELD, line)
    });
    assert_eq!(out.fire, Some(Want::Click));
    // The press is spent: holding on does not fire again, and letting go fires nothing.
    let out = run(&mut g, line, &[HELD, HELD, RELEASE, UP]);
    assert!(fires(&out).is_empty());
}

const REELING: GrappleContext = GrappleContext {
    tethers: false,
    line: false,
    aim_target: false,
    reeling: true,
    seated: false,
};

fn locks(out: &[GrappleOutput]) -> Vec<LockButton> {
    out.iter().filter_map(|o| o.lock).collect()
}

#[test]
fn a_press_during_the_reel_locks_at_once_and_holds_the_fire_back() {
    let mut g = GrappleButton::new();
    let out = run(&mut g, REELING, &[PRESS, HELD, HELD]);
    assert_eq!(
        locks(&out),
        vec![LockButton::Pressed, LockButton::Held, LockButton::Held]
    );
    assert!(out.iter().all(|o| o.gestures && o.fire.is_none()));
}

#[test]
fn a_press_that_reached_the_game_just_before_the_reel_is_the_locks_once_it_reels() {
    // A tap fires, and a press to swing that lands a tick before the hook enters the reel goes to the
    // game, so the lock never hears it.
    let mut g = GrappleButton::new();
    assert!(!g.step(tick(PRESS, GrappleContext::default())).gestures);
    let out = run(&mut g, REELING, &[HELD, HELD]);
    assert_eq!(locks(&out), vec![LockButton::Pressed, LockButton::Held]);
    assert!(
        out.iter().all(|o| o.gestures && o.fire.is_none()),
        "the game sees the press come up"
    );
    let out = run(&mut g, REELING, &[RELEASE, UP]);
    assert_eq!(locks(&out), vec![LockButton::Tapped]);
    assert!(fires(&out).is_empty());
}

#[test]
fn a_press_held_to_the_game_without_a_reel_stays_the_games() {
    let mut g = GrappleButton::new();
    let out = run(
        &mut g,
        GrappleContext::default(),
        &[PRESS, HELD, HELD, RELEASE],
    );
    assert!(locks(&out).is_empty());
    assert!(out.iter().all(|o| !o.gestures));
}

#[test]
fn the_press_locks_at_once_and_the_release_choice_follows_the_tap_window() {
    let mut g = GrappleButton::new();
    assert_eq!(g.step(tick(PRESS, REELING)).lock, Some(LockButton::Pressed));
    assert_eq!(g.step(tick(HELD, REELING)).lock, Some(LockButton::Held));
    assert_eq!(
        g.step(tick(RELEASE, REELING)).lock,
        Some(LockButton::Tapped)
    );

    let mut g = GrappleButton::new();
    assert_eq!(g.step(tick(PRESS, REELING)).lock, Some(LockButton::Pressed));
    for _ in 0..(button().tap_s / DT).ceil() as usize + 1 {
        assert_eq!(g.step(tick(HELD, REELING)).lock, Some(LockButton::Held));
    }
    assert_eq!(g.step(tick(RELEASE, REELING)).lock, Some(LockButton::LetGo));
}

#[test]
fn a_quick_release_aimed_at_a_new_target_fires_again_from_the_reel() {
    let mut g = GrappleButton::new();
    g.step(tick(PRESS, REELING));
    g.step(tick(HELD, REELING));
    let out = g.step(GrappleTick {
        retarget: true,
        ..tick(RELEASE, REELING)
    });
    assert_eq!(out.lock, Some(LockButton::Tapped));
    assert_eq!(out.fire, Some(Want::Click));
}

#[test]
fn a_quick_release_locks_at_the_press_and_unlocks_without_firing() {
    let mut g = GrappleButton::new();
    let out = run(&mut g, REELING, &[PRESS, HELD, RELEASE, UP]);
    assert_eq!(
        locks(&out),
        vec![LockButton::Pressed, LockButton::Held, LockButton::Tapped]
    );
    assert!(
        fires(&out).is_empty(),
        "a tap on the attached line never re-fires"
    );
    assert!(!g.holding());
}

#[test]
fn a_chained_swing_locks_on_each_press_at_once() {
    let mut g = GrappleButton::new();
    let out = run(&mut g, REELING, &[PRESS, HELD, RELEASE, UP, PRESS]);
    assert_eq!(
        locks(&out),
        vec![
            LockButton::Pressed,
            LockButton::Held,
            LockButton::Tapped,
            LockButton::Pressed
        ]
    );
    assert!(
        fires(&out).is_empty(),
        "the attached line is never re-fired"
    );
}

#[test]
fn a_tap_waiting_when_the_line_attaches_is_not_fired() {
    let mut g = GrappleButton::new();
    run(&mut g, TETHERS, &[PRESS, RELEASE]);
    let out = run(&mut g, REELING, &[PRESS, HELD]);
    assert_eq!(out[0].lock, Some(LockButton::Pressed));
    assert!(
        fires(&out).is_empty(),
        "the waiting tap is dropped, not fired onto the line"
    );
}

#[test]
fn a_long_hold_lets_go_of_the_line_on_release_and_fires_nothing() {
    let mut g = GrappleButton::new();
    let mut buttons = vec![PRESS];
    buttons.extend(vec![HELD; (button().tap_s / DT).ceil() as usize + 2]);
    buttons.extend([RELEASE, UP]);
    let out = run(&mut g, REELING, &buttons);
    assert_eq!(locks(&out).last(), Some(&LockButton::LetGo));
    assert!(fires(&out).is_empty());
}

#[test]
fn a_yank_while_locked_spends_the_press() {
    // The lock hears the yank itself; the button only stops asking anything of it.
    let mut g = GrappleButton::new();
    run(&mut g, REELING, &[PRESS]);
    let out = g.step(GrappleTick {
        lock_yank: true,
        retarget: false,
        ..tick(HELD, REELING)
    });
    assert_eq!(out.lock, None);
    let out = run(&mut g, REELING, &[HELD, RELEASE, UP]);
    assert!(locks(&out).is_empty());
    assert!(fires(&out).is_empty(), "a quick yank never re-fires");
}

#[test]
fn the_lock_outlasts_the_reel_until_the_button_comes_up() {
    // The reel ending under the lock (a landing, a break) does not hand the held button back.
    let mut g = GrappleButton::new();
    run(&mut g, REELING, &[PRESS]);
    let mut buttons = vec![HELD; (button().tap_s / DT).ceil() as usize + 2];
    buttons.push(RELEASE);
    let out = run(&mut g, GrappleContext::default(), &buttons);
    assert_eq!(locks(&out).last(), Some(&LockButton::LetGo));
    assert!(fires(&out).is_empty());
}

#[test]
fn a_hold_begun_after_the_fire_tap_is_the_locks_and_lets_go_on_release() {
    // The recorded sequence: a tap fires with nothing attached and reaches the game; the hook
    // then reels in (the wind-up first), and a second press held through the reel is the
    // lock's, never the game's dual tether hold, and its release lets go of the line.
    let mut g = GrappleButton::new();
    let fire = run(
        &mut g,
        GrappleContext::default(),
        &[PRESS, HELD, RELEASE, UP],
    );
    assert!(fire.iter().all(|o| !o.gestures));
    let mut buttons = vec![UP, UP, PRESS];
    buttons.extend(vec![HELD; (button().tap_s / DT).ceil() as usize + 10]);
    buttons.extend([RELEASE, UP]);
    let out = run(&mut g, REELING, &buttons);
    assert!(out.iter().all(|o| o.gestures));
    assert!(fires(&out).is_empty(), "the game never sees the held press");
    let locks = locks(&out);
    assert_eq!(locks.first(), Some(&LockButton::Pressed));
    assert_eq!(locks.last(), Some(&LockButton::LetGo));
    assert!(
        locks[1..locks.len() - 1]
            .iter()
            .all(|l| *l == LockButton::Held)
    );
}

const SEATED: GrappleContext = GrappleContext {
    tethers: false,
    line: false,
    aim_target: false,
    reeling: false,
    seated: true,
};

fn seat_fires(out: &[GrappleOutput]) -> usize {
    out.iter().filter(|o| o.seat_fire.is_some()).count()
}

#[test]
fn in_a_seat_a_press_fires_the_seat_grapple_and_the_game_sees_nothing() {
    let mut g = GrappleButton::new();
    let out = run(&mut g, SEATED, &[PRESS, HELD, HELD, RELEASE, UP]);
    assert_eq!(seat_fires(&out), 1);
    assert!(out[0].seat_fire.is_some(), "the press fires at once");
    assert!(out.iter().all(|o| o.gestures && o.fire.is_none()));
    assert!(!g.holding());
}

#[test]
fn in_a_seat_an_attached_line_hold_fires_once_at_the_threshold() {
    let attached = GrappleContext {
        line: true,
        ..SEATED
    };
    let mut g = GrappleButton::new();
    let first = g.step(tick(PRESS, attached));
    assert!(first.seat_fire.is_none());
    let threshold = g.step(GrappleTick {
        dt: button().tap_s,
        ..tick(HELD, attached)
    });
    assert_eq!(threshold.seat_fire, Some(SeatRequest::Hold));
    assert_eq!(threshold.fire, None);
    let rest = run(&mut g, attached, &[HELD, HELD, RELEASE, UP]);
    assert_eq!(seat_fires(&rest), 0);
    assert!(
        rest.iter()
            .all(|out| out.fire.is_none() && out.lock.is_none())
    );
}

#[test]
fn in_a_seat_with_tethers_the_double_tap_still_releases_and_a_tap_fires_the_seat_grapple() {
    let tethered = GrappleContext {
        tethers: true,
        ..SEATED
    };
    let mut g = GrappleButton::new();
    let out = run(&mut g, tethered, &[PRESS, RELEASE, PRESS, RELEASE, UP]);
    assert!(out.iter().any(|o| o.release));
    assert_eq!(seat_fires(&out), 0);
    let mut g = GrappleButton::new();
    let mut buttons = vec![PRESS, RELEASE];
    buttons.extend(vec![UP; (button().double_tap_s / DT).ceil() as usize + 1]);
    let out = run(&mut g, tethered, &buttons);
    assert_eq!(seat_fires(&out), 1);
    assert!(out.iter().all(|o| o.fire.is_none()));
}

#[test]
fn in_a_seat_a_hold_on_tethers_still_tightens() {
    let tethered = GrappleContext {
        tethers: true,
        ..SEATED
    };
    let mut g = GrappleButton::new();
    let out = hold(&mut g, tethered);
    assert!(out.tighten.is_some());
    assert!(out.seat_fire.is_none() && out.fire.is_none());
}

#[test]
fn without_a_reel_the_press_never_locks() {
    let mut g = GrappleButton::new();
    let out = run(&mut g, GrappleContext::default(), &[PRESS, HELD, RELEASE]);
    assert!(locks(&out).is_empty());
    let line = GrappleContext {
        line: true,
        ..GrappleContext::default()
    };
    let mut g = GrappleButton::new();
    let out = run(&mut g, line, &[PRESS, HELD, RELEASE]);
    assert!(locks(&out).is_empty());
}

#[test]
fn a_tap_on_a_line_without_tethers_fires_at_once() {
    let mut g = GrappleButton::new();
    let line = GrappleContext {
        line: true,
        ..GrappleContext::default()
    };
    let out = run(&mut g, line, &[PRESS, RELEASE]);
    assert_eq!(fires(&out), vec![Want::Click]);
}

#[test]
fn the_gestures_replace_the_presses_writes() {
    let mut g = GrappleButton::new();
    let fire = Desired {
        target: Target::player(Action::FIRE_GRAPPLE),
        want: Want::Hold(1.0),
    };
    let other = Desired {
        target: Target::player(Action::JUMP),
        want: Want::Hold(1.0),
    };
    let actions = GrappleActions {
        fire: &[Action::FIRE_GRAPPLE],
        release: &[Action::RELEASE_GRAPPLE, Action::CANCEL],
    };
    let mut desired = vec![fire, other];
    g.apply(tick(PRESS, TETHERS), actions, &mut desired);
    assert_eq!(
        desired,
        vec![other],
        "the press waits, so the game sees nothing yet"
    );
    // A double tap clicks the release's actions.
    let mut desired = Vec::new();
    for button in [RELEASE, UP, PRESS, RELEASE] {
        desired.clear();
        g.apply(tick(button, TETHERS), actions, &mut desired);
    }
    let click = |action| Desired {
        target: Target::player(action),
        want: Want::Click,
    };
    assert_eq!(
        desired,
        vec![click(Action::RELEASE_GRAPPLE), click(Action::CANCEL)]
    );
    // With nothing attached the press reaches the game untouched.
    let mut g = GrappleButton::new();
    let mut desired = vec![fire, other];
    g.apply(
        tick(PRESS, GrappleContext::default()),
        actions,
        &mut desired,
    );
    assert_eq!(desired, vec![fire, other]);
}

#[test]
fn a_spent_press_ends_when_the_button_is_up_even_without_the_snatch() {
    let mut g = GrappleButton::new();
    g.spend();
    g.observe_snatch_neutral(UP, false);
    assert!(
        !g.physical_button_held(true),
        "still spent without a readable sample"
    );
    g.observe_spent_neutral(HELD, true);
    assert!(!g.physical_button_held(true), "still spent while held");
    g.observe_spent_neutral(UP, true);
    assert!(g.physical_button_held(true));
}

#[test]
fn the_lock_owns_the_button_while_reeling_so_tighten_is_not_offered_beside_it() {
    let reeling = GrappleContext {
        tethers: true,
        ..REELING
    };
    let mut g = GrappleButton::new();
    assert_eq!(
        g.current_permissions(reeling),
        GrapplePermissions {
            release: true,
            tighten: false,
            lock: true,
        }
    );
    g.step(tick(PRESS, reeling));
    assert_eq!(
        g.current_permissions(reeling),
        GrapplePermissions {
            release: true,
            tighten: false,
            lock: true,
        }
    );
    // The lock stays offered, as the way out, once the reel has ended under a held press.
    let ended = GrappleContext {
        reeling: false,
        ..reeling
    };
    assert!(g.current_permissions(ended).lock);
    g.step(tick(UP, ended));
    let permissions = g.current_permissions(ended);
    assert!(!permissions.lock);
    assert!(permissions.tighten);
}

#[test]
fn the_lock_is_never_offered_in_a_seat() {
    let seated = GrappleContext {
        seated: true,
        ..REELING
    };
    let g = GrappleButton::new();
    assert!(!g.current_permissions(seated).lock);
}

#[test]
fn a_jump_holding_a_tethers_first_end_stiffens_it_and_hands_the_button_to_the_lock() {
    let mut g = GrappleButton::new();
    // The hold fires the hook and reaches the game.
    let out = run(&mut g, GrappleContext::default(), &[PRESS, HELD, HELD]);
    assert!(out.iter().all(|o| !o.gestures), "{out:?}");
    // In the air with the first end on the wrist, the game sees the button come up and the lock
    // stiffens the line.
    let mut desired = vec![Desired {
        target: Target {
            map: MapKind::Player,
            action: Action::FIRE_GRAPPLE,
        },
        want: Want::Hold(1.0),
    }];
    let out = g.apply(
        GrappleTick {
            tether_swing: true,
            ..tick(HELD, GrappleContext::default())
        },
        ACTIONS,
        &mut desired,
    );
    assert!(out.gestures);
    assert_eq!(out.lock, Some(LockButton::Stiffen));
    assert_eq!(out.fire, None);
    assert!(desired.is_empty(), "the game's hold is lifted: {desired:?}");
    // The reel the game starts is the lock's, and the hold counts as past a tap: its release lets
    // go of the line rather than resuming the reel.
    assert_eq!(g.step(tick(HELD, REELING)).lock, Some(LockButton::Held));
    assert_eq!(g.step(tick(RELEASE, REELING)).lock, Some(LockButton::LetGo));
}

#[test]
fn a_hold_in_the_air_with_the_swing_off_stays_the_games() {
    let mut g = GrappleButton::new();
    let out = run(
        &mut g,
        GrappleContext::default(),
        &[PRESS, HELD, HELD, HELD],
    );
    assert!(out.iter().all(|o| !o.gestures && o.lock.is_none()));
}
