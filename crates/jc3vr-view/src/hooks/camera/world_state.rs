//! Whether the game's world ticks behind what the player sees, and the game's state changes.
//!
//! In [`GameState::E_GAME_RUN`] the world ticks. In [`GameState::E_GAME_FRONTEND`] it ticks only
//! once the frontend's sub-state machine reaches the main menu with the world loaded behind it, when
//! [`GameStateFrontend::Update`] calls [`GameStateRun::Update`] in place of its own reduced update.
//! The frontend's sub-state is unmapped, so a detour on each of the two marks the tick instead: a
//! frontend tick that ran the run state's update is a tick of the world.
//!
//! The load state and the frontend's loads show full-screen UI with no world behind it. A game
//! state is logged when it changes, from the ticks of the three states and from each rendered
//! frame.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use detours_macro::detour;
use jc3gi::game::{GameState, GameStateFrontend, GameStateLoad, GameStateRun, UpdateContexts};
use jc3vr_core::hooks::in_gameplay;
use re_utilities::hook_library::HookLibrary;
use tracking_format::event::Diagnostic;

use crate::recorder::{events, events::EventKind};

pub(super) fn hook_library() -> HookLibrary {
    HookLibrary::new()
        .with_static_binder(&GAME_STATE_FRONTEND_UPDATE_BINDER)
        .with_static_binder(&GAME_STATE_RUN_UPDATE_BINDER)
        .with_static_binder(&GAME_STATE_LOAD_UPDATE_BINDER)
}

/// Whether the world ticks behind the game's UI this frame: in play, or at the main menu with the
/// world loaded behind it. False for the boot, the loads, and the frontend's loads, whose
/// full-screen UI has nothing behind it.
pub fn world_ticks() -> bool {
    // SAFETY: reads the process-global game-state word.
    in_gameplay()
        || (unsafe { GameState::get() } == GameState::E_GAME_FRONTEND
            && FRONTEND_WORLD_TICKS.load(Ordering::Relaxed))
}

/// Log the game's state when it has changed since the last call, in the session log and the
/// tracking recording. Called from the state ticks and from each rendered frame.
pub fn note_game_state() {
    // SAFETY: reads the process-global game-state word.
    let state = unsafe { GameState::get() };
    if state != GameState::E_GAME_FRONTEND {
        // A fresh visit to the frontend starts with no world behind it, until a tick says so.
        FRONTEND_WORLD_TICKS.store(false, Ordering::Relaxed);
    }
    let value = state as u32;
    let previous = LAST_STATE.swap(value, Ordering::Relaxed);
    if previous == value {
        return;
    }
    if previous == NO_STATE {
        tracing::info!(target: "view", ?state, "game state: first seen");
        note("first seen", format!("{state:?}"));
        return;
    }
    let from = state_name(previous);
    tracing::info!(target: "view", from, to = ?state, "game state: changed");
    note("changed", format!("{from} -> {state:?}"));
}

/// The frontend's tick: mark whether it handed the tick to the run state, which is what a world
/// loaded behind the main menu looks like.
#[detour(address = GameStateFrontend::Update_ADDRESS)]
fn game_state_frontend_update(update_contexts: *mut UpdateContexts) {
    note_game_state();
    RAN_RUN_UPDATE.store(false, Ordering::Relaxed);
    IN_FRONTEND_TICK.store(true, Ordering::Relaxed);
    GAME_STATE_FRONTEND_UPDATE
        .get()
        .unwrap()
        .call(update_contexts);
    IN_FRONTEND_TICK.store(false, Ordering::Relaxed);
    let world = RAN_RUN_UPDATE.load(Ordering::Relaxed);
    if FRONTEND_WORLD_TICKS.swap(world, Ordering::Relaxed) != world {
        tracing::info!(
            target: "view",
            world,
            "game state: the frontend's world {} behind the menu",
            if world { "is ticking" } else { "stopped ticking" },
        );
    }
}

/// The run state's tick. Inside the frontend's tick it marks the world as ticking.
#[detour(address = GameStateRun::Update_ADDRESS)]
fn game_state_run_update(update_contexts: *mut UpdateContexts) {
    if IN_FRONTEND_TICK.load(Ordering::Relaxed) {
        RAN_RUN_UPDATE.store(true, Ordering::Relaxed);
    } else {
        note_game_state();
    }
    GAME_STATE_RUN_UPDATE.get().unwrap().call(update_contexts);
}

/// The load state's tick.
#[detour(address = GameStateLoad::Update_ADDRESS)]
fn game_state_load_update(update_contexts: *mut UpdateContexts) {
    note_game_state();
    GAME_STATE_LOAD_UPDATE.get().unwrap().call(update_contexts);
}

/// The name of the game state whose word is `value`.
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
    .map_or_else(|| value.to_string(), |state| format!("{state:?}"))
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

/// The last game state [`note_game_state`] saw, as its word, or [`NO_STATE`] before the first.
static LAST_STATE: AtomicU32 = AtomicU32::new(NO_STATE);

const NO_STATE: u32 = u32::MAX;

/// Whether the frontend's last tick ran the run state's update.
static FRONTEND_WORLD_TICKS: AtomicBool = AtomicBool::new(false);

/// Whether the frontend's tick is running, so the run state's update inside it is marked.
static IN_FRONTEND_TICK: AtomicBool = AtomicBool::new(false);

/// Whether the run state's update ran inside the frontend's tick in progress.
static RAN_RUN_UPDATE: AtomicBool = AtomicBool::new(false);
