//! The main menu's scene, set up with Rico standing in the idle rather than in the scene's pose.
//!
//! Once the world behind the main menu has loaded, the frontend sets up the menu's scene
//! ([`MissionManager::SetupFrontendScene`]), and the scene's interaction puts the local player into
//! its looped context action ([`Interaction::DoInteraction`]): a lean held until the game starts.
//! In the headset the view hangs from Rico, so the body stood in a pose the player was not in. In
//! the headset, and while the switch is on (`controllers.locomotion.skips.frontend_pose`), the
//! scene's interaction is not run on the local player, and Rico stays in the standing idle, where
//! the body follows the player as in play ([`crate::controllers::body::live`]). The scene's camera
//! and day cycle are set up as before.

use std::cell::Cell;

use detours_macro::detour;
use jc3gi::{
    character::character::Character,
    game::GameObject,
    interaction::{Interaction, InteractionUserProxy},
    mission::MissionManager,
    types::shared_ptr::SharedPtr,
};
use jc3vr_core::published::Counter;
use jc3vr_view::headpose;
use re_utilities::hook_library::HookLibrary;

use crate::controllers::{locomotion::config::LOCOMOTION_CONFIG, telemetry::report};

/// How often the main menu's scene was set up with Rico standing. Read by the body's debug
/// readout.
pub static FRONTEND_POSES_SKIPPED: Counter = Counter::new();

pub(super) fn hook_library() -> HookLibrary {
    HookLibrary::new()
        .with_static_binder(&SETUP_FRONTEND_SCENE_BINDER)
        .with_static_binder(&DO_INTERACTION_BINDER)
}

thread_local! {
    /// Whether this thread is inside the main menu's scene setup.
    static IN_SCENE: Cell<bool> = const { Cell::new(false) };
}

#[detour(address = jc3gi::mission::MissionManager::SetupFrontendScene_ADDRESS)]
fn setup_frontend_scene(manager: *mut MissionManager, restart_point: *mut SharedPtr<GameObject>) {
    IN_SCENE.set(true);
    SETUP_FRONTEND_SCENE
        .get()
        .unwrap()
        .call(manager, restart_point);
    IN_SCENE.set(false);
}

#[detour(address = jc3gi::interaction::Interaction::DoInteraction_ADDRESS)]
fn do_interaction(interaction: *mut Interaction, user: *mut InteractionUserProxy) -> bool {
    if IN_SCENE.get() && skips(user) {
        FRONTEND_POSES_SKIPPED.bump();
        report(
            "frontend",
            None,
            "skipped the main menu's pose; Rico stands in the idle",
            || None,
        );
        return false;
    }
    DO_INTERACTION.get().unwrap().call(interaction, user)
}

/// Whether the scene's interaction on `user` is skipped: the user is the local player's, in the
/// headset, with the switch on.
fn skips(user: *mut InteractionUserProxy) -> bool {
    if headpose::source() != headpose::Source::Vr
        || !LOCOMOTION_CONFIG.query(|config| config.skips.frontend_pose)
    {
        return false;
    }
    // SAFETY: the scene's setup runs on the game thread, where the local player is live.
    let local = unsafe { Character::GetLocalPlayerCharacter() };
    // SAFETY: only the field's address is taken; nothing is read through it.
    !local.is_null() && std::ptr::eq(unsafe { &raw mut (*local).m_InteractionUserProxy }, user)
}
