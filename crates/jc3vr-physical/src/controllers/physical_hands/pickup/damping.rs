//! Moving what the hands hold within itself, after each pickup tick: a held ragdoll's bones, which
//! the hands pull as a whole and damp ([`characters::move_held_ragdoll`]), and an articulated
//! object's assembly ([`articulated::damp_assembly`]). A hand drives only the body it holds, and the
//! bodies hung off it on constraints of their own would otherwise keep their momentum and ring
//! against the hand.

use jc3gi::character::character::Character;
use jc3vr_body::controllers::clock::TimeScale;
use jc3vr_core::game_ptr::GamePtr;
use jc3vr_input::frame::Hand;
use parking_lot::Mutex;

use crate::controllers::physical_hands::{
    articulated, characters,
    characters::pull::{self, Grab},
    physics,
    pickup::{
        PICKUP,
        state::{HeldKind, PickupState},
        tick::TickOutcome,
    },
};

/// Move each assembly the hands hold once, however many hands hold it, over a tick of `dt` game
/// seconds at `time_scale`: pull each held ragdoll after the hands that hold it through their
/// joints (`outcome`'s holds), note each hand's pull for its strain on the next tick and for the
/// tick's readout, and damp each assembly within itself.
///
/// # Safety
///
/// The main thread, outside the physics step, after the pickup tick kept or let go the holds.
pub(super) unsafe fn move_held(
    state: &mut PickupState,
    outcome: &mut TickOutcome,
    dt: f32,
    time_scale: f32,
) {
    let mut ragdolls: [Option<GamePtr<Character>>; 2] = [None; 2];
    let mut assemblies: [Option<u32>; 2] = [None; 2];
    let hand_bodies = physics::status().hands.map(|h| h.body_id);
    let per_s = PICKUP.get().assembly_damping_per_s;
    let pulling = pull::enabled();
    let mut noted = NOTED.lock();
    for hand in Hand::BOTH {
        let i = hand.index();
        let Some(held) = state.held[i] else {
            noted[i] = None;
            continue;
        };
        if let Some(character) = held.ragdoll {
            if !ragdolls.contains(&Some(character)) {
                ragdolls[i] = Some(character);
                let grabs: Vec<Grab> = outcome
                    .ragdoll_holds
                    .iter()
                    .flatten()
                    .filter(|h| pulling && h.character == character)
                    .map(|h| h.grab)
                    .collect();
                // SAFETY: forwarded from the caller; the hold kept the body this tick.
                let pulled = unsafe {
                    characters::move_held_ragdoll(
                        character,
                        held.body,
                        &grabs,
                        dt,
                        TimeScale::new(time_scale),
                    )
                };
                for (k, hand_pull) in pulled.iter().flat_map(|p| p.hands).enumerate() {
                    let (Some(hand_pull), Some(holder)) = (hand_pull, state.held[k]) else {
                        continue;
                    };
                    state.set_pull_share(Hand::BOTH[k], &holder, hand_pull.effort);
                    outcome.ragdoll_pulls[k] = Some(hand_pull);
                    if let Some(report) = outcome.reports[k].as_mut() {
                        report.load = hand_pull.load;
                    }
                }
            }
            continue;
        }
        if held.kind != HeldKind::Articulated || assemblies.contains(&Some(held.body)) {
            continue;
        }
        assemblies[i] = Some(held.body);
        // SAFETY: forwarded from the caller.
        let damping = unsafe { articulated::damp_assembly(held.body, hand_bodies, per_s, dt) };
        if noted[i] != Some(held.body) {
            noted[i] = Some(held.body);
            tracing::info!(
                target: "controllers",
                ?hand,
                body = held.body,
                bodies = damping.map(|d| d.bodies),
                mass_kg = damping.map(|d| d.mass_kg),
                "physical hands: damping a held articulated object's assembly within itself"
            );
        }
    }
}

/// The body each hand's articulated hold was last logged for, so each hold is logged once.
static NOTED: Mutex<[Option<u32>; 2]> = Mutex::new([None; 2]);
