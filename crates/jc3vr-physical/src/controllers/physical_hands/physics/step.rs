//! The pre-simulation half of the hand bodies' tick: make, add, park, and drive the bodies toward
//! where their palms will be at the end of the step, then keep the held guns' bodies on them.

use body_rig::math::constants::GRAVITY_MPS2;
use glam::{Quat, Vec2, Vec3};
use jc3gi::physics::{PhysicsGameObject, PhysicsSystem};
use jc3vr_body::controllers::{
    aim::{ray::Ray, raycast, raycast::CastOptions},
    clock::TimeScale,
    held::guns as held_guns,
    mode,
    physics::steps,
};
use jc3vr_core::{game_ptr::GamePtr, published::Stamp};
use jc3vr_input::frame::{Hand, Pose};

use crate::controllers::physical_hands::{
    climb, impacts,
    line::climb_acts,
    mode_acts,
    physics::{
        PHYSICS,
        body::{BodyShape, BodySpec, Capsule, HandBody, player_system_group},
        contact,
        drive::{DriveTuning, Goal, JoinedLoad, PushTuning, contact_gain, lag_push, smooth_push},
        guns,
        guns::step::GunStep,
        joined,
        joint::Joint,
        lifecycle::{ActRequest, HANDS, RenderTuning},
        render::RenderOffset,
        state::{SHARED, gun_tuning, holding_tuning, press_load},
        types::{BodyPhase, HandBodyStatus},
    },
    pickup::PICKUP,
    stunt, vault,
};

/// The pre-simulation step: make, add, park, and drive the hand bodies. Called by the
/// pre-simulation callback.
///
/// # Safety
///
/// The thread that steps the physics world, outside the step.
pub unsafe fn step() {
    let now = Stamp::now();
    let physics = PHYSICS.get();
    // SAFETY: the physics step runs while the game runs.
    let time_scale = unsafe { TimeScale::current() };
    let step_number = steps::count_step();
    let step_window = steps::window();
    let step_s = step_seconds();
    let mut hands = HANDS.lock();
    hands.placed = [false; 2];
    let reason = if !jc3vr_core::hooks::in_gameplay() {
        Some("the game left gameplay")
    } else if jc3vr_core::is_shutting_down() {
        Some("the payload is shutting down")
    } else {
        None
    };
    if let Some(reason) = reason {
        // SAFETY: forwarded from the caller; no hand body acts, so every grip lets go.
        unsafe { climb::step([None; 2]) };
        vault::stand_down();
        let destroyed = unsafe { hands.destroy_all(reason) };
        held_guns::stand_down();
        let mut shared = SHARED.lock();
        shared.status.destroyed += destroyed;
        shared.status.steps = step_number.count();
        shared.status.hands = [HandBodyStatus::default(); 2];
        shared.status.push = Vec2::ZERO;
        shared.push = Vec2::ZERO;
        shared.world_offsets = [RenderOffset::NONE; 2];
        shared.offset_timeline.reset();
        shared.loads = [0.0; 2];
        shared.body_poses = [None; 2];
        return;
    }

    let (
        targets,
        tracked,
        published,
        published_step,
        world_scale,
        mut push,
        (holds, pins, glass),
        rig_moves,
        park_now,
        follow_through,
        pressed,
    ) = {
        let mut shared = SHARED.lock();
        (
            shared.targets,
            shared.tracked,
            shared.published,
            shared.published_step,
            shared.world_scale,
            shared.push,
            (shared.holds, shared.pins, shared.glass),
            std::mem::take(&mut shared.rig_moves),
            shared
                .park_now
                .filter(|(at, _)| step_window.holds(*at, step_number))
                .map_or([false; 2], |(_, park)| park),
            shared
                .follow_through
                .map(|until| until.is_some_and(|at| now < at)),
            shared.loads,
        )
    };
    // Staleness counts steps, not time, so a hitch of the whole simulation tick drops no hold.
    let fresh = step_window.holds(published_step, step_number);
    let detection = mode::current();
    let ordinary = mode_acts(detection);
    // On the grapple's line the free hands act too, but only to catch a hold.
    let may_climb = climb_acts(detection);
    let pins = if fresh && ordinary { pins } else { [None; 2] };
    let glass = if fresh && ordinary { glass } else { [None; 2] };
    // The hands on a gun act to hold it, with a holding hand's strength.
    let gun_holds = if fresh && guns::mode_allows_bodies(detection) {
        guns::holds_for_step(step_number)
    } else {
        held_guns::GunHolds::default()
    };
    let on_gun = gun_holds.hands();
    let targets = Hand::BOTH.map(|hand| {
        let i = hand.index();
        targets[i].filter(|_| fresh && (may_climb || on_gun[i]))
    });
    // A bracing hand rides the gun it braces, so its controller's distance from the gun neither
    // pushes the player nor presses the hand.
    let bracing =
        Hand::BOTH.map(|hand| on_gun[hand.index()] && gun_holds.guns[hand.index()].is_none());
    let mut joint_lost = [false; 2];
    let holds = if fresh && ordinary { holds } else { [None; 2] };
    let age_s = published
        .map_or(0.0, |at| now.saturating_duration_since(at).as_secs_f32())
        .min(physics.step.max_lead_s);
    // The palms' target ages in real time while its velocity is the world's, per game second.
    let lead_s = age_s * time_scale.get() + step_s;
    // The carrier moves with the steps alone: its part is led by the steps since the palms were
    // published, and this step.
    let steps_since = published_step.map_or(0, |at| step_number.steps_since(at));
    let carrier_lead_s =
        ((steps_since as f32 + 1.0) * step_s).min(physics.step.max_lead_s + step_s);
    // SAFETY: forwarded from the caller.
    let group = unsafe { player_system_group() };
    let b = &physics.hand_bodies;
    let scale = if world_scale.is_finite() && world_scale > 0.0 {
        world_scale
    } else {
        1.0
    };
    let tuning = DriveTuning {
        mass_kg: b.mass_kg,
        max_force_n: b.max_force_n,
        max_torque_nm: b.max_torque_nm,
        linear_gain: b.linear_gain,
        angular_gain: b.angular_gain,
        max_speed_mps: b.max_speed_mps,
        max_angular_speed_rps: b.max_angular_speed_rps,
        max_carrier_speed_mps: physics.rig.max_carrier_speed_mps,
    };
    let render = RenderTuning {
        max_shift_m: b.break_distance_m * scale,
        deadband_rad: physics.render.turn_deadband_rad,
        max_turn_rad: physics.render.max_turn_rad,
    };
    // A hand on a gun is drawn turned exactly as its body is, since the drawn gun follows the hand.
    let render_on_gun = RenderTuning {
        deadband_rad: 0.0,
        ..render
    };
    // A hand holding through a joint stays drawn on what it holds as far as the hold can trail.
    let render_holding = RenderTuning {
        max_shift_m: PICKUP.get().tear_distance_m,
        ..render
    };
    let push_tuning = PushTuning {
        stiffness_n_per_m: b.push_stiffness_n_per_m,
        max_force_n: b.max_force_n,
        body_mass_kg: b.body_mass_kg,
        deadband_m: b.push_deadband_m * scale,
        min_horizontal: b.min_push_horizontal,
    };

    // The climb takes its grips where the acting bodies are now, and pins the gripping hands there.
    let poses = Hand::BOTH.map(|hand| {
        let i = hand.index();
        // A hand on a gun neither climbs nor reaches.
        let acting = may_climb && group.is_some() && targets[i].is_some() && !on_gun[i];
        let body = hands.bodies[i]
            .as_ref()
            .filter(|_| acting && hands.phase(hand) == BodyPhase::Acting)?;
        // SAFETY: forwarded from the caller.
        let motion = unsafe { body.motion() }.ok()?;
        Some((motion.position, motion.orientation))
    });
    // SAFETY: forwarded from the caller; the characters' proxy updates ran before this callback.
    let climbs = unsafe { climb::step(poses) };
    // A hand gripping what it cannot move yet, a latched door, is held at its grab point as a
    // climbing hand is held on the wall.
    let grips = Hand::BOTH.map(|hand| {
        let i = hand.index();
        climbs[i].or_else(|| {
            let pin = pins[i]?;
            let orientation = poses[i].map_or(Quat::IDENTITY, |(_, o)| o);
            Some(Goal {
                position: pin,
                orientation,
            })
        })
    });
    // A gripping hand's body stays on the wall; every other acting body moves with the rig.
    for hand in Hand::BOTH {
        let i = hand.index();
        if let Some((from, to)) = rig_moves[i]
            && grips[i].is_none()
        {
            // SAFETY: forwarded from the caller.
            unsafe { hands.carry(hand, from, to, &physics.lifecycle) };
        }
    }
    let climbing = climbs.iter().any(Option::is_some);

    let mut statuses = [HandBodyStatus::default(); 2];
    let mut offsets = [RenderOffset::NONE; 2];
    let mut loads = [0.0; 2];
    let mut created = 0;
    let mut destroyed = 0;
    let mut error = None;
    let mut hand_push = Vec2::ZERO;
    let mut press_lags = [None; 2];
    let mut joined_samples = [None; 2];
    for hand in Hand::BOTH {
        let i = hand.index();
        let target = targets[i].filter(|_| fresh);
        match (target, group) {
            (Some(target), Some(group)) => {
                hands.missing_since[i] = None;
                let spec = BodySpec {
                    shape: BodyShape::Capsule(Capsule {
                        half_length_m: b.half_length_m * scale,
                        radius_m: b.radius_m * scale,
                    }),
                    mass_kg: b.mass_kg,
                    system_group: group,
                    contact_events: true,
                    gravity: false,
                };
                let palm = target.led(lead_s, carrier_lead_s);
                // A hand that holds an object through a joint is moved by the keep-out, and pulls
                // and twists with a holding hand's strength, the same budget as a carried hold.
                let holding = holds[i];
                let goal = grips[i].unwrap_or(Goal {
                    position: palm.position + holding.map_or(Vec3::ZERO, |h| h.keep_out),
                    ..palm
                });
                // Window glass does not collide with the hand bodies, so a free hand's goal stays
                // on the near side of the intact pane its palm pressed into, carried with the
                // player since the palms' tick found it, as the palm is.
                let pane =
                    glass[i].filter(|_| grips[i].is_none() && holding.is_none() && !on_gun[i]);
                let goal = match pane {
                    Some(pane) => Goal {
                        position: pane
                            .carried(target.carrier * carrier_lead_s)
                            .hold(goal.position),
                        ..goal
                    },
                    None => goal,
                };
                let held = holds[i].map(|h| h.object);
                let mut clear = |from: Vec3, to: Vec3| unsafe { path_clear(from, to, held) };
                let joined_hold = holding.filter(|_| !on_gun[i]);
                let slack_m = b.constrained_slack_m * scale;
                let held_tuning = if on_gun[i] {
                    gun_tuning(&tuning, held_guns::carried_mass(hand, b.mass_kg))
                } else {
                    holding.map_or(tuning, |h| {
                        holding_tuning(&tuning, &h, b.constrained_gain_share)
                    })
                };
                // A hand held back rests on what holds it, and one that just struck hard follows
                // through rather than stopping dead; both start from the hold's own gain, so a
                // ragdoll's soft pull stays soft.
                let mut linear_gain =
                    contact_gain(held_tuning.linear_gain, b.contact_gain, pressed[i]);
                if follow_through[i] {
                    linear_gain *= b.hits.follow_through_gain.clamp(0.0, 1.0);
                }
                let hand_tuning = DriveTuning {
                    linear_gain,
                    ..held_tuning
                }
                .in_real_time(time_scale);
                let request = ActRequest {
                    hand,
                    spec,
                    goal,
                    palm,
                    // A grip's pin stays where it is in the world while the player moves.
                    carrier: if grips[i].is_some() {
                        Vec3::ZERO
                    } else {
                        target.carrier
                    },
                    render: if on_gun[i] {
                        &render_on_gun
                    } else if holding.is_some() {
                        &render_holding
                    } else {
                        &render
                    },
                    anchor: grips[i].map_or(target.position, |g| g.position),
                    clear: &mut clear,
                    // A joined hold is torn away by its strain, as a carried one is, so a heavy
                    // object that drags the hand's body behind stays held.
                    break_distance_m: holding.is_none().then_some(b.break_distance_m * scale),
                    tuning: &hand_tuning,
                    joined: joined_hold.map(|h| JoinedLoad {
                        hand_mass_kg: spec.mass_kg,
                        gravity: Vec3::NEG_Y * GRAVITY_MPS2,
                        slack_m: h.constrained.then_some(slack_m),
                    }),
                    lifecycle: &physics.lifecycle,
                    step_s,
                };
                let sent_palm = hands.sent_palm(hand);
                // SAFETY: forwarded from the caller.
                let before = joined_hold.and_then(|_| unsafe { joined::before(&hands, hand) });
                // SAFETY: forwarded from the caller.
                match unsafe { hands.act(request) } {
                    Ok(acted) => {
                        created += u64::from(acted.created);
                        destroyed += u64::from(acted.destroyed);
                        // SAFETY: forwarded from the caller.
                        joint_lost[i] |= acted.joint_lost || unsafe { hands.join(hand, holds[i]) };
                        statuses[i] = acted.status;
                        statuses[i].joint = hands.joints[i].as_ref().map(Joint::id);
                        offsets[i] = acted.render;
                        if let (Some(before), Some(hold)) = (&before, joined_hold) {
                            // The drive's change of the body's velocity, if this step's drive is the
                            // one the lifecycle recorded.
                            let driven = contact::recorded_motion(hand)
                                .filter(|(at, _)| at.abs_diff_eq(before.position, 1e-4))
                                .map(|(_, velocity)| velocity);
                            joined_samples[i] = driven.map(|velocity| {
                                before.sample(
                                    velocity - before.linear,
                                    hand_tuning.linear_gain,
                                    acted.status.force_share,
                                    hold.constrained.then_some(slack_m),
                                    slack_m,
                                )
                            });
                            // A hand on a ragdoll, an articulated object, or a door is drawn on the
                            // seat its joint gives it on the held body, which moves smoothly, not
                            // on its own body, which can leave it from one step to the next.
                            if hold.constrained
                                && let Some(sent) = sent_palm
                            {
                                offsets[i] = joined::drawn_at_seat(
                                    Pose {
                                        position: sent.position,
                                        orientation: sent.orientation,
                                    },
                                    before.seat,
                                    before.orientation,
                                    before.kind,
                                    &render_holding,
                                );
                            }
                        }
                        loads[i] = if bracing[i] {
                            0.0
                        } else {
                            press_load(acted.lag, b, scale)
                        };
                        // A hand that grips or holds something does not push the body up.
                        if grips[i].is_none() && holds[i].is_none() && !on_gun[i] {
                            press_lags[i] = Some(acted.lag);
                        }
                        if !bracing[i] {
                            let lag = if let Some(held) = holding {
                                impacts::obstruction(held.body, held.object, acted.lag)
                            } else if pins[i].is_some() {
                                Vec3::ZERO
                            } else {
                                acted.lag
                            };
                            hand_push += lag_push(lag, &push_tuning, step_s);
                        }
                    }
                    Err(e) => {
                        error = Some(e.to_string());
                        // SAFETY: forwarded from the caller.
                        joint_lost[i] |= unsafe { hands.unjoin(hand, "the hand body failed") };
                        statuses[i].phase = hands.phase(hand);
                    }
                }
            }
            (_, group) => {
                let since = *hands.missing_since[i].get_or_insert(now);
                let park = group.is_none()
                    || (!may_climb && !on_gun[i])
                    || park_now[i]
                    || now.saturating_duration_since(since) >= physics.step.park_after();
                let reason = if group.is_none() {
                    "the player has no collision group"
                } else if park_now[i] {
                    "the hand took a gun or carries what it holds"
                } else {
                    "the hand stopped acting"
                };
                // SAFETY: forwarded from the caller.
                joint_lost[i] |= unsafe { hands.unjoin(hand, reason) };
                if park {
                    // SAFETY: forwarded from the caller.
                    unsafe { hands.park(hand, reason) };
                } else {
                    // SAFETY: forwarded from the caller.
                    unsafe { hands.hold(hand) };
                }
                statuses[i].phase = hands.phase(hand);
                statuses[i].body_id = hands.bodies[i].as_ref().map(HandBody::body_id);
            }
        }
    }
    for hand in Hand::BOTH {
        joined::observe(hand, joined_samples[hand.index()]);
    }
    // SAFETY: forwarded from the caller; the hands acted above, so a gun hangs only from a body
    // that acts.
    unsafe {
        guns::step::step(
            &mut hands,
            GunStep {
                holds: gun_holds,
                config: &b.guns,
                placed_mute_steps: physics.lifecycle.placed_mute_steps,
                group,
                palms: targets.map(|target| {
                    target.filter(|_| fresh).map(|t| Pose {
                        position: t.position,
                        orientation: t.orientation,
                    })
                }),
                tracked: if fresh { tracked } else { [None; 2] },
                scale,
                step_s,
            },
        )
    };
    let may_move = ordinary
        && physical_locomotion_allowed(
            climbing,
            stunt::game_holds(),
            detection.traversal.is_some(),
        );
    if may_move {
        let press = vault::Press {
            lags: press_lags,
            supports: climb::static_reaches(),
            scale,
            dt: step_s,
        };
        // SAFETY: forwarded from the caller; the characters' proxy updates ran before this
        // callback.
        unsafe { vault::step(press) };
    } else {
        vault::stand_down();
    }
    push = if may_move {
        smooth_push(
            push,
            hand_push,
            step_s,
            b.push_smoothing_s,
            b.max_push_speed_mps,
        )
    } else {
        Vec2::ZERO
    };
    let log_now = hands
        .last_log
        .is_none_or(|at| now.saturating_duration_since(at) >= physics.step.readout_period());
    if log_now && statuses.iter().any(|s| s.phase == BodyPhase::Acting) {
        hands.last_log = Some(now);
        joined::log_due();
        for hand in Hand::BOTH {
            let s = &statuses[hand.index()];
            if s.phase == BodyPhase::Acting {
                tracing::debug!(
                    hand = hand.label(),
                    lag_mm = s.lag_m * 1000.0,
                    speed_mps = s.speed_mps,
                    force_share = s.force_share,
                    torque_share = s.torque_share,
                    push_x = push.x,
                    push_z = push.y,
                    "hand bodies: drive"
                );
            }
        }
    }

    let mut shared = SHARED.lock();
    for (lost, now_lost) in shared.joint_lost.iter_mut().zip(joint_lost) {
        *lost |= now_lost;
    }
    shared.world_offsets = offsets;
    shared.offset_timeline.push(offsets);
    shared.loads = loads;
    shared.body_poses = poses;
    shared.push = push;
    shared.stepped = Some(now);
    let status = &mut shared.status;
    status.steps = step_number.count();
    status.system_group = group;
    status.hands = statuses;
    status.push = push;
    status.created += created;
    status.destroyed += destroyed;
    if let Some(error) = error {
        status.last_error = Some(error);
    }
}

pub(crate) fn physical_locomotion_allowed(
    climbing: bool,
    native_owns_movement: bool,
    grapple_traversal: bool,
) -> bool {
    !climbing && !native_owns_movement && !grapple_traversal
}

/// The step the physics world takes, seconds: the engine's fixed step
/// ([`PhysicsSystem::STEP_SECONDS`]), to which the physics update pins whatever time it is given.
/// Read by the drives, the climb, and the proxy's velocity.
pub const fn step_seconds() -> f32 {
    PhysicsSystem::STEP_SECONDS
}

/// Whether nothing solid lies between `from` and `to`, game space, for the aim's ray filter, which
/// never hits the player or the hand bodies; `held` is an object a hand holds, if any, also passed
/// through. A cast that fails counts as blocked.
///
/// # Safety
///
/// The thread that steps the physics world, outside the step.
unsafe fn path_clear(from: Vec3, to: Vec3, held: Option<GamePtr<PhysicsGameObject>>) -> bool {
    let Some(ray) = Ray::new(from, to - from) else {
        return true;
    };
    // SAFETY: the ignored objects are the live player and a held object the pickups checked this
    // tick, if any.
    let options = unsafe { CastOptions::ignoring_player(held) };
    // SAFETY: forwarded from the caller.
    matches!(
        unsafe { raycast::cast(&ray, from.distance(to), &options) },
        Ok(None)
    )
}

#[cfg(test)]
mod tests {
    use super::physical_locomotion_allowed;

    #[test]
    fn grapple_traversal_never_allows_physical_locomotion() {
        for climbing in [false, true] {
            for native_owns_movement in [false, true] {
                assert!(!physical_locomotion_allowed(
                    climbing,
                    native_owns_movement,
                    true,
                ));
                assert_eq!(
                    physical_locomotion_allowed(climbing, native_owns_movement, false),
                    !climbing && !native_owns_movement,
                );
            }
        }
    }
}
