//! Picking things up with an empty hand. The design is in `docs/mod/input/physical-hands.md`, the
//! engine side in `docs/engine/gameplay/item-pickup.md`.
//!
//! Each simulation tick, from the palms' tick
//! ([`main_thread_tick`](crate::controllers::physical_hands::main_thread_tick)), every empty hand
//! that holds nothing looks for what it could take: short rays out of the palm, the surface the
//! palm presses into, and the dropped weapons and characters near it ([`reach`](mod@reach)). The
//! nearest object it reaches that a hand takes is the hand's target: a loose rigid object light
//! enough to move, an articulated object, a vehicle's door, a character, or a weapon lying in the
//! world.
//!
//! The grip decides, on the input tick: a hand with a target and no other grab volume reports the
//! [`GrabVolume::Pickup`](jc3vr_body::controllers::grab::GrabVolume::Pickup) volume to the
//! bindings, which latch the grip press to it, so the press neither grapples nor reaches the game.
//! A pickup grab of a weapon takes that weapon straight into the grabbing hand through the weapon
//! handling ([`held::pickup`]), or, for a weapon the direct pickup refuses, clicks the game's
//! use-item action, so that the game picks the weapon up its own way ([`finish_tick`]). A pickup
//! grab of an object asks the next simulation tick to take hold of it; letting the grip go asks it
//! to let go.
//!
//! A held object is held at the point the hand touched, in one of two ways. A hand its body drives
//! holds it through a joint: a fixed constraint between the hand's body and the object's, which
//! the physics step makes and ends ([`crate::controllers::physical_hands::physics`]), so the object
//! has mass, the hand's strength carries it, and it leaves with the velocity the hand gave it; a
//! ragdoll joined this way is thrown as a carried one is. A loose prop is never joined. Otherwise
//! the object is carried, not attached: each tick its body is given the velocities that carry the
//! grab point to where the hand holds it and turn the body as the hand turns, within the hands'
//! strength ([`crate::controllers::physical_hands::hold`]), and it is let go with the hand's
//! velocity, so that it is thrown. One hand carries what weighs less than
//! [`HandStrength::force_n`], and two hands twice that; a character's ragdoll, which the hand drags
//! by one of its bones, carries with the characters' tuning's `characters.ragdoll_carry_strength`
//! times that pull. A ragdoll held through joints is also pulled as a whole after each tick
//! ([`crate::controllers::physical_hands::characters::pull`]), which one hand drags and two lift.
//! A hand that holds what it cannot lift drags it, and a body hinged to the world swings about its
//! hinge. A hand that holds something does not probe, push off surfaces, or
//! strike.
//! The module is split by concern: [`state`] holds the pickups' state across ticks,
//![`reach`](mod@reach) what a hand could take, [`input`] the input tick's requests, and
//![`tick`](mod@tick) the simulation tick that drives it; [`grips`] holds the grips a hand keeps on
//!what it cannot simply carry, [`tearing`] the tearing of a held door off its vehicle,
//![`transport`] the character's motion a carried object rides along with, [`damping`] and
//![`held_ragdolls`] what follows each simulation tick,
//! and [`diagnostics`] the grip press's trail for the readout.

mod damping;
pub mod diagnostics;
mod grips;
mod held_ragdolls;
mod input;
mod reach;
mod state;
mod tearing;
mod tick;
mod transport;
pub mod tuning;

use diagnostics::InputContext;
use glam::Vec3;
use jc3gi::{
    equipment::weapon::WeaponBase,
    input::input_action_map::Action,
    vehicle::vehicle::{DoorSlot, Vehicle},
};
use jc3vr_body::controllers::{
    grab::world_reach::Reach,
    haptics, held,
    held::pickup::Refusal,
    intent::{
        finish::FinishInputs,
        hold::{Desired, MapKind, Target, Want},
    },
    physics::{bodies, vehicles},
};
use jc3vr_core::{game_ptr::GamePtr, game_tick::GameTick, published::Stamp};
use jc3vr_input::{frame::Hand, haptics::cues::Event};
pub(super) use reach::{REACH_DIRECTIONS, ReachObservations, ReachTuning, floor_weapons, reach};
pub(super) use state::{Held, HeldKind, PickupState, Request};
pub(super) use tick::{JointInputs, TickInputs, TickOutcome, tick};
pub(crate) use tuning::RestTuning;
pub use tuning::{HandStrength, PICKUP, PickupTuning};

use crate::controllers::physical_hands::{STATE, grab_view};

/// A hand's hold, for the readout.
#[derive(Debug, Copy, Clone, PartialEq)]
pub struct HeldReport {
    pub mass_kg: f32,
    /// Whether the hands holding the object can lift it.
    pub liftable: bool,
    /// Whether the other hand holds the same object.
    pub shared: bool,
    /// The held body's centre of mass, world space.
    pub centre: Vec3,
    /// The grab point on the body, world space.
    pub anchor: Vec3,
    /// Where the hand would have the grab point, world space.
    pub target: Vec3,
    /// How far the grab point is from where the hand would have it, metres.
    pub lag_m: f32,
    /// The share of the hand's strongest pull used, `0..=1`.
    pub load: f32,
    /// The share of the hand's strongest twist used, `0..=1`.
    pub twist: f32,
    /// Whether the hand holds the object through a joint rather than carrying it.
    pub joined: bool,
}

/// The pickups' readout.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PickupStatus {
    /// Objects taken hold of.
    pub holds: u64,
    /// Weapon grabs: taken straight into the hand, or through the game's use-item action.
    pub weapons: u64,
    /// Objects let go of.
    pub releases: u64,
    /// The speed of the last object let go of, metres per second.
    pub last_throw_mps: Option<f32>,
    /// Holds lost: the body was freed, changed hands, or was torn away.
    pub lost: u64,
    /// Grips taken on a latched door.
    pub door_grips: u64,
    /// Latches a hand undid.
    pub unlatches: u64,
    pub tears: u64,
    pub tear_refusals: u64,
    /// The slot of the last door a hand took.
    pub last_door: Option<DoorSlot>,
    /// Grips taken on characters.
    pub character_grips: u64,
    /// Characters a hand pulled out of a vehicle seat.
    pub hijacks: u64,
    /// Articulated objects a hand took hold of: bodies joined to the world or another body.
    pub articulated_grips: u64,
    /// Characters on foot a hand threw off their feet: by the grip's topple, or by a yank.
    pub yanks: u64,
    /// Fallen characters' ragdolls a hand took hold of after a yank.
    pub regrips: u64,
    pub last_error: Option<String>,
}

/// Act on the input tick's pickup grabs and grip releases: a grab of a weapon takes it straight
/// into the hand, or clicks the game's use-item action into `desired` when the direct pickup
/// refuses it in a way that falls back, a grab of an object asks the next simulation tick to take
/// hold of it, and a released grip asks it to let go. Called from the input tick after the tables.
pub fn finish_tick(
    game: &GameTick<'_>,
    inputs: &FinishInputs,
    desired: &mut Vec<Desired>,
    context: &InputContext,
) {
    let mut state = STATE.lock();
    state.pickup.input_at = Some(Stamp::now());
    let fresh = state.fresh(Stamp::now());
    let reaches = state.status.hands.each_ref().map(|hand| hand.reach);
    let weapons = input::finish(&mut state.pickup, inputs, reaches, fresh, desired, context);
    state.status.pickup.weapons += weapons.len() as u64;
    let pulses: Vec<_> = weapons.iter().map(|(hand, _)| *hand).collect();
    drop(state);
    for (hand, reach) in weapons {
        let refusal = {
            let refusal = take_weapon(game, hand, reach).err();
            held::pickup::record(refusal.map(|r| r.to_string()));
            if let Some(refusal) = refusal {
                tracing::debug!(target: "controllers", ?hand, %refusal, "physical hands: direct weapon pickup refused");
                grab_view::refused(hand, Some(reach.point), &refusal.to_string());
            }
            refusal
        };
        if refusal.is_some_and(Refusal::falls_back) {
            held::pickup::grant();
            desired.push(Desired {
                target: Target {
                    map: MapKind::Player,
                    action: Action::USE_ITEM,
                },
                want: Want::Click,
            });
            tracing::debug!(target: "controllers", ?hand, "physical hands: weapon pickup through the use-item action");
        }
    }
    for hand in pulses {
        haptics::play(hand, Event::Take);
    }
}

/// Take the weapon `reach` found straight into `hand` through the weapon handling
/// ([`held::pickup::take_ground`]), once its body is checked to still belong to it.
fn take_weapon(game: &GameTick<'_>, hand: Hand, reach: Reach) -> Result<(), Refusal> {
    // A weapon's body leaves the world when it is picked up or despawned, so a body that still
    // belongs to the reached object proves the object is alive.
    if unsafe { bodies::read(reach.body, reach.object) }.is_err() {
        return Err(Refusal::NotDropped);
    }
    // SAFETY: the reach's kind is a weapon's, which `classify` gave it by the type test.
    let weapon = unsafe { &*reach.object.downcast_unchecked::<WeaponBase>().as_ptr() };
    unsafe { held::pickup::take_ground(game, hand, weapon) }
}

/// Whether a hand holds a door of `vehicle`, latched or open.
///
/// # Safety
///
/// The game thread, outside the physics step.
pub unsafe fn holds_door_of(vehicle: GamePtr<Vehicle>) -> bool {
    let state = STATE.lock();
    let latched = state
        .pickup
        .latches
        .iter()
        .flatten()
        .any(|latch| latch.door.vehicle == vehicle);
    latched
        || state
            .pickup
            .held
            .iter()
            .flatten()
            .filter(|held| held.kind == HeldKind::Door)
            // The body's owner proves the door's object live before its vehicle is read.
            .any(|held| unsafe {
                bodies::owner_of(held.body) == Some(held.object)
                    && vehicles::vehicle_of(held.object) == Some(vehicle)
            })
}

/// Keep what the hands hold through a game menu: the grips are not read there, and a release is
/// acted on when gameplay resumes. Called from the input tick in place of [`finish_tick`].
pub fn pause() {
    STATE.lock().pickup.input_at = Some(Stamp::now());
}
