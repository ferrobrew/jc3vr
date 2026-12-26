//! Pulling a held ragdoll as a whole, pure: the impulses on its bones that carry the body after the
//! hands that hold it, within their strength.
//!
//! A hand holds a ragdoll by one bone through its hand body's joint, and the rest of the body hangs
//! from that bone by the ragdoll's own constraints. The joint passes little of the hand's pull on
//! to the body within a physics step, since the hand body's change of velocity is bounded so that
//! the hand does not flicker (`hand_bodies.constrained_slack_m`), far too little to drag a soldier.
//! So the hands also pull the body itself ([`pull`]): each pickup tick, each hand that holds it
//! asks for the force that would bring its grab point to the hand as a damped spring would
//! ([`RagdollPullTuning::frequency_hz`], [`RagdollPullTuning::damping_ratio`]), for its share of
//! the body's mass, within its strength ([`RagdollPullTuning::force_n`]). The impulse is spread
//! over the body's bones by their mass, more on the bones near the hand
//! ([`RagdollPullTuning::spread`], [`RagdollPullTuning::falloff_m`]), so the ragdoll's constraints
//! have little to pass on and neither the body nor the hand stretches.
//!
//! A body the hands can lift ([`lifts`]: two hands on a soldier) has its weight carried as well,
//! and follows the hands up. One they cannot lift is pulled up no harder than a hand lifts
//! ([`RagdollPullTuning::lift_kg`]): the held end rises toward the hand while the rest drags on the
//! ground.
//!
//! [`RagdollPullTuning::frequency_hz`]: crate::controllers::physical_hands::characters::tuning::RagdollPullTuning::frequency_hz
//! [`RagdollPullTuning::damping_ratio`]: crate::controllers::physical_hands::characters::tuning::RagdollPullTuning::damping_ratio
//! [`RagdollPullTuning::force_n`]: crate::controllers::physical_hands::characters::tuning::RagdollPullTuning::force_n
//! [`RagdollPullTuning::spread`]: crate::controllers::physical_hands::characters::tuning::RagdollPullTuning::spread
//! [`RagdollPullTuning::falloff_m`]: crate::controllers::physical_hands::characters::tuning::RagdollPullTuning::falloff_m
//! [`RagdollPullTuning::lift_kg`]: crate::controllers::physical_hands::characters::tuning::RagdollPullTuning::lift_kg

use std::{
    f32::consts::TAU,
    sync::atomic::{AtomicBool, Ordering},
};

use body_rig::math::constants::GRAVITY_MPS2;
use glam::Vec3;
use jc3vr_body::controllers::clock::TimeScale;
use jc3vr_input::frame::Hand;

use crate::controllers::physical_hands::characters::{
    ragdoll::{Bone, Ragdoll},
    tuning::RagdollPullTuning,
};

/// Whether the hands pull a held ragdoll as a whole: a switch in the debug UI, on by default.
/// Without it a held ragdoll moves only as far as the hand body's joint passes the hand's pull on,
/// and its holds are judged by their lag alone.
pub fn enabled() -> bool {
    ENABLED.load(Ordering::Relaxed)
}

pub fn set_enabled(enabled: bool) {
    ENABLED.store(enabled, Ordering::Relaxed);
}

/// One hand's hold of a ragdoll on a tick, world space.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(crate) struct Grab {
    pub(crate) hand: Hand,
    /// The grab point on the held bone.
    pub(crate) anchor: Vec3,
    /// Where the hand would have the grab point.
    pub(crate) target: Vec3,
    /// The velocity of where the hand would have the grab point, metres per second of game time.
    pub(crate) hand_velocity: Vec3,
}

/// The hands' pull on a ragdoll over one tick.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Pull {
    /// The impulse to give each bone at its centre, world space, newton seconds.
    pub(crate) impulses: Vec<(Bone, Vec3)>,
    /// Each hand's pull, by [`Hand::index`]; `None` for a hand that holds no bone of the ragdoll.
    pub(crate) hands: [Option<HandPull>; 2],
    /// Whether the hands carry the body's weight: they can lift it.
    pub(crate) lifted: bool,
}

/// One hand's pull on a held ragdoll.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(crate) struct HandPull {
    /// The force the hand pulls with, world space, newtons of game time.
    pub(crate) force: Vec3,
    /// The share of the hand's strength the pull used, `0..=1`.
    pub(crate) load: f32,
    /// How near the pull came to a limit of the hand, as asked before the limits, `0..=1`: for a
    /// body the hands lift, the larger of its lift against the most the hand lifts and its pull
    /// across against the strength left beside the lift; for one they drag, its pull across the
    /// ground against the hand's strength. One is a hand that pulls as hard as it can.
    pub(crate) effort: f32,
}

/// Whether `hands` hands lift a limp character of `mass_kg` clear of the ground.
pub(crate) fn lifts(mass_kg: f32, hands: usize, tuning: &RagdollPullTuning) -> bool {
    mass_kg.is_finite() && mass_kg > 0.0 && mass_kg <= hands as f32 * tuning.lift_kg.max(0.0)
}

/// The pull of the hands holding `ragdoll` by `grabs` over a tick of `dt` game seconds, with the
/// world running at `time_scale`. The palms move in real time, so in slow motion the pull's rate
/// and strength rise as a hand body's do, and the body follows a hand as at full speed; what a
/// hand lifts is a weight, the world's, and stays. `None` without a grab whose points are finite,
/// or for a tick that is not a positive number.
pub(crate) fn pull(
    ragdoll: &Ragdoll,
    grabs: &[Grab],
    tuning: &RagdollPullTuning,
    dt: f32,
    time_scale: TimeScale,
) -> Option<Pull> {
    let grabs: Vec<&Grab> = grabs
        .iter()
        .filter(|g| g.anchor.is_finite() && g.target.is_finite() && g.hand_velocity.is_finite())
        .collect();
    if grabs.is_empty() || !(dt.is_finite() && dt > 0.0) {
        return None;
    }
    let bones = ragdoll.bones();
    let mass_kg = ragdoll.mass_kg();
    let lifted = lifts(mass_kg, grabs.len(), tuning);
    // Each hand moves its share of the body, so the body answers one hand or two alike.
    let share_kg = mass_kg / grabs.len() as f32;
    let rate = 1.0 / time_scale.get();
    let omega = TAU * tuning.frequency_hz.max(0.0) * rate;
    let stiffness = omega * omega;
    let damping = 2.0 * tuning.damping_ratio.max(0.0) * omega;
    let strength = tuning.force_n.max(0.0) * rate * rate;
    let lift = tuning.lift_kg.max(0.0) * GRAVITY_MPS2;
    let mut impulses: Vec<(Bone, Vec3)> = bones.iter().map(|&b| (b, Vec3::ZERO)).collect();
    let mut hands = [None; 2];
    for grab in grabs {
        let weights: Vec<f32> = bones
            .iter()
            .map(|b| weight(b.centre.distance(grab.anchor), tuning))
            .collect();
        let weighted_kg: f32 = bones.iter().zip(&weights).map(|(b, w)| b.mass_kg * w).sum();
        if !(weighted_kg.is_finite() && weighted_kg > 0.0) {
            continue;
        }
        // The velocity of the part of the body this hand's pull moves.
        let velocity = bones
            .iter()
            .zip(&weights)
            .map(|(b, w)| b.linear * b.mass_kg * w)
            .sum::<Vec3>()
            / weighted_kg;
        let mut asked = ((grab.target - grab.anchor) * stiffness
            + (grab.hand_velocity - velocity) * damping)
            * share_kg;
        if lifted {
            asked.y += share_kg * GRAVITY_MPS2;
        }
        let (force, effort) = limit(asked, lifted, strength, lift);
        if !force.is_finite() {
            continue;
        }
        hands[grab.hand.index()] = Some(HandPull {
            force,
            load: share(force.length(), strength),
            effort,
        });
        let impulse = force * dt;
        for ((_, total), (bone, w)) in impulses.iter_mut().zip(bones.iter().zip(&weights)) {
            *total += impulse * (bone.mass_kg * w / weighted_kg);
        }
    }
    Some(Pull {
        impulses,
        hands,
        lifted,
    })
}

static ENABLED: AtomicBool = AtomicBool::new(true);

/// The force a hand pulls with when it asks for `asked`, within its `strength` and, upward, the
/// `lift` it has, and how near it came to those limits. A hand that carries the body's weight
/// (`lifted`) holds it up first and pulls across with the strength left; one that drags a body it
/// cannot lift pulls across first and lifts the end it holds with what is left, and its effort is
/// its pull across the ground alone, the only way a body it cannot lift is judged to follow it.
fn limit(asked: Vec3, lifted: bool, strength: f32, lift: f32) -> (Vec3, f32) {
    let across = Vec3::new(asked.x, 0.0, asked.z);
    let room = |taken: f32| (strength * strength - taken * taken).max(0.0).sqrt();
    if lifted {
        let most = lift.min(strength);
        let up = asked.y.clamp(-strength, most);
        let pull = across.clamp_length_max(room(up));
        let effort = share(across.length(), room(up)).max(share(asked.y.max(0.0), most));
        (pull + Vec3::Y * up, effort)
    } else {
        let pull = across.clamp_length_max(strength);
        let left = room(pull.length());
        let up = asked.y.clamp(-left, lift.min(left));
        (pull + Vec3::Y * up, share(across.length(), strength))
    }
}

/// How much of a hand's pull a bone `distance_m` from its grab point takes, per kilogram, against
/// a bone far from every hand: every bone takes the spread, and those near the hand more.
fn weight(distance_m: f32, tuning: &RagdollPullTuning) -> f32 {
    let spread = tuning.spread.clamp(0.0, 1.0);
    let near = if distance_m.is_finite() && tuning.falloff_m > 0.0 {
        (-distance_m.max(0.0) / tuning.falloff_m).exp()
    } else {
        0.0
    };
    spread + (1.0 - spread) * near
}

/// `amount` as a share of `limit`, `0..=1`; all of a limit of nothing.
fn share(amount: f32, limit: f32) -> f32 {
    if !amount.is_finite() {
        return 1.0;
    }
    if limit > 0.0 {
        (amount / limit).clamp(0.0, 1.0)
    } else if amount > 0.0 {
        1.0
    } else {
        0.0
    }
}

#[cfg(test)]
mod tests {
    use jc3vr_core::game_ptr::GamePtr;

    use super::*;
    use crate::controllers::physical_hands::{characters::tuning::CHARACTERS, pickup::PICKUP};

    const TICK: f32 = 1.0 / 75.0;

    fn tuning() -> RagdollPullTuning {
        CHARACTERS.get().characters.pull
    }

    /// A soldier of ten bones of ten kilograms lying along X from the origin, a bone every 0.18 m.
    fn soldier() -> Ragdoll {
        Ragdoll::from_bones(
            (0..10)
                .map(|i| Bone {
                    owner: GamePtr::new(64 as *const _).unwrap(),
                    body: i,
                    centre: Vec3::new(i as f32 * 0.18, 0.1, 0.0),
                    mass_kg: 10.0,
                    linear: Vec3::ZERO,
                })
                .collect(),
        )
        .unwrap()
    }

    fn grab(hand: Hand, anchor: Vec3, target: Vec3) -> Grab {
        Grab {
            hand,
            anchor,
            target,
            hand_velocity: Vec3::ZERO,
        }
    }

    fn total(pull: &Pull) -> Vec3 {
        pull.impulses.iter().map(|(_, impulse)| *impulse).sum()
    }

    #[test]
    fn one_hand_drags_a_soldier_and_two_lift_him() {
        let tuning = tuning();
        // The shipped values are a soldier's weight apart: one hand short of it, two past it.
        assert!(!lifts(100.0, 1, &tuning));
        assert!(lifts(100.0, 2, &tuning));
        assert!(!lifts(f32::NAN, 2, &tuning));
        assert!(!lifts(100.0, 0, &tuning));
        let body = soldier();
        let head = Vec3::new(0.0, 0.1, 0.0);
        let feet = Vec3::new(1.62, 0.1, 0.0);
        // One hand a metre above the head: the pull rises no harder than the hand lifts.
        let one = pull(
            &body,
            &[grab(Hand::Right, head, head + Vec3::Y)],
            &tuning,
            TICK,
            TimeScale::REAL,
        )
        .unwrap();
        assert!(!one.lifted);
        let right = one.hands[Hand::Right.index()].unwrap();
        assert!(
            (right.force.y - tuning.lift_kg * GRAVITY_MPS2).abs() < 1e-2,
            "{right:?}"
        );
        assert!(right.force.y < 100.0 * GRAVITY_MPS2);
        // Lifting what it cannot is no strain across the ground, which is all a drag is judged by.
        assert_eq!(right.effort, 0.0);
        assert!(right.load > 0.0 && right.load < 1.0);
        // Two hands at the grab points, still: each carries half the weight, and asks for nothing
        // more.
        let two = pull(
            &body,
            &[grab(Hand::Left, head, head), grab(Hand::Right, feet, feet)],
            &tuning,
            TICK,
            TimeScale::REAL,
        )
        .unwrap();
        assert!(two.lifted);
        for hand in Hand::BOTH {
            let held = two.hands[hand.index()].unwrap();
            assert!(
                held.force.abs_diff_eq(Vec3::Y * 50.0 * GRAVITY_MPS2, 1e-2),
                "{held:?}"
            );
            assert!(held.effort < 1.0);
        }
        assert!(total(&two).abs_diff_eq(Vec3::Y * 100.0 * GRAVITY_MPS2 * TICK, 1e-3));
    }

    #[test]
    fn the_pull_is_spread_over_the_body_and_heaviest_near_the_hand() {
        let tuning = tuning();
        let body = soldier();
        let head = Vec3::new(0.0, 0.1, 0.0);
        let along = Vec3::new(-0.3, 0.0, 0.0);
        let pulled = pull(
            &body,
            &[grab(Hand::Left, head, head + along)],
            &tuning,
            TICK,
            TimeScale::REAL,
        )
        .unwrap();
        // All of the hand's force goes into the body, none lost or made.
        let force = pulled.hands[Hand::Left.index()].unwrap().force;
        assert!(total(&pulled).abs_diff_eq(force * TICK, 1e-4));
        // Every bone moves toward the hand, the head's most and the feet's least.
        let changes: Vec<f32> = pulled
            .impulses
            .iter()
            .map(|(bone, impulse)| impulse.x / bone.mass_kg)
            .collect();
        assert!(changes.iter().all(|&dv| dv < 0.0), "{changes:?}");
        assert!(changes.windows(2).all(|w| w[0] <= w[1]), "{changes:?}");
        let even = RagdollPullTuning {
            spread: 1.0,
            ..tuning
        };
        let evenly = pull(
            &body,
            &[grab(Hand::Left, head, head + along)],
            &even,
            TICK,
            TimeScale::REAL,
        )
        .unwrap();
        let first = evenly.impulses[0].1;
        assert!(
            evenly
                .impulses
                .iter()
                .all(|(_, i)| i.abs_diff_eq(first, 1e-6))
        );
    }

    #[test]
    fn a_pull_that_closes_on_the_hand_asks_less_than_one_that_is_held_back() {
        let tuning = tuning();
        let head = Vec3::new(0.0, 0.1, 0.0);
        let target = head + Vec3::new(-0.7, 0.0, 0.0);
        // Held back where it lies, the body takes all the hand has.
        let caught = pull(
            &soldier(),
            &[grab(Hand::Right, head, target)],
            &tuning,
            TICK,
            TimeScale::REAL,
        )
        .unwrap();
        let caught = caught.hands[Hand::Right.index()].unwrap();
        assert_eq!(caught.effort, 1.0);
        assert!((caught.force.length() - tuning.force_n).abs() < 1e-2);
        // Coming toward the hand at the speed the spring asks, the pull has strength to spare.
        let omega = TAU * tuning.frequency_hz;
        let coming = Ragdoll::from_bones(
            soldier()
                .bones()
                .iter()
                .map(|&b| Bone {
                    linear: Vec3::new(-0.7 * omega / (2.0 * tuning.damping_ratio), 0.0, 0.0),
                    ..b
                })
                .collect(),
        )
        .unwrap();
        let coming = pull(
            &coming,
            &[grab(Hand::Right, head, target)],
            &tuning,
            TICK,
            TimeScale::REAL,
        )
        .unwrap();
        assert!(coming.hands[Hand::Right.index()].unwrap().effort < 0.1);
    }

    #[test]
    fn nothing_is_pulled_without_a_grab_or_a_tick() {
        let tuning = tuning();
        let body = soldier();
        let head = Vec3::new(0.0, 0.1, 0.0);
        let held = [grab(Hand::Left, head, head + Vec3::X)];
        assert_eq!(pull(&body, &[], &tuning, TICK, TimeScale::REAL), None);
        assert_eq!(pull(&body, &held, &tuning, 0.0, TimeScale::REAL), None);
        assert_eq!(pull(&body, &held, &tuning, f32::NAN, TimeScale::REAL), None);
        let lost = [grab(Hand::Left, Vec3::NAN, head)];
        assert_eq!(pull(&body, &lost, &tuning, TICK, TimeScale::REAL), None);
    }

    #[test]
    fn in_slow_motion_the_body_follows_the_hand_as_at_full_speed() {
        let tuning = tuning();
        let body = soldier();
        let head = Vec3::new(0.0, 0.1, 0.0);
        let held = [grab(Hand::Left, head, head + Vec3::new(-0.01, 0.0, 0.0))];
        let full = pull(&body, &held, &tuning, TICK, TimeScale::REAL).unwrap();
        let slow = pull(&body, &held, &tuning, TICK * 0.5, TimeScale::new(0.5)).unwrap();
        let full = full.hands[0].unwrap().force;
        let slow = slow.hands[0].unwrap().force;
        // A quarter the time to close the same lag: four times the force per game second.
        assert!(slow.abs_diff_eq(full * 4.0, 1e-2), "{slow} vs {full}");
    }

    /// One tick of [`walk_off`]: the largest lag of a grab point behind its hand, across the
    /// ground and whole, how high the body is off the ground, and the largest effort of a hand.
    #[derive(Debug, Copy, Clone)]
    struct Walked {
        across_m: f32,
        lag_m: f32,
        height_m: f32,
        effort: f32,
    }

    /// A soldier of a hundred kilograms lying on ground of friction `friction`, moved whole by the
    /// pull of `hands` hands, which take him at his head and his feet, rise 0.8 m over half a
    /// second, and walk off at `walk`, for `seconds`.
    fn walk_off(hands: usize, walk: Vec3, friction: f32, seconds: f32) -> Vec<Walked> {
        let tuning = tuning();
        let mass_kg = 100.0;
        let mut position = Vec3::ZERO;
        let mut velocity = Vec3::ZERO;
        let anchors = [Vec3::new(0.0, 0.1, 0.0), Vec3::new(1.62, 0.1, 0.0)];
        let rise = |t: f32| Vec3::Y * 0.8 * (t / 0.5).min(1.0);
        let rising = |t: f32| Vec3::Y * if t < 0.5 { 0.8 / 0.5 } else { 0.0 };
        let steps = (seconds / TICK) as usize;
        (0..steps)
            .map(|step| {
                let t = step as f32 * TICK;
                let bone = Bone {
                    owner: GamePtr::new(64 as *const _).unwrap(),
                    body: 1,
                    centre: position + Vec3::new(0.81, 0.1, 0.0),
                    mass_kg,
                    linear: velocity,
                };
                let body = Ragdoll::from_bones(vec![bone]).unwrap();
                let grabs: Vec<Grab> = Hand::BOTH
                    .into_iter()
                    .take(hands)
                    .map(|hand| Grab {
                        hand,
                        anchor: position + anchors[hand.index()],
                        target: anchors[hand.index()] + rise(t) + walk * t,
                        hand_velocity: walk + rising(t),
                    })
                    .collect();
                let pulled = pull(&body, &grabs, &tuning, TICK, TimeScale::REAL).unwrap();
                velocity += total(&pulled) / mass_kg;
                velocity.y -= GRAVITY_MPS2 * TICK;
                if position.y <= 0.0 {
                    // On the ground: it holds the body up, and rubs against it.
                    let support = -velocity.y.min(0.0) * mass_kg;
                    velocity.y = velocity.y.max(0.0);
                    let across = Vec3::new(velocity.x, 0.0, velocity.z);
                    let rub = (friction * support / mass_kg).min(across.length());
                    velocity -= across.normalize_or_zero() * rub;
                }
                position += velocity * TICK;
                position.y = position.y.max(0.0);
                let lags: Vec<Vec3> = grabs
                    .iter()
                    .map(|g| {
                        g.target + g.hand_velocity * TICK - (position + anchors[g.hand.index()])
                    })
                    .collect();
                Walked {
                    across_m: lags
                        .iter()
                        .map(|lag| Vec3::new(lag.x, 0.0, lag.z).length())
                        .fold(0.0, f32::max),
                    lag_m: lags.iter().map(|lag| lag.length()).fold(0.0, f32::max),
                    height_m: position.y,
                    effort: pulled
                        .hands
                        .iter()
                        .flatten()
                        .map(|h| h.effort)
                        .fold(0.0, f32::max),
                }
            })
            .collect()
    }

    #[test]
    fn one_hand_drags_a_soldier_at_a_walk_without_lifting_him() {
        let walk = Vec3::new(-1.4, 0.0, 0.0);
        let dragged = walk_off(1, walk, 0.8, 4.0);
        let settled = &dragged[dragged.len() / 2..];
        // He stays on the ground, and keeps up across it with strength to spare, so his hold is
        // never caught or torn.
        assert!(dragged.iter().all(|s| s.height_m <= 1e-3), "{dragged:?}");
        let pickup = PICKUP.get();
        for s in settled {
            assert!(s.across_m < 0.1, "{s:?}");
            assert!(s.lag_m < pickup.tear_distance_m, "{s:?}");
            assert!(s.effort < 1.0, "{s:?}");
        }
        // The whole way, the lag across the ground never reaches the break distance.
        assert!(
            dragged.iter().all(|s| s.across_m < pickup.break_distance_m),
            "{dragged:?}"
        );
    }

    #[test]
    fn two_hands_lift_a_soldier_clear_and_carry_him() {
        let walk = Vec3::new(-1.4, 0.0, 0.0);
        let carried = walk_off(2, walk, 0.8, 4.0);
        let settled = &carried[carried.len() / 2..];
        let pickup = PICKUP.get();
        for s in settled {
            assert!(s.height_m > 0.6, "{s:?}");
            assert!(s.lag_m < 0.1, "{s:?}");
            // Carrying him takes the hands short of their limits.
            assert!(s.effort < 1.0, "{s:?}");
        }
        assert!(
            carried.iter().all(|s| s.lag_m < pickup.break_distance_m),
            "{carried:?}"
        );
    }

    #[test]
    fn a_soldier_pinned_where_he_lies_takes_all_a_hand_has() {
        let tuning = tuning();
        let head = Vec3::new(0.0, 0.1, 0.0);
        // A hand that walked a break distance off a body that did not move.
        let target = head + Vec3::new(-PICKUP.get().break_distance_m - 0.05, 0.9, 0.0);
        let pinned = pull(
            &soldier(),
            &[grab(Hand::Left, head, target)],
            &tuning,
            TICK,
            TimeScale::REAL,
        )
        .unwrap();
        let held = pinned.hands[Hand::Left.index()].unwrap();
        assert_eq!(held.effort, 1.0);
        assert!((held.load - 1.0).abs() < 1e-4, "{held:?}");
    }
}
