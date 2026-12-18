//! The gameplay participants of the head pose ([`jc3vr_view::headpose::HeadParticipants`]): the
//! character's state the head composition reads, and the two inputs to the body's heading that
//! systems above the head pose own: the wingsuit take-off's heading and the arm strokes' turn.
//! [`register`] reports the table to the install's registration check when it is missing. The
//! grapple registers its comfort filter as the head pose's body frame filter itself
//! ([`jc3vr_grapple::register`]).
//!
//! The thrown body is the game's ragdoll, its get-up, and a death, and the rule states that keep
//! a body ragdolled without the character's own ragdoll signals ([`RAGDOLL_STATES`]). A tipped
//! body is a tumble where Rico is on foot ([`tumbling`]).

use std::sync::LazyLock;

use jc3gi::character::character::Character;
use jc3vr_body::{
    controllers::{
        body::{
            procedural::{authority::Case, published_status},
            rig::follow_settings,
        },
        body_frame,
        locomotion::strokes,
        mode,
        mode::{Mode, OnFootVariant},
        roomscale::{frame_shared, seat::SeatPhase},
    },
    hooks::{animation::active_state_type_id, input::swim},
};
use jc3vr_core::{hash::StateSet, published::Stamp, registration::RegistrationCheck};
use jc3vr_vehicles::vehicles::wingsuit;
use jc3vr_view::headpose::{
    HeadParticipants, head_participants_registered, register_head_participants,
    register_tilt_hold_gate, tilt_hold_gate_registered,
};

pub(super) fn register(check: &mut RegistrationCheck) {
    register_head_participants(&PARTICIPANTS);
    register_tilt_hold_gate(tumbling);
    check.require(
        "head pose",
        "the gameplay participants",
        head_participants_registered(),
    );
    check.require(
        "head pose",
        "the tilt hold gate",
        tilt_hold_gate_registered(),
    );
}

/// Whether a body tipped far from upright is a tumble: Rico is on foot on the ground, and no
/// grapple traversal holds the mode. The wingsuit, the parachute, a seat, and a hang on the line
/// tip the body without a tumble, and the view rides them.
fn tumbling() -> bool {
    let detection = mode::current();
    detection.traversal.is_none() && detection.mode == Mode::OnFoot(OnFootVariant::Ground)
}

/// Whether the body rule system is in a state that keeps Rico ragdolled, whatever the character's
/// own ragdoll signals read.
fn in_ragdoll_state() -> bool {
    // SAFETY: the head pose's participants run on the input tick, on the game thread, where the
    // local player's rule system is readable.
    let state = unsafe {
        Character::GetLocalPlayerCharacter()
            .as_ref()
            .and_then(|character| active_state_type_id(character))
    };
    state.is_some_and(|state| RAGDOLL_STATES.contains(state))
}

/// The rule states of Rico's shipped graphs that run the ragdoll (the ones with its ragdolling
/// task) outside the wingsuit, the parachute, and the grapple's. Some of them, the covering that
/// follows a fast impact among them, are in neither the ragdoll's motion state nor its state bit,
/// so the character's own ragdoll signals read them as a jump.
const RAGDOLL_STATE_NAMES: [&str; 9] = [
    "S_CRASH_LAND_RAGDOLL",
    "S_CRASH_LAND_RAGDOLL_FREEFALL",
    "S_FLAILING_RAGDOLL",
    "S_FULL_RAGDOLL",
    "S_GETUP_BLENDIN",
    "S_GETUP_POSEMATCHING",
    "S_HITREACT_LAND_RAGDOLL",
    "S_RAGDOLL_COVERING",
    "S_DEAD_FLAILING",
];

static RAGDOLL_STATES: LazyLock<StateSet> = LazyLock::new(|| StateSet::new(RAGDOLL_STATE_NAMES));

static PARTICIPANTS: HeadParticipants = HeadParticipants {
    follow_settings,
    on_foot_ran: || body_frame::liveness().on_foot,
    swim_ran: || body_frame::liveness().swimming,
    swimming: swim::swimming,
    // An exit whose character has left the vehicle (the parachute's detached half) has no vehicle
    // left to face, so its steps would only chase the player's head under the canopy.
    vehicle_transition: || {
        frame_shared()
            .filter(|shared| shared.fresh(Stamp::now()))
            .is_some_and(|shared| matches!(shared.seat, SeatPhase::Entering | SeatPhase::Exiting))
            && !mode::left_vehicle()
    },
    vehicle_left: mode::left_vehicle,
    body_thrown: || {
        matches!(
            published_status().case,
            Case::Ragdoll | Case::GettingUp | Case::Dead
        ) || in_ragdoll_state()
    },
    take_off_heading: wingsuit::take_off::held_heading,
    take_swim_turn: strokes::take_turn,
    ui_mode: || mode::current().mode == Mode::Ui,
};

#[cfg(test)]
mod tests {
    use jc3vr_core::hash::hashlittle;

    use super::*;

    #[test]
    fn the_ragdoll_states_include_the_covering_a_fast_impact_leads_to() {
        // The hash a recording names for the state a roadster's hit sent Rico into.
        assert!(RAGDOLL_STATES.contains(3_939_246_704));
        assert_eq!(hashlittle(b"S_RAGDOLL_COVERING"), 3_939_246_704);
        assert!(RAGDOLL_STATES.contains(hashlittle(b"S_FULL_RAGDOLL")));
        assert!(!RAGDOLL_STATES.contains(hashlittle(b"S_IDLE")));
        assert!(!RAGDOLL_STATES.contains(hashlittle(b"S_JC_WINGSUIT_FLIGHT")));
    }
}
