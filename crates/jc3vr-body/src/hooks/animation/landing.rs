//! The fast-fall landing's kneel, skipped for the local player while the head is decoupled.
//!
//! A fall that reaches the landing height from `S_FAST_FALLING` enters `S_LAND_FAST_FALL`, a kneel
//! that drops Rico's hips and pitches his chest forward for most of a second. The player stands on
//! their own feet, so the view held over the root at standing height meets a body that has gone
//! down under it, and once the head has been away long enough the view escapes to that head and
//! falls with it.
//!
//! The kneel state carries the fall's damage as a state task that runs on entry
//! ([`NInAirCollisionDamageHandler_OnEnter`](jc3gi::damage::NInAirCollisionDamageHandler_OnEnter)),
//! and no other landing does, so the state cannot be steered around. The machine is entered first,
//! which deals the damage, and moved on to `S_IDLE`, where the kneel's own clip would end, before
//! any of the kneel's pose is evaluated. Nothing in the graph leads back to the kneel from the
//! idle: only a fast fall's landing and the canopy's opening out of one enter it.
//!
//! The check runs at the entry of the local controller's animation update, which comes after the
//! state machines' pass of the same tick, so it sees the kneel on the tick it was entered whichever
//! way the machine got there.

use std::sync::LazyLock;

use glam::Vec3;
use jc3gi::character::character::Character;
use jc3vr_core::{hash::hashlittle, published::Counter};

use crate::{
    controllers::{locomotion::config::LOCOMOTION_CONFIG, telemetry::report},
    hooks::animation::leave_for_idle,
};

/// How often the fast-fall landing's kneel was skipped. Read by the body's debug readout.
pub static FAST_FALL_KNEELS_SKIPPED: Counter = Counter::new();

/// Move the local player's body machine on from the fast-fall landing's kneel it has entered, into
/// the idle, before the local controller evaluates the pose.
///
/// # Safety
///
/// `character` must be the live local player on the thread running its controller update, before
/// pose evaluation.
pub(super) unsafe fn skip_before_evaluation(character: &Character) {
    if !LOCOMOTION_CONFIG.query(|config| config.skips.fast_fall_landing) {
        return;
    }
    // SAFETY: forwarded from the caller.
    let Some(moved) = (unsafe { leave_for_idle(character, *KNEEL) }) else {
        return;
    };
    if moved {
        FAST_FALL_KNEELS_SKIPPED.bump();
        report(
            "landing",
            None,
            "skipped the fast-fall landing's kneel into the idle",
            || {
                Some(format!(
                    "health={} speed_mps={:.1}",
                    // SAFETY: the local character, live on the thread running its update.
                    unsafe { character.GetHealth() },
                    Vec3::from(character.m_MeasuredWorldVelocity).length(),
                ))
            },
        );
    } else {
        tracing::warn!(
            target: "controllers",
            "landing: the body machine has no idle to skip the fast-fall landing's kneel into"
        );
    }
}

/// The fast-fall landing's kneel, by name hash.
static KNEEL: LazyLock<u32> = LazyLock::new(|| hashlittle(b"S_LAND_FAST_FALL"));

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hooks::animation::IDLE;

    #[test]
    fn the_names_hash_to_the_ids_the_graph_decodes_to() {
        // The ids the animation graph tool prints for the two states.
        assert_eq!(*KNEEL, 0x9263_0835);
        assert_eq!(*IDLE, 0x01c1_135e);
    }
}
