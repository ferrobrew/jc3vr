//! The get-up after a ragdoll, skipped for the local player while the head is decoupled.
//!
//! A ragdoll that has settled blends into the animation (`S_GETUP_BLENDIN`) and then plays the
//! get-up (`S_GETUP`), a clip that stands Rico up out of the pose the ragdoll fell in, which
//! can be face down and facing away from the player. The view follows his head through it, rising
//! with it and looking out through the back of his neck, and the body turns under the view at its
//! end.
//!
//! The blend-in state places the root where the ragdoll comes to rest. The get-up state's task
//! update then returns control of the proxy to locomotion. The skip waits for that update before
//! moving the machine to `S_IDLE` at the local controller's next pose evaluation.

use std::{
    ffi::c_void,
    sync::{
        LazyLock,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
};

use detours_macro::detour;
use glam::Vec3;
use jc3gi::{character::character::Character, state::StateContext};
use jc3vr_core::{hash::hashlittle, published::Counter};
use re_utilities::hook_library::HookLibrary;

use crate::{
    controllers::{locomotion::config::LOCOMOTION_CONFIG, telemetry::report},
    hooks::animation::{active_state_type_id, leave_for_idle},
};

/// How often the get-up after a ragdoll is skipped. Read by the body's debug readout.
pub static GET_UPS_SKIPPED: Counter = Counter::new();

pub(super) fn hook_library() -> HookLibrary {
    HookLibrary::new().with_static_binder(&UPDATE_GETUP_BINDER)
}

/// Move the body machine to the idle once the native task restores proxy control.
///
/// # Safety
///
/// `character` must be the live local player on the thread running its controller update, before
/// pose evaluation.
pub(super) unsafe fn skip_before_evaluation(character: &Character) {
    if !UPDATED.take_for(character as *const Character as usize)
        || !LOCOMOTION_CONFIG.query(|config| config.skips.getup)
    {
        return;
    }
    // SAFETY: forwarded from the caller.
    let Some(moved) = (unsafe { leave_for_idle(character, *GET_UP) }) else {
        return;
    };
    if moved {
        GET_UPS_SKIPPED.bump();
        report(
            "getup",
            None,
            "skipped the get-up after a ragdoll into the idle",
            || {
                Some(format!(
                    "from=S_GETUP to=S_IDLE health={} speed_mps={:.1} ragdoll={}",
                    // SAFETY: the local character, live on the thread running its update.
                    unsafe { character.GetHealth() },
                    Vec3::from(character.m_MeasuredWorldVelocity).length(),
                    !character.m_Ragdoll.px.is_null(),
                ))
            },
        );
    } else if !MISSING_IDLE_REPORTED.swap(true, Ordering::Relaxed) {
        tracing::warn!(target: "controllers", "getup: the body machine has no standing idle");
    }
}

#[detour(address = jc3gi::animation::ragdoll::NGetUpFromRagdoll_Update_ADDRESS)]
fn update_getup(context: *mut StateContext, properties: *const c_void, instance: *mut c_void) {
    UPDATE_GETUP
        .get()
        .unwrap()
        .call(context, properties, instance);

    // SAFETY: the task's own context and the local character are live in the serial pass.
    let Some(context) = (unsafe { context.as_ref() }) else {
        return;
    };
    let Some(character) = (unsafe { Character::GetLocalPlayerCharacter().as_ref() }) else {
        return;
    };
    let owner = std::ptr::from_ref(character)
        .cast::<u8>()
        .wrapping_add(Character::GAME_OBJECT_BASE_OFFSET as usize);
    if !std::ptr::eq(context.m_User.cast::<u8>(), owner) {
        return;
    }
    let state = unsafe { active_state_type_id(character) };
    let input = unsafe { character.m_PfxCharacter.px.as_ref() }.map(|proxy| &proxy.m_Input);
    if state == Some(*GET_UP)
        && character.m_CurrentMotionState == Character::MOTION_STATE_TASK_DEFINED
        && input.is_some_and(|input| !input.gameControledVelocity)
    {
        UPDATED.publish(character as *const Character as usize);
    }
}

/// A receipt for the proxy hand-back, published by the task and consumed by the pose update.
struct Updated(AtomicUsize);

impl Updated {
    fn publish(&self, owner: usize) {
        self.0.store(owner, Ordering::Release);
    }

    fn take_for(&self, owner: usize) -> bool {
        self.0.swap(0, Ordering::Acquire) == owner
    }
}

static UPDATED: Updated = Updated(AtomicUsize::new(0));
static MISSING_IDLE_REPORTED: AtomicBool = AtomicBool::new(false);

/// The get-up proper, by name hash.
static GET_UP: LazyLock<u32> = LazyLock::new(|| hashlittle(b"S_GETUP"));

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_update_is_consumed_once_and_only_by_its_owner() {
        let updated = Updated(AtomicUsize::new(0));
        assert!(!updated.take_for(1));
        updated.publish(1);
        assert!(updated.take_for(1));
        assert!(!updated.take_for(1));
        updated.publish(1);
        assert!(!updated.take_for(2));
        assert!(!updated.take_for(1));
    }

    #[test]
    fn the_name_hashes_to_the_id_the_graph_decodes_to() {
        // The id the animation graph tool prints for the state.
        assert_eq!(*GET_UP, 0xd6e7_f262);
    }
}
