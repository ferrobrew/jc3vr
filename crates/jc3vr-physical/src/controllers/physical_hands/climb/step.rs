//! The pre-simulation half of the hand climbing's tick: take and end the grips, and move the
//! player while a hand grips.

use body_rig::math::constants::GRAVITY_MPS2;
use glam::{Quat, Vec3};
use jc3gi::character::character::Character;
use jc3vr_body::controllers::physics::proxy;
use jc3vr_core::published::{Stamp, Step};
use jc3vr_input::{
    frame::Hand,
    motion::{ReleaseShape, shaped_release},
};
use jc3vr_view::headpose::teleport;

use crate::controllers::physical_hands::{
    climb::{
        engine,
        jump::PushOffTuning,
        native,
        solve::{
            Follow, MantleTuning, PullTuning, body_target, carried_turn, carry_velocity,
            climb_velocity, fling_carry, is_ledge, slope_follow, smooth_motion,
        },
        state::{Carry, Event, Grip, LOG_PERIOD, MantleStep, MantleTick, Request, STATE},
        tuning::CLIMB,
    },
    config::PHYSICAL_HANDS_CONFIG,
    physics::{self, drive::Goal},
    stunt,
};

/// The climb's part of the hand bodies' pre-simulation step: take and end the grips, and move the
/// player while a hand grips. `bodies` holds each acting hand body's pose, game space, `None` for
/// a hand whose body does not act this step. Returns where each gripping hand's body is held.
///
/// # Safety
///
/// The thread that steps the physics world, outside the step, after the characters' proxy
/// updates (the pre-simulation callback).
pub unsafe fn step(bodies: [Option<(Vec3, Quat)>; 2]) -> [Option<Goal>; 2] {
    let climb = &CLIMB.get().climb;
    let push_off = PushOffTuning {
        enabled: PHYSICAL_HANDS_CONFIG.query(|config| config.climb_push_off),
        out_mps: climb.push_off_out_mps,
        up_mps: climb.push_off_up_mps,
        min_face_level: climb.min_face_level,
    };
    let context = unsafe { engine::gate_context() };
    native::observe(context);
    let mut state = STATE.lock();
    state.stepped = Some(Stamp::now());
    let character = unsafe { Character::GetLocalPlayerCharacter() };
    let player =
        unsafe { character.as_ref() }.map(|c| (character as usize, c.m_PfxCharacter.px as usize));
    if state.player != player {
        state.requests = [None; 2];
        state.carry = None;
        state.drop_all("the local player's proxy changed");
        state.finish_climb();
        state.player = player;
    }
    // The game holds the player in a stunt position: it moves the player with the vehicle, so the
    // grips hold the hands where they took hold and move nothing. Grips taken before it did were
    // taken for a body it has since moved, so they let go.
    let held_by_game = stunt::game_holds();
    if held_by_game && !state.held_by_game {
        native::clear();
    }
    state.observe_movement_owner(held_by_game);
    let reason = if teleport::epoch() != state.epoch {
        state.epoch = teleport::epoch();
        Some("the player was teleported")
    } else if !climb.stale_after().holds(state.input_at, Stamp::now()) {
        Some("the hand input stopped publishing")
    } else if !climb
        .publish_window()
        .holds(state.published_step, Step::now())
    {
        Some("the hands stopped publishing")
    } else {
        None
    };
    if let Some(reason) = reason {
        native::clear();
        state.requests = [None; 2];
        state.carry = None;
        state.drop_all(reason);
        state.finish_climb();
        return [None; 2];
    }

    // SAFETY: forwarded from the caller.
    let place = unsafe { proxy::place() };
    // SAFETY: forwarded from the caller; the proxy's update ran before this callback, and found
    // this support afresh rather than the one the last step wrote.
    let support = unsafe { proxy::support() };
    let step_s = physics::step_seconds();
    let mantle_tuning = MantleTuning {
        start_m: climb.mantle_start_m,
        clearance_m: climb.mantle_clearance_m,
        forward_m: climb.mantle_forward_m,
        speed_mps: climb.mantle_speed_mps,
        min_speed_mps: climb.mantle_min_speed_mps,
        min_climb_m: climb.mantle_min_climb_m,
        land_past_m: climb.mantle_land_past_m,
        land_speed_mps: climb.mantle_land_speed_mps,
        arrived_m: climb.mantle_arrived_m,
        over_below_clearance_share: climb.mantle_over_below_clearance_share,
        landed_below_m: climb.mantle_landed_below_m,
        pull_start_m: climb.mantle_pull_start_m,
        pull_m: climb.mantle_pull_m,
        step_s,
    };
    let rig_epoch = state.rig_epoch;
    // While a hand already grips, the support the proxy finds is the one the climb writes, so it
    // says nothing about the player standing on what he climbs from.
    let standing = support.is_some() && state.grips.iter().all(Option::is_none);
    let mut released_by_grip = None;
    let drops_before = state.status.drops;
    for hand in Hand::BOTH {
        let i = hand.index();
        if state.grips[i].is_some_and(|g| !unsafe { g.body_holds() }) {
            state.drop_hand(hand, "the gripped body's identity changed");
            state.smoothed = Vec3::ZERO;
            state.smoothed_carry = Vec3::ZERO;
            released_by_grip = None;
        }
        match state.requests[i].take() {
            Some(Request::Grip(hold))
                if state.grips[i].is_none() && state.input_held[i] && unsafe { hold.valid() } =>
            {
                // SAFETY: forwarded from the caller.
                let frame = unsafe { engine::body_frame(hold.body) }
                    .filter(|f| engine::climbable(f, climb.min_moving_mass_kg));
                let grip = match (bodies[i], state.palms[i], place, frame) {
                    (Some(pin), Some(palm), Ok(place), Some(frame)) => Some(Grip {
                        hand,
                        ledge: is_ledge(
                            hold.normal.y,
                            hold.point.y,
                            place.feet.y,
                            standing,
                            climb.min_ledge_normal_y,
                            &mantle_tuning,
                        ),
                        hold,
                        body: place.body,
                        palm,
                        pin,
                        frame: (!frame.is_static).then_some(frame.transform),
                        rig_epoch,
                        missing_steps: 0,
                    }),
                    _ => None,
                };
                if let Some(grip) = grip {
                    tracing::info!(
                        hand = hand.label(),
                        body = hold.body,
                        moving = grip.frame.is_some(),
                        point = ?hold.point,
                        normal = ?hold.normal,
                        ledge = grip.ledge,
                        top_above_feet_m = place.map_or(f32::NAN, |p| hold.point.y - p.feet.y),
                        "hand climbing: a hand gripped the world"
                    );
                    state.grips[i] = Some(grip);
                    state.status.grips += 1;
                    state.status.moving_grips += u64::from(grip.frame.is_some());
                    state.events.push((hand, Event::Gripped));
                } else {
                    tracing::debug!(
                        hand = hand.label(),
                        body = hold.body,
                        has_body = bodies[i].is_some(),
                        "hand climbing: a grip found nothing to take"
                    );
                }
            }
            Some(Request::Release) if state.grips[i].take().is_some() => {
                released_by_grip = Some(hand);
                state.status.releases += 1;
                state.events.push((hand, Event::Released));
                tracing::debug!(hand = hand.label(), "hand climbing: a hand let go");
            }
            _ => {}
        }
        // A hand whose body stops acting for a step or two (a flicker of the mode, a dropped
        // tracking sample) keeps its grip; one that stays out lets go.
        if let Some(grip) = state.grips[i].as_mut() {
            grip.missing_steps = if bodies[i].is_some() {
                0
            } else {
                grip.missing_steps.saturating_add(1)
            };
            if grip.missing_steps > climb.max_stale_steps {
                state.drop_hand(hand, "the hand's body stopped acting");
            }
        }
        // The ground written for the proxy below must stay the body the hand took: a static body
        // of the world, or a moving body that still exists.
        // SAFETY: forwarded from the caller.
        if let Some(grip) = state.grips[i]
            && !unsafe { grip.body_holds() }
        {
            state.drop_hand(hand, "the gripped body is gone, or no longer static");
        }
    }

    if state.status.drops != drops_before {
        released_by_grip = None;
    }
    if !state.mantle_owner_valid(|hold| {
        (unsafe { hold.valid() })
            && (!hold.moving || unsafe { engine::body_frame(hold.body) }.is_some())
    }) {
        state.carry = None;
        state.drop_all("the mantle's body changed");
        state.finish_climb();
        return [None; 2];
    }
    if state.grips.iter().all(Option::is_none) {
        if let Some(hand) = released_by_grip
            && !held_by_game
            && state.climbing
        {
            let kept = shaped_release(
                state.smoothed,
                state.smoothed_carry,
                ReleaseShape {
                    scale: if state.mantle.is_none() {
                        climb.fling_scale
                    } else {
                        0.0
                    },
                    max_speed_mps: climb.max_fling_speed_mps,
                },
            );
            // SAFETY: forwarded from the caller.
            match unsafe { proxy::set_proxy_velocity(kept, step_s) } {
                Ok(()) => {
                    state.status.last_fling_mps = Some(kept.length());
                    state.carry = Some(Carry { kept, steps: 0 });
                    let share = fling_share(kept.length(), climb.max_fling_speed_mps);
                    state.events.push((hand, Event::Flung(share)));
                    tracing::info!(
                        speed_mps = kept.length(),
                        velocity = ?kept,
                        "hand climbing: let go of the world"
                    );
                }
                Err(e) => state.status.last_error = Some(e.to_string()),
            }
        } else if let Some(carry) = state.carry.filter(|_| !held_by_game) {
            // The game may take a fling's velocity back on the steps after the release, so the
            // fling keeps carrying the body as a throw for a moment, until it stands somewhere.
            let elapsed_s = (carry.steps + 1) as f32 * step_s;
            if support.is_some() || elapsed_s > climb.fling_carry_s {
                state.carry = None;
            } else {
                let velocity = fling_carry(carry.kept, elapsed_s, GRAVITY_MPS2);
                // SAFETY: forwarded from the caller.
                match unsafe { proxy::set_proxy_velocity(velocity, step_s) } {
                    Ok(()) => {
                        state.carry = Some(Carry {
                            steps: carry.steps + 1,
                            ..carry
                        })
                    }
                    Err(e) => {
                        state.status.last_error = Some(e.to_string());
                        state.carry = None;
                    }
                }
            }
        }
        state.finish_climb();
        return [None; 2];
    }
    state.carry = None;

    let place = match place {
        Ok(place) => place,
        Err(e) => {
            state.status.last_error = Some(e.to_string());
            state.drop_all("the player has no body to move");
            state.finish_climb();
            return [None; 2];
        }
    };
    if held_by_game {
        // SAFETY: forwarded from the caller.
        return unsafe { state.hold_only() };
    }
    if !state.climbing {
        state.climbing = true;
        state.smoothed = Vec3::ZERO;
        state.start_feet_y = place.feet.y;
        tracing::info!(feet = ?place.feet, "hand climbing: climbing starts");
    }
    let tuning = PullTuning {
        gain: climb.gain,
        max_speed_mps: climb.max_speed_mps,
        step_s,
    };
    let palms = state.palms;
    for grip in state.grips.iter_mut().flatten() {
        if grip.rig_epoch != rig_epoch {
            // The rig moved under the palms: hold the body where it is from here, and carry the
            // grip with its body from here.
            grip.rig_epoch = rig_epoch;
            grip.body = place.body;
            grip.palm = palms[grip.hand.index()].unwrap_or(grip.palm);
            // SAFETY: forwarded from the caller.
            if let Some(carried) = unsafe { grip.carried() } {
                if let Some(from) = grip.frame {
                    grip.hold.normal = carried_turn(from, carried.frame) * grip.hold.normal;
                }
                grip.hold.point = carried.point;
                grip.pin = carried.pin;
                grip.frame = Some(carried.frame);
            }
        }
    }
    // A grip on a moving body is carried with it: where the hands would have the player moves as
    // the gripped point does, and the point's own velocity carries the player along.
    // SAFETY: forwarded from the caller.
    let carried = state
        .grips
        .map(|grip| grip.and_then(|g| unsafe { g.carried() }));
    let mut carry =
        carry_velocity(
            state.grips.iter().enumerate().filter_map(|(i, grip)| {
                grip.map(|_| carried[i].map_or(Vec3::ZERO, |c| c.velocity))
            }),
            climb.max_carry_speed_mps,
        );
    let follows = Hand::BOTH.map(|hand| {
        let i = hand.index();
        let grip = state.grips[i]?;
        let palm = state.palms[i]?;
        let moved = carried[i].map_or(Vec3::ZERO, |c| c.point - grip.hold.point);
        let along = slope_follow((grip.palm - palm).y, grip.hold.normal, climb.min_face_level);
        Some(Follow {
            body: grip.body + moved + along,
            grip: grip.palm,
            palm,
        })
    });
    let gripping = follows.iter().flatten().count();
    let target = body_target(follows.into_iter().flatten()).unwrap_or(place.body);
    let gap = target - place.body;
    state.status.gap_m = gap.length();
    // The mantle carries the body away from where the hands would have it, on purpose.
    if state.mantle.is_none() && gap.length() > climb.break_distance_m {
        state.drop_all("the body could not follow the hands");
        state.finish_climb();
        return [None; 2];
    }
    let mut velocity = climb_velocity(target, place.body, &tuning) + carry;
    let mut ground = state.grips.iter().flatten().next().map(|g| g.hold);

    let stands = support.is_some_and(|y| y >= climb.min_ledge_normal_y);
    let mantle = state.step_mantle(
        MantleTick {
            feet: place.feet,
            supported: support.is_some(),
            stands,
            tuning: &mantle_tuning,
            push_off,
            max_steps: climb.max_mantle_steps,
            max_carry_speed_mps: climb.max_carry_speed_mps,
            context,
        },
        |hold| {
            let valid = unsafe { hold.valid() };
            let frame = valid
                .then(|| unsafe { engine::body_frame(hold.body) })
                .flatten();
            (valid, frame)
        },
    );
    match mantle {
        MantleStep::Inactive => {}
        MantleStep::Move(motion) => {
            velocity = motion.velocity;
            carry = motion.carry;
            ground = Some(motion.ground);
        }
        MantleStep::Completed(landing) => {
            if let (Some((owner, landing)), Some(context)) = (landing, context) {
                unsafe { native::landed(context, owner, landing, Stamp::now()) };
            }
            for hand in Hand::BOTH {
                if state.grips[hand.index()].take().is_some() {
                    state.events.push((hand, Event::Released));
                }
            }
            state.finish_climb();
            return [None; 2];
        }
        MantleStep::Cancelled(reason) => {
            state.drop_all(reason);
            state.finish_climb();
            return [None; 2];
        }
        MantleStep::PushOff(push) => {
            // The push is relative to what the hands held: a moving body's motion carries on in
            // it, as in a release's fling, and the carry keeps it through the game's first steps
            // of the fall.
            let kept = push + carry;
            let share = fling_share(push.length(), climb.max_fling_speed_mps);
            for hand in Hand::BOTH {
                if state.grips[hand.index()].take().is_some() {
                    state.events.push((hand, Event::Flung(share)));
                }
            }
            state.status.push_offs += 1;
            // SAFETY: forwarded from the caller.
            match unsafe { proxy::set_proxy_velocity(kept, step_s) } {
                Ok(()) => {
                    state.status.last_push_off_mps = Some(kept.length());
                    state.carry = Some(Carry { kept, steps: 0 });
                    tracing::info!(
                        velocity = ?kept,
                        speed_mps = kept.length(),
                        push = ?push,
                        carried = ?carry,
                        feet = ?place.feet,
                        "hand climbing: a jump pushed off the wall"
                    );
                }
                Err(e) => {
                    tracing::warn!(
                        error = %e,
                        "hand climbing: a jump let go of the wall, but its push could not move the body"
                    );
                    state.status.last_error = Some(e.to_string());
                }
            }
            state.finish_climb();
            return [None; 2];
        }
    }

    let Some(ground) = ground else {
        // The check above leaves a grip, but a climb with none to stand on ends rather than panics.
        state.finish_climb();
        return [None; 2];
    };
    // SAFETY: forwarded from the caller; the ground is a body the step checked above.
    if let Err(e) = unsafe { proxy::hold(velocity, physics::step_seconds(), ground.body, carry) } {
        state.status.last_error = Some(e.to_string());
        state.drop_all("the player could not be held");
        state.finish_climb();
        return [None; 2];
    }
    let motion_grips = state.grips.map(|g| g.map(|g| g.hold));
    (state.smoothed, state.smoothed_carry) = smooth_motion(
        (state.smoothed, state.smoothed_carry),
        (velocity, carry),
        motion_grips != state.motion_grips,
        step_s,
        climb.fling_smoothing_s,
    );
    state.motion_grips = motion_grips;
    if let Some(context) = context {
        unsafe { native::hold(context, motion_grips, Stamp::now()) };
    }
    state.status.velocity = velocity;
    state.status.climbing = true;
    state.status.mantling = state.mantle.is_some();
    let now = Stamp::now();
    if state
        .logged_at
        .is_none_or(|at| now.saturating_duration_since(at) >= LOG_PERIOD)
    {
        state.logged_at = Some(now);
        tracing::debug!(
            velocity = ?velocity,
            gap_m = gap.length(),
            hands = gripping,
            mantling = state.mantle.is_some(),
            stands,
            "hand climbing: climb"
        );
    }
    for hand in Hand::BOTH {
        state.status.hands[hand.index()].grip = state.grips[hand.index()].map(|g| g.hold);
    }
    Hand::BOTH.map(|hand| {
        let i = hand.index();
        let grip = state.grips[i]?;
        let (position, orientation) = carried[i].map_or(grip.pin, |c| c.pin);
        Some(Goal {
            position,
            orientation,
        })
    })
}

/// The share of the fastest fling, `max_mps`, that a body leaving at `speed_mps` pulses the hands
/// with, `0..=1`.
fn fling_share(speed_mps: f32, max_mps: f32) -> f32 {
    if max_mps > 0.0 && speed_mps.is_finite() {
        (speed_mps / max_mps).clamp(0.0, 1.0)
    } else {
        0.0
    }
}
