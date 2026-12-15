//! Whether the game's world ticks behind what the player sees, and the game's state changes.
//!
//! In [`GameState::E_GAME_RUN`] the world ticks. In [`GameState::E_GAME_FRONTEND`] it does once the
//! frontend's state machine has put the main menu up over the loaded world
//! ([`GameStateFrontendSubState::MAIN_MENU`]) and until the game has started
//! ([`GameStateFrontendSubState::DONE`]): the local player exists, the game's camera is active,
//! and the streaming is idle. Before that the frontend is in its loads, which show full-screen UI
//! with no world behind it. The load state shows it too, and a fast travel's load hangs when the
//! mod places the camera it streams the world from (`docs/mod/body/head-and-body.md`, "Gameplay
//! and loading"), so the loads stay excluded.
//!
//! The game state and the frontend's sub-state are logged when they change, from the ticks of the
//! two states that are not play and from each rendered frame.

use std::sync::atomic::{AtomicU32, Ordering};

use detours_macro::detour;
use jc3gi::game::{
    GameState, GameStateFrontend, GameStateFrontendSubState, GameStateLoad, UpdateContexts,
};
use re_utilities::hook_library::HookLibrary;
use tracking_format::event::Diagnostic;

use crate::recorder::{events, events::EventKind};

pub(super) fn hook_library() -> HookLibrary {
    HookLibrary::new()
        .with_static_binder(&GAME_STATE_FRONTEND_UPDATE_BINDER)
        .with_static_binder(&GAME_STATE_LOAD_UPDATE_BINDER)
}

/// Whether the loading view head-tracked the render camera this frame: the world does not tick,
/// the VR source owns the headpose, and a gameplay frame captured the loading base to present
/// against.
pub fn loading_view_active() -> bool {
    super::vr_loading_view_active()
}

/// Whether the world ticks behind the game's UI this frame: in play, or at the main menu with the
/// world loaded behind it. False for the boot, the loads, and the frontend's loads, whose
/// full-screen UI has nothing behind it.
pub fn world_ticks() -> bool {
    // SAFETY: reads the process-global game-state word and the frontend's sub-state word.
    let (state, sub_state) = unsafe { (GameState::get(), GameStateFrontendSubState::get()) };
    ticks(state, sub_state)
}

fn ticks(state: GameState, sub_state: GameStateFrontendSubState) -> bool {
    match state {
        GameState::E_GAME_RUN => true,
        GameState::E_GAME_FRONTEND => matches!(
            sub_state,
            GameStateFrontendSubState::MAIN_MENU | GameStateFrontendSubState::DONE
        ),
        _ => false,
    }
}

/// Log the game's state and the frontend's sub-state when they have changed since the last call,
/// in the session log and the tracking recording. Called from the two non-play states' ticks and
/// from each rendered frame.
pub fn note_game_state() {
    // SAFETY: reads the process-global game-state word and the frontend's sub-state word.
    let (state, sub_state) = unsafe { (GameState::get(), GameStateFrontendSubState::get()) };
    let previous = LAST_STATE.swap(state as u32, Ordering::Relaxed);
    if previous != state as u32 {
        let from = state_name(previous);
        tracing::info!(target: "view", from, to = ?state, "game state: changed");
        note("changed", format!("{from} -> {state:?}"));
    }
    // The sub-state keeps its last value outside the frontend, so a change counts only inside it.
    let sub_previous = LAST_SUB_STATE.load(Ordering::Relaxed);
    let sub_changed = sub_previous != sub_state as u32;
    if state == GameState::E_GAME_FRONTEND && (sub_changed || previous != state as u32) {
        LAST_SUB_STATE.store(sub_state as u32, Ordering::Relaxed);
        tracing::info!(
            target: "view",
            ?sub_state,
            world_ticks = ticks(state, sub_state),
            "game state: the frontend's step"
        );
        note(
            "frontend step",
            format!("{sub_state:?} world_ticks={}", ticks(state, sub_state)),
        );
    }
}

/// The frontend's tick.
#[detour(address = GameStateFrontend::Update_ADDRESS)]
fn game_state_frontend_update(update_contexts: *mut UpdateContexts) {
    note_game_state();
    GAME_STATE_FRONTEND_UPDATE
        .get()
        .unwrap()
        .call(update_contexts);
    // The tick may have moved the machine on, and the next render frame is a frame away.
    note_game_state();
}

/// The load state's tick.
#[detour(address = GameStateLoad::Update_ADDRESS)]
fn game_state_load_update(update_contexts: *mut UpdateContexts) {
    note_game_state();
    GAME_STATE_LOAD_UPDATE.get().unwrap().call(update_contexts);
}

/// The name of the game state whose word is `value`; the first call has no previous state.
fn state_name(value: u32) -> String {
    [
        GameState::E_GAME_INSTALL,
        GameState::E_GAME_INIT,
        GameState::E_GAME_FRONTEND,
        GameState::E_GAME_LOAD,
        GameState::E_GAME_RUN,
        GameState::E_GAME_STARTUP,
    ]
    .into_iter()
    .find(|state| *state as u32 == value)
    .map_or_else(|| "none".to_owned(), |state| format!("{state:?}"))
}

/// Note a game-state change in the tracking recording, beside its log line.
fn note(what: &'static str, detail: String) {
    events::note_with(|| {
        EventKind::Diagnostic(Box::new(Diagnostic {
            source: "game_state".into(),
            hand: None,
            what: what.into(),
            detail: Some(detail.into()),
        }))
    });
}

/// The last game state [`note_game_state`] saw, as its word; none before the first call.
static LAST_STATE: AtomicU32 = AtomicU32::new(NONE);

/// The last frontend sub-state [`note_game_state`] logged, as its word; none before the first.
static LAST_SUB_STATE: AtomicU32 = AtomicU32::new(NONE);

const NONE: u32 = u32::MAX;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn play_ticks_the_world_whatever_the_frontend_was_doing() {
        assert!(ticks(
            GameState::E_GAME_RUN,
            GameStateFrontendSubState::LOAD_SPAWN
        ));
    }

    #[test]
    fn the_frontend_ticks_the_world_only_from_the_main_menu_until_the_game_starts() {
        use GameStateFrontendSubState::*;
        for (sub_state, expected) in [
            (WAIT_IO, false),
            (TITLE, false),
            (LOAD_SPAWN, false),
            (LOAD_LOCATIONS, false),
            (LOAD_WAIT, false),
            (MAIN_MENU, true),
            (DONE, true),
            (QUIT, false),
        ] {
            assert_eq!(
                ticks(GameState::E_GAME_FRONTEND, sub_state),
                expected,
                "{sub_state:?}"
            );
        }
    }

    #[test]
    fn the_loads_and_the_boot_never_tick_the_world() {
        for state in [
            GameState::E_GAME_INSTALL,
            GameState::E_GAME_INIT,
            GameState::E_GAME_LOAD,
            GameState::E_GAME_STARTUP,
        ] {
            // A stale sub-state at the main menu must not leak into another state.
            assert!(
                !ticks(state, GameStateFrontendSubState::MAIN_MENU),
                "{state:?}"
            );
        }
    }
}
