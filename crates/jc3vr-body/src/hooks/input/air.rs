//! A grapple reel's speed carried into the fall and the wingsuit after it.
//!
//! The falls and the wingsuit move the character through the air physics
//! ([`NAirMovement_UpdateAirPhysics`]), which drags the velocity against itself by its settings'
//! `m_DragX`, `m_DragY`, and `m_DragZ`, and draws the speed toward its settings' `m_MaxVelocity`
//! (and the horizontal speed toward `m_MaxVelocityXZ`) at `m_ClampVelocitySpeed`. A reel out of
//! the air ends in a fall whose cap is far below a reel's speed and whose drag takes about half of
//! it in half a second, and the wingsuit opens from what is left. A velocity written before the
//! update is capped and dragged again in it, and one written after is overwritten by the next
//! tick's.
//!
//! So when a reel or the grapple lock lets the local player go in the air, the cap itself is
//! raised to the release's speed and eased back to the game's over the input tuning's
//! `air.carry_s`, and the drag eases in from none to the game's over the same time: the fall and
//! the suit keep the reel's speed and lose it smoothly. Gravity, lift, and steering stay the
//! game's.
//!
//! [`NAirMovement_UpdateAirPhysics`]: jc3gi::input::parachute::NAirMovement_UpdateAirPhysics

use body_rig::math::smooth::smoothstep;
use detours_macro::detour;
use jc3gi::{
    character::character::Character, input::parachute::CharacterAirMovementSettings,
    types::math::Vector2,
};
use jc3vr_core::published::{Counter, Stamp};
use parking_lot::Mutex;
use re_utilities::hook_library::HookLibrary;

use crate::hooks::input::{locomotion::head_decoupled, tuning::INPUT_HOOKS};

pub fn hook_library() -> HookLibrary {
    HookLibrary::new().with_static_binder(&UPDATE_AIR_PHYSICS_BINDER)
}

/// Carry `speed_mps`, the speed a reel or the grapple lock let the local player go at, into the
/// air physics' cap for the next input tuning's `air.carry_s`. A speed that is not a positive
/// number carries nothing.
pub fn carry_speed(speed_mps: f32) {
    if speed_mps.is_finite() && speed_mps > 0.0 {
        *CARRY.lock() = Some(Carry {
            speed_mps,
            since: Stamp::now(),
            logged: false,
        });
        tracing::info!(
            target: "controllers",
            speed_mps,
            "air: carrying a reel's speed into the air physics' cap"
        );
    }
}

/// How many air physics updates ran with a raised cap, for the debug UI.
pub fn carried_updates() -> u64 {
    CARRIED_UPDATES.get()
}

#[detour(address = jc3gi::input::parachute::NAirMovement_UpdateAirPhysics_ADDRESS)]
fn update_air_physics(
    character: *mut Character,
    dt: f32,
    input: *const Vector2,
    settings: *const CharacterAirMovementSettings,
) {
    // SAFETY: the movement task passes its live character and settings for the call.
    let local =
        unsafe { character.as_ref() }.is_some_and(|c| c.m_IsLocalCharacter && head_decoupled(c));
    let raised = local
        .then(carried)
        .flatten()
        .and_then(|carried| unsafe { settings.as_ref() }.map(|s| carried.apply(*s)));
    let settings_in = match raised.as_ref() {
        Some(copy) => {
            CARRIED_UPDATES.bump();
            std::ptr::from_ref(copy)
        }
        None => settings,
    };
    UPDATE_AIR_PHYSICS
        .get()
        .unwrap()
        .call(character, dt, input, settings_in);
}

/// What the carry asks of the air physics now, `None` once it has run out over the input tuning's
/// `air.carry_s`. Logs the game's own cap and drag on the carry's first update.
fn carried() -> Option<Carried> {
    let mut carry = CARRY.lock();
    let current = carry.as_mut()?;
    let elapsed = current.since.elapsed().as_secs_f32();
    let carry_s = INPUT_HOOKS.get().air.carry_s;
    if elapsed >= carry_s {
        *carry = None;
        return None;
    }
    let eased = smoothstep(elapsed / carry_s);
    let log = !std::mem::replace(&mut current.logged, true);
    Some(Carried {
        cap_mps: current.speed_mps * (1.0 - eased),
        drag_share: eased,
        log,
    })
}

/// What the carry asks of one air physics update.
#[derive(Debug, Copy, Clone, PartialEq)]
struct Carried {
    /// The cap, easing from the carried speed to nothing (the game's own cap).
    cap_mps: f32,
    /// The share of the game's drag that acts, easing from none to all.
    drag_share: f32,
    /// Whether to log the game's own settings: the carry's first update.
    log: bool,
}

impl Carried {
    /// `settings` with the cap raised to the carried one where it is higher, and the drag scaled
    /// by the share that acts. The drag of each axis is interpolated between its three elements by
    /// the stick, so scaling the elements scales it at any stick.
    fn apply(self, mut settings: CharacterAirMovementSettings) -> CharacterAirMovementSettings {
        if self.log {
            tracing::info!(
                target: "controllers",
                max_mps = settings.m_MaxVelocity,
                max_xz_mps = settings.m_MaxVelocityXZ,
                clamp_per_s = settings.m_ClampVelocitySpeed,
                drag_x = ?settings.m_DragX,
                drag_y = ?settings.m_DragY,
                drag_z = ?settings.m_DragZ,
                gravity_mps2 = settings.m_Gravity,
                carried_mps = self.cap_mps,
                "air: the carry takes over the air physics' cap and drag"
            );
        }
        if self.cap_mps > settings.m_MaxVelocity {
            settings.m_MaxVelocityXZ = settings.m_MaxVelocityXZ.max(self.cap_mps);
            settings.m_MaxVelocity = self.cap_mps;
        }
        let share = self.drag_share.clamp(0.0, 1.0);
        for drag in [
            &mut settings.m_DragX,
            &mut settings.m_DragY,
            &mut settings.m_DragZ,
        ] {
            drag.iter_mut().for_each(|element| *element *= share);
        }
        settings
    }
}

/// A carried speed, when it began, and whether its first update has been logged.
#[derive(Debug, Copy, Clone, PartialEq)]
struct Carry {
    speed_mps: f32,
    since: Stamp,
    logged: bool,
}

static CARRY: Mutex<Option<Carry>> = Mutex::new(None);

static CARRIED_UPDATES: Counter = Counter::new();

#[cfg(test)]
mod tests {
    use super::*;

    fn settings() -> CharacterAirMovementSettings {
        // SAFETY: a plain block of numbers, for which all zeroes is a value.
        let mut settings: CharacterAirMovementSettings = unsafe { std::mem::zeroed() };
        settings.m_MaxVelocity = 20.0;
        settings.m_MaxVelocityXZ = 15.0;
        settings.m_DragX = [1.0, 2.0, 3.0];
        settings.m_DragY = [0.5, 0.5, 0.5];
        settings.m_DragZ = [2.0, 2.0, 4.0];
        settings
    }

    #[test]
    fn the_carry_raises_the_cap_and_lets_the_drag_ease_in() {
        let carried = Carried {
            cap_mps: 30.0,
            drag_share: 0.25,
            log: false,
        };
        let out = carried.apply(settings());
        assert_eq!((out.m_MaxVelocity, out.m_MaxVelocityXZ), (30.0, 30.0));
        assert_eq!(out.m_DragX, [0.25, 0.5, 0.75]);
        assert_eq!(out.m_DragZ, [0.5, 0.5, 1.0]);
        // A cap below the game's leaves the game's, while the drag still eases in.
        let late = Carried {
            cap_mps: 5.0,
            drag_share: 0.5,
            ..carried
        };
        let out = late.apply(settings());
        assert_eq!((out.m_MaxVelocity, out.m_MaxVelocityXZ), (20.0, 15.0));
        assert_eq!(out.m_DragY, [0.25, 0.25, 0.25]);
    }
}
