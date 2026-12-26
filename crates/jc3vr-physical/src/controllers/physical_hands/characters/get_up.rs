//! Holding a held ragdoll's get-up off while a hand holds it, and telling what ended a hold.
//!
//! The animation graph stands a ragdolling character up once its ragdolling timers say so
//! ([`RagdollingControllerParams`]): the time spent ragdolling, against a threshold, and the time
//! spent settled, its limbs slow against each other and near the ground
//! (`docs/engine/character/ragdoll.md`, "Out of the ragdoll"). Left alone, the get-up fires a few
//! seconds after a topple even while the hands hold the character, and ends the hold, so each
//! pickup tick of a hold writes the held character's timers back to where no get-up condition
//! holds ([`hold_timers`]). The timers cannot stop a get-up that has already begun, as one has
//! when a hand takes a character that lay still unheld for a moment: the get-up's pose matching and
//! blend-in still run the ragdoll, so the hand takes it, and the get-up then waits under the hand.
//! So a held character found getting up is put back into its full ragdoll ([`back_to_ragdoll`]).
//! Each hold that ends is classed by what the character does next ([`HoldEnd`]) and by what ended
//! it ([`HoldEnding`]), so the log tells a get-up that took the body from the hand from one that
//! only began under it.
//!
//! [`RagdollingControllerParams`]: jc3gi::character::control_parameters::RagdollingControllerParams

use jc3gi::{animation::symbol_table::EventIdSymbolTable, character::character::Character};
use jc3vr_body::{
    controllers::physics::{bodies::owner_of, characters as engine},
    hooks::character::resolve_act_id,
};
use jc3vr_core::game_ptr::GamePtr;

/// Write back the ragdolling timers of `character`, held by its body `body`, so no get-up
/// condition holds: the total below zero, as the ragdolling state task keeps it while the
/// ragdoll's owner moves it (where the timer condition never holds, whichever way it compares),
/// and the settled time at zero. Returns whether the timers were written; a protected or dead
/// character, or one that no longer ragdolls, is left alone.
///
/// # Safety
///
/// The game thread, outside the physics step and the game's update. The body's current owner is
/// checked first.
pub(crate) unsafe fn hold_timers(character: GamePtr<Character>, body: u32) -> bool {
    if unsafe { owner_of(body) } != Some(character.physics_object()) {
        return false;
    }
    // SAFETY: the body's owner proves the character live.
    let character = unsafe { &mut *character.as_ptr() };
    if unsafe { engine::protection(character) }.is_some()
        || unsafe { engine::dead(character) }
        || !unsafe { character.IsRagdolling() }
    {
        return false;
    }
    let Some(parameters) = (unsafe { character.m_ControlParameters.as_mut() }) else {
        return false;
    };
    let timers = &mut parameters.m_RagdollingControllerParameters;
    timers.m_TotalRagdollingTime = HELD_TOTAL_S;
    timers.m_SettledRagdollingTime = 0.0;
    true
}

/// What a held character's state is, for a hold's log: whether it is getting up out of its
/// ragdoll, and whether it still ragdolls. `None` when the body is no longer the character's.
///
/// # Safety
///
/// The game thread, outside the physics step. The body's current owner is checked first.
pub(crate) unsafe fn held_state(character: GamePtr<Character>, body: u32) -> Option<HeldState> {
    if unsafe { owner_of(body) } != Some(character.physics_object()) {
        return None;
    }
    // SAFETY: the body's owner proves the character live.
    let character = unsafe { &*character.as_ptr() };
    Some(HeldState {
        getting_up: unsafe { engine::getting_up(character) },
        ragdolling: unsafe { character.IsRagdolling() },
    })
}

/// A held character's state.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub(crate) struct HeldState {
    /// It is getting up out of its ragdoll
    /// ([`SB_IS_GETTING_UP_FROM_RAGDOLL`](jc3gi::state::StateBitFlag::SB_IS_GETTING_UP_FROM_RAGDOLL)).
    pub(crate) getting_up: bool,
    /// It ragdolls ([`Character::IsRagdolling`]), which it still does in the get-up's pose
    /// matching and blend-in.
    pub(crate) ragdolling: bool,
}

/// Put `character`, held by its body `body` and getting up, back into its ragdoll: the full
/// ragdoll ([`EventIdSymbolTable::ACT_FULL_RAGDOLL`]) where its state takes it, else the hit
/// reaction's ([`EventIdSymbolTable::ACT_HITREACT_RAGDOLL`]), queued once the state accepts it
/// ([`AnimatedModel::TryAct`](jc3gi::character::character::AnimatedModel::TryAct)). Which of the
/// get-up's states take either act is unverified, so the outcome is returned for the log.
///
/// # Safety
///
/// The game thread, outside the physics step and the game's update. The body's current owner is
/// checked first.
pub(crate) unsafe fn back_to_ragdoll(character: GamePtr<Character>, body: u32) -> BackToRagdoll {
    if unsafe { owner_of(body) } != Some(character.physics_object()) {
        return BackToRagdoll::Gone;
    }
    // SAFETY: the body's owner proves the character live.
    let character = unsafe { &mut *character.as_ptr() };
    if unsafe { engine::protection(character) }.is_some() || unsafe { engine::dead(character) } {
        return BackToRagdoll::Left;
    }
    for name in [
        EventIdSymbolTable::ACT_FULL_RAGDOLL,
        EventIdSymbolTable::ACT_HITREACT_RAGDOLL,
    ] {
        let Some(act) = resolve_act_id(name) else {
            continue;
        };
        let act = act as u32;
        if unsafe { character.m_AnimatedModel.TryAct(&act) } {
            unsafe { character.m_AnimatedModel.QueueAct(&act) };
            return BackToRagdoll::Queued;
        }
    }
    BackToRagdoll::Refused
}

/// What putting a held character that is getting up back into its ragdoll came to.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub(crate) enum BackToRagdoll {
    /// A ragdoll act is queued: the character falls back into its ragdoll.
    Queued,
    /// Its state took neither ragdoll act, or neither is in the symbol table.
    Refused,
    /// The game protects it, or it is dead.
    Left,
    /// The held body is no longer the character's.
    Gone,
}

impl BackToRagdoll {
    pub(crate) const fn label(self) -> &'static str {
        match self {
            BackToRagdoll::Queued => "queued the ragdoll again",
            BackToRagdoll::Refused => "its state took no ragdoll act",
            BackToRagdoll::Left => "the character is protected or dead",
            BackToRagdoll::Gone => "the held body is no longer the character's",
        }
    }
}

/// The total ragdolling time a held character is kept at: below zero, which the timer condition
/// reads as the ragdoll not being its own.
const HELD_TOTAL_S: f32 = -1.0;

/// What a held character does once a hand's hold of its ragdoll ended.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub(crate) enum HoldEnd {
    /// The game's get-up runs: the character stands up out of its ragdoll.
    GettingUp,
    /// The character, alive, no longer ragdolls and is not getting up: it already stood.
    Standing,
    /// It still ragdolls: the hold ended by the hand or the joint, not by the game.
    Ragdolling,
    /// It is dead.
    Dead,
    /// The held body no longer belongs to it: the character or its ragdoll went away.
    Gone,
}

impl HoldEnd {
    /// The class of a hold's end from what the character's state says: whether its body is still
    /// its own, whether it is dead, getting up, or ragdolling.
    pub(crate) fn classify(owned: bool, dead: bool, getting_up: bool, ragdolling: bool) -> Self {
        if !owned {
            HoldEnd::Gone
        } else if dead {
            HoldEnd::Dead
        } else if getting_up {
            HoldEnd::GettingUp
        } else if ragdolling {
            HoldEnd::Ragdolling
        } else {
            HoldEnd::Standing
        }
    }

    /// Whether the game took the character back to its feet.
    pub(crate) const fn by_get_up(self) -> bool {
        matches!(self, HoldEnd::GettingUp | HoldEnd::Standing)
    }

    pub(crate) const fn label(self) -> &'static str {
        match self {
            HoldEnd::GettingUp => "the character is getting up",
            HoldEnd::Standing => "the character stands",
            HoldEnd::Ragdolling => "the character still ragdolls",
            HoldEnd::Dead => "the character is dead",
            HoldEnd::Gone => "the held body is no longer the character's",
        }
    }
}

/// How a hand's hold of a ragdoll ended, against the game's get-up.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub(crate) enum HoldEnding {
    /// The game's get-up took the body out of the hand: the character got up, and its body or
    /// the hand's joint to it went with it.
    TakenByGetUp,
    /// Something else ended the hold, the hand letting go or a tear, while the character was
    /// getting up or already stood: the get-up began under the hand without ending the hold.
    GetUpUnderHand,
    /// The hold ended, and the character still ragdolls, is dead, or is gone.
    Ended,
}

impl HoldEnding {
    /// How a hold ended that left the character as `end`, where `body_left` says whether the hold
    /// ended because its body or its joint went away, rather than by the hand or a tear.
    pub(crate) fn of(end: HoldEnd, body_left: bool) -> Self {
        match (end.by_get_up(), body_left) {
            (true, true) => HoldEnding::TakenByGetUp,
            (true, false) => HoldEnding::GetUpUnderHand,
            (false, _) => HoldEnding::Ended,
        }
    }
}

/// What `character`, whose body `body` a hand held, does now that the hold ended.
///
/// # Safety
///
/// The game thread, outside the physics step. The body's current owner is checked first.
pub(crate) unsafe fn hold_end(character: GamePtr<Character>, body: u32) -> HoldEnd {
    if unsafe { owner_of(body) } != Some(character.physics_object()) {
        return HoldEnd::Gone;
    }
    // SAFETY: the body's owner proves the character live.
    let character = unsafe { &*character.as_ptr() };
    HoldEnd::classify(
        true,
        unsafe { engine::dead(character) },
        unsafe { engine::getting_up(character) },
        unsafe { character.IsRagdolling() },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hold_end_is_classed_by_what_the_character_does() {
        assert_eq!(HoldEnd::classify(false, false, true, false), HoldEnd::Gone);
        assert_eq!(HoldEnd::classify(true, true, false, true), HoldEnd::Dead);
        assert_eq!(
            HoldEnd::classify(true, false, true, false),
            HoldEnd::GettingUp
        );
        assert_eq!(
            HoldEnd::classify(true, false, false, true),
            HoldEnd::Ragdolling
        );
        assert_eq!(
            HoldEnd::classify(true, false, false, false),
            HoldEnd::Standing
        );
        assert!(HoldEnd::GettingUp.by_get_up() && HoldEnd::Standing.by_get_up());
        assert!(!HoldEnd::Ragdolling.by_get_up() && !HoldEnd::Gone.by_get_up());
    }

    #[test]
    fn only_a_get_up_that_took_the_body_is_said_to_have_ended_the_hold() {
        // The body or the joint went with a character standing up: the get-up ended the hold.
        assert_eq!(
            HoldEnding::of(HoldEnd::GettingUp, true),
            HoldEnding::TakenByGetUp
        );
        assert_eq!(
            HoldEnding::of(HoldEnd::Standing, true),
            HoldEnding::TakenByGetUp
        );
        // A tear or the hand letting go ended it, and the character happened to be getting up.
        assert_eq!(
            HoldEnding::of(HoldEnd::GettingUp, false),
            HoldEnding::GetUpUnderHand
        );
        // A character still in its ragdoll, dead, or gone was not got up, whatever ended the hold.
        for end in [HoldEnd::Ragdolling, HoldEnd::Dead, HoldEnd::Gone] {
            for body_left in [false, true] {
                assert_eq!(HoldEnding::of(end, body_left), HoldEnding::Ended);
            }
        }
    }
}
