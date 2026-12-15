//! The roof jump's non-inverting exit.
//!
//! Rico's on-foot states leave a vehicle's roof on the jump act. The graph's first such transition
//! runs the backflip exit, `S_STUNT_BACKFLIP_JUMP_EXIT_VEHICLE`, when the character is not
//! enclosed, the vehicle's ground-relative speed at the character is at least the graph's
//! backflip-exit minimum (`C_VEHICLE_IS_FAST_ENOUGH_FOR_BACKFLIP_EXIT`), the character is not
//! moving the stick, it faces the vehicle's velocity, and it is attached to the vehicle. The next
//! transition, for a slower or turning or moving character, is the non-inverting target-relative
//! stunt jump (`S_STUNT_JUMP_0` and its quarter and half-turn states). While the controllers act,
//! the speed condition reads false for the local player standing in a vehicle's stunt area, so a
//! jump from a roof takes the non-inverting jump on a fast vehicle as well as a slow one. A jump
//! off a parked or slow vehicle already took that path. The other graph conditions of this class
//! belong to seated states, which a character standing on a stunt area is not in.
//!
//! The condition runs on the character's update thread while its state machine evaluates
//! transitions; the detour reads only the machine's user data, the character's stunt-area
//! predicate, and the scheme.

use std::sync::LazyLock;

use detours_macro::detour;
use jc3gi::{
    animation::rule_system::{GraphParentVehicleSpeedCondition, StateMachineInstance, Transition},
    character::character::Character,
};
use jc3vr_body::controllers::scheme;
use jc3vr_core::hash::hashlittle;
use re_utilities::hook_library::HookLibrary;

pub(crate) fn hook_library() -> HookLibrary {
    HookLibrary::new().with_static_binder(&GRAPH_PARENT_VEHICLE_SPEED_EVALUATE_BINDER)
}

#[detour(address = jc3gi::animation::rule_system::GraphParentVehicleSpeedCondition::Evaluate_ADDRESS)]
fn graph_parent_vehicle_speed_evaluate(
    condition: *const GraphParentVehicleSpeedCondition,
    machine: *const StateMachineInstance,
    transition: *const Transition,
) -> bool {
    let speed = GRAPH_PARENT_VEHICLE_SPEED_EVALUATE
        .get()
        .unwrap()
        .call(condition, machine, transition);
    if !speed || !enabled() {
        return speed;
    }
    // SAFETY: the state machine evaluates its own transition's condition on its own thread.
    if !unsafe { standing_on_stunt_area(machine) } {
        return speed;
    }
    // SAFETY: the transition is live for the condition's evaluation.
    let backflip = unsafe { transition.as_ref() }
        .and_then(|transition| unsafe { transition.GetDestination().as_ref() })
        .is_some_and(|state| state.m_HashID.m_Hash == *ROOF_BACKFLIP);
    if backflip {
        tracing::info!(
            target: "controllers",
            "stunt positions: the roof jump takes the non-inverting jump, not the backflip"
        );
    }
    false
}

/// Whether the speed condition's detour acts: the controllers' scheme, outside the shutdown.
fn enabled() -> bool {
    scheme::is_controllers() && !jc3vr_core::is_shutting_down() && scheme::enabled()
}

/// Whether `machine` animates the local player standing in a vehicle's stunt area.
///
/// # Safety
///
/// The state machine evaluates its own transition's condition on its own thread.
unsafe fn standing_on_stunt_area(machine: *const StateMachineInstance) -> bool {
    let Some(machine) = (unsafe { machine.as_ref() }) else {
        return false;
    };
    let game_object = machine.m_UserData as usize;
    let Some(address) = game_object.checked_sub(Character::GAME_OBJECT_BASE_OFFSET as usize) else {
        return false;
    };
    if address == 0 {
        return false;
    }
    // SAFETY: the machine's user data is its character's game-object subobject while it runs.
    let character = unsafe { &*(address as *const Character) };
    character.m_IsLocalCharacter && unsafe { character.IsInStuntArea() }
}

/// The hash of the backflip roof-exit state whose transition the detour declines.
static ROOF_BACKFLIP: LazyLock<u32> =
    LazyLock::new(|| hashlittle(b"S_STUNT_BACKFLIP_JUMP_EXIT_VEHICLE"));
