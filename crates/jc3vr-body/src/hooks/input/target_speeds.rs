//! The detour after the on-foot input writes the speed target
//! ([`NStateTask_InputLocoSetTargetSpeedsTask::SetupTargetSpeeds`](jc3gi::input::locomotion::NStateTask_InputLocoSetTargetSpeedsTask::SetupTargetSpeeds)),
//! for the local player: the target is held to the backward cap
//! ([`crate::hooks::input::backward_cap`]), and on a vehicle's roof a target the game zeroes with the
//! stick pushed is noted in the log with what zeroed it, since the roof walk then stands Rico still
//! where the ground's stick locomotion would not.

use detours_macro::detour;
use jc3gi::{
    blackboard::{ObjectBlackboard, PersistenceType},
    character::character::Character,
};
use jc3vr_core::published::Stamp;
use parking_lot::Mutex;

use crate::{
    controllers::telemetry::report,
    hooks::input::{backward_cap, locomotion::move_stick, tuning::INPUT_HOOKS},
};

/// Hold the local player's speed target to the backward cap, and note a roof's zero target with
/// the stick pushed.
#[detour(
    address = jc3gi::input::locomotion::NStateTask_InputLocoSetTargetSpeedsTask::SetupTargetSpeeds_ADDRESS
)]
pub(crate) fn setup_target_speeds(character: *mut Character) {
    SETUP_TARGET_SPEEDS.get().unwrap().call(character);
    let Some(character) = (unsafe { character.as_mut() }) else {
        return;
    };
    if !character.m_IsLocalCharacter {
        return;
    }
    let blackboard = &mut character.m_Blackboard;
    let mut speed = 0.0f32;
    if !unsafe { blackboard.GetFloat(ObjectBlackboard::SPEED_ID, &mut speed) } {
        return;
    }
    // SAFETY: the task's own character, on the thread running its state machines.
    let on_roof = unsafe { character.ShouldApplyStuntModification() };
    note_roof_hold(character, on_roof, speed);
    if speed <= 0.0 {
        return;
    }
    // SAFETY: as above.
    let Some(capped) = (unsafe { backward_cap::capped_target(character, speed, on_roof) }) else {
        return;
    };
    if capped < speed {
        unsafe {
            character.m_Blackboard.SetFloat(
                ObjectBlackboard::SPEED_ID,
                capped,
                PersistenceType::PERSISTENCE_LOCAL_FRAME,
            )
        };
    }
}

/// Why the game zeroed a roof's speed target with the stick pushed.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
enum HoldWhy {
    /// The step ahead would leave the stunt area ([`ObjectBlackboard::LEAVES_STUNT_AREA_ID`]).
    LeavesArea,
    /// A wall is predicted ahead ([`ObjectBlackboard::PREDICTED_WALL_DISTANCE_ID`]).
    Wall,
    /// Neither: a drop ahead, or one of the game's other stops.
    Other,
}

impl HoldWhy {
    fn label(self) -> &'static str {
        match self {
            HoldWhy::LeavesArea => "the step ahead would leave the stunt area",
            HoldWhy::Wall => "a wall is predicted ahead",
            HoldWhy::Other => "a drop ahead or another of the game's stops",
        }
    }
}

/// A spell of the roof's speed target holding Rico with the stick pushed.
#[derive(Debug, Copy, Clone, PartialEq)]
struct Hold {
    began: Stamp,
    why: HoldWhy,
}

/// Note when a roof's zero speed target begins and ends holding Rico with the stick pushed, with
/// what zeroed it.
fn note_roof_hold(character: &mut Character, on_roof: bool, speed: f32) {
    let pushed = move_stick().is_some_and(|stick| {
        stick.is_finite() && stick.length() >= INPUT_HOOKS.get().locomotion.input_deadzone
    });
    let held = on_roof && pushed && speed <= 0.0;
    let mut hold = HOLD.lock();
    let now = Stamp::now();
    match (*hold, held) {
        (None, true) => {
            let blackboard = &mut character.m_Blackboard;
            let mut value = 0.0f32;
            let why = if unsafe {
                blackboard.GetFloat(ObjectBlackboard::LEAVES_STUNT_AREA_ID, &mut value)
            } {
                HoldWhy::LeavesArea
            } else if unsafe {
                blackboard.GetFloat(ObjectBlackboard::PREDICTED_WALL_DISTANCE_ID, &mut value)
            } && value != 0.0
            {
                HoldWhy::Wall
            } else {
                HoldWhy::Other
            };
            *hold = Some(Hold { began: now, why });
            report(
                "locomotion",
                None,
                "the roof's speed target holds Rico with the stick pushed",
                || Some(why.label().to_owned()),
            );
        }
        (Some(spell), false) => {
            *hold = None;
            report(
                "locomotion",
                None,
                "the roof's speed target lets Rico walk again",
                || {
                    Some(format!(
                        "held {:.2} s; {}; {}",
                        now.saturating_duration_since(spell.began).as_secs_f32(),
                        spell.why.label(),
                        if !on_roof {
                            "off the roof"
                        } else if !pushed {
                            "the stick released"
                        } else {
                            "the target is the game's again"
                        }
                    ))
                },
            );
        }
        _ => {}
    }
}

static HOLD: Mutex<Option<Hold>> = Mutex::new(None);
