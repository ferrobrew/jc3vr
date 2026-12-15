//! Taking hold of a reached body, and the topple a grip on a character on foot can start.

use glam::Vec3;
use jc3vr_body::controllers::{
    grab::world_reach::{Reach, TargetKind},
    physics::{bodies, error::PhysicsError},
};
use jc3vr_input::frame::Hand;

use crate::controllers::physical_hands::{
    characters::{Seize, tuning::CHARACTERS},
    grasp,
    grasp::{Grip, PalmMotion},
    physics,
    physics::{Shove, ShoveForce},
    pickup::{
        HandStrength, PickupTuning,
        diagnostics::ConsumerResult,
        state::{Held, HeldKind, PickupState},
        tick::{
            TickOutcome,
            carry::{carry_force_n, held_mass},
        },
    },
};

pub(crate) struct BodyGrab {
    pub hand: Hand,
    pub reach: Reach,
    pub palm: PalmMotion,
    pub joined: bool,
}

pub(crate) fn take_body(
    state: &mut PickupState,
    grab: BodyGrab,
    body: Result<bodies::BodyState, PhysicsError>,
    config: &PickupTuning,
    strength: HandStrength,
    outcome: &mut TickOutcome,
) -> ConsumerResult {
    let BodyGrab {
        hand,
        reach,
        palm,
        joined,
    } = grab;
    let i = hand.index();
    match body {
        Ok(body) => match body
            .mass_kg
            .filter(|&m| grasp::can_take(&reach.kind, m, config))
        {
            Some(bone_kg) => {
                let mass_kg = held_mass(&reach.kind, bone_kg);
                let (kind, joined) =
                    state.body_mode(reach.object, reach.body, HeldKind::of(&reach.kind), joined);
                state.set_held(
                    i,
                    Some(Held {
                        object: reach.object,
                        body: reach.body,
                        grip: match reach.kind {
                            // A hand carrying a loose object, a part, or a hinged object rests on
                            // the surface it took if the object cannot follow it.
                            TargetKind::Prop { .. }
                            | TargetKind::Door(_)
                            | TargetKind::Articulated { .. } => {
                                Grip::of(palm.pose, body.pose, reach.point)
                                    .on_surface(reach.normal, body.pose)
                            }
                            _ => Grip::of(palm.pose, body.pose, reach.point),
                        },
                        mass_kg,
                        ragdoll: match reach.kind {
                            TargetKind::Character(target) if target.ragdoll => {
                                Some(target.character)
                            }
                            _ => None,
                        },
                        joined,
                        kind,
                    }),
                );
                if !state.held[hand.other().index()]
                    .is_some_and(|other| state.held[i].is_some_and(|held| other.same(&held)))
                {
                    let relative =
                        body.rigid().point_velocity(reach.point) - palm.point_velocity(reach.point);
                    let strain = grasp::Strain::acquired(
                        relative.length(),
                        mass_kg,
                        carry_force_n(kind, strength),
                    );
                    if let Some(held) = state.held[i] {
                        state.set_strain(hand, &held, strain);
                    }
                }
                outcome.taken[i] = true;
                if let TargetKind::Character(target) = reach.kind {
                    tracing::info!(
                        hand = hand.label(),
                        body = reach.body,
                        bone_kg,
                        mass_kg,
                        hostile = target.hostile,
                        joined,
                        "physical hands: characters: a hand took hold of a ragdoll"
                    );
                }
                if matches!(reach.kind, TargetKind::Articulated { .. }) {
                    tracing::info!(
                        hand = hand.label(),
                        body = reach.body,
                        mass_kg,
                        joined,
                        "physical hands: a hand took hold of an articulated object"
                    );
                    outcome.articulated_grips += 1;
                }
                ConsumerResult::BodyAccepted { joined }
            }
            None => {
                outcome.refuse(
                    hand,
                    reach.point,
                    match body.mass_kg {
                        None => "physical hands: pickup: the reached body has no finite dynamic mass"
                            .to_owned(),
                        Some(mass) if !mass.is_finite() || mass <= 0.0 => {
                            "physical hands: pickup: the reached body's mass is invalid".to_owned()
                        }
                        Some(mass) => format!(
                            "physical hands: pickup: the reached body is {mass:.0} kg, above the supported {:.0} kg grip limit",
                            if matches!(reach.kind, TargetKind::Articulated { .. }) {
                                config.max_articulated_mass_kg
                            } else {
                                config.max_mass_kg
                            },
                        ),
                    },
                );
                ConsumerResult::FixedOrTooHeavy
            }
        },
        Err(e) => {
            outcome.refuse(hand, reach.point, e.to_string());
            ConsumerResult::BodyRefused(e)
        }
    }
}

/// Throw the character `seize` took into their ragdoll by their own hit reaction, from the grab
/// point `at` along `direction`, a unit vector, just past the knockdown; the hand then waits for
/// the ragdoll as after a yank.
pub(super) fn topple(
    hand: Hand,
    seize: Seize,
    at: Vec3,
    direction: Vec3,
    outcome: &mut TickOutcome,
) {
    // Both hands seizing one character on one tick topple it once: two knockdowns summed would
    // fling the body, and the two-handed hold would start out ringing.
    if outcome.toppled.contains(&seize.target.character) {
        return;
    }
    outcome.toppled.push(seize.target.character);
    physics::queue_shove(Shove {
        hand,
        character: seize.target.character,
        body: seize.target.body,
        at,
        direction,
        force: ShoveForce::Yank {
            strength: CHARACTERS.get().characters.topple_strength,
        },
    });
    outcome.yanks += 1;
    tracing::info!(
        hand = hand.label(),
        hostile = seize.target.hostile,
        ?direction,
        "physical hands: characters: a hand's grip threw a character into their ragdoll"
    );
}
