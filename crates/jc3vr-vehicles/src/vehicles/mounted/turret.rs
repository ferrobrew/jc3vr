//! A vehicle gun's turret aimed by the hands: a manned gun's, and the driver's own.
//!
//! A vehicle gun turns on two powered hinges of the vehicle part it is mounted on, which the
//! weapon's own pre-simulation update drives toward a desired yaw and pitch each tick. The desired
//! angles come from the look input when the weapon turns from the stick for a player user
//! ([`WeaponBase::m_MountedInputIsControlledByWeapon`]), and from the aim target otherwise
//! ([`WeaponBase::UpdateMountedInput`] decides). The mod writes the hands' aim point as the aim
//! target, so a gun that turns from the stick ignores the hands.
//!
//! While the hands hold a gun's handles and their aim point is fresh, or the dominant hand aims the
//! weapons of the vehicle the player drives ([`crate::vehicles::driving::aim`]), the look-input path
//! is refused, so the update aims the hinges at the hands' point at the gun's own turn speeds and
//! within its limits. Otherwise the game's path runs, so a gamepad turns the turret as the game
//! does.
//!
//! [`WeaponBase::m_MountedInputIsControlledByWeapon`]: jc3gi::equipment::weapon::WeaponBase::m_MountedInputIsControlledByWeapon
//! [`WeaponBase::UpdateMountedInput`]: jc3gi::equipment::weapon::WeaponBase::UpdateMountedInput

use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

use detours_macro::detour;
use jc3gi::equipment::weapon::WeaponBase;
use jc3vr_core::game_ptr::GamePtr;
use re_utilities::hook_library::HookLibrary;

use crate::vehicles::{
    driving::aim::hand_aimed_vehicle,
    state::{is_mounted_weapon, mounted_target},
};

pub(crate) fn hook_library() -> HookLibrary {
    HookLibrary::new().with_static_binder(&UPDATE_MOUNTED_INPUT_BINDER)
}

/// How often the hands aimed a vehicle gun in place of the look input, for the debug UI.
pub fn hand_aimed_ticks() -> u64 {
    HAND_AIMED.load(Ordering::Relaxed)
}

#[detour(address = jc3gi::equipment::weapon::WeaponBase::UpdateMountedInput_ADDRESS)]
fn update_mounted_input(
    weapon: *mut WeaponBase,
    dt: f32,
    horizontal_angle: *mut f32,
    vertical_angle: *mut f32,
) -> bool {
    // SAFETY: the weapon's own pre-simulation update passes it live.
    let blending_out = unsafe { weapon.as_ref() }.is_none_or(|w| w.m_BlendOutMotors);
    let native = GamePtr::new(weapon);
    let manned = native.is_some_and(|w| is_mounted_weapon(w) && mounted_target(w).is_some());
    let aimed = native.filter(|_| !blending_out).and_then(|native| {
        if manned {
            Some(native.address())
        } else {
            // SAFETY: the pre-simulation update runs on the game thread, outside the parallel
            // phases.
            unsafe { hand_aimed_vehicle(native) }.map(GamePtr::address)
        }
    });
    if let Some(aimed) = aimed {
        HAND_AIMED.fetch_add(1, Ordering::Relaxed);
        if LAST_AIMED.swap(aimed, Ordering::Relaxed) != aimed {
            // SAFETY: as above.
            let stick =
                unsafe { weapon.as_ref() }.is_some_and(|w| w.m_MountedInputIsControlledByWeapon);
            tracing::info!(
                target: "controllers",
                manned,
                turns_from_stick = stick,
                "vehicle gun: the hands aim it in place of the look input"
            );
        }
        return false;
    }
    UPDATE_MOUNTED_INPUT
        .get()
        .unwrap()
        .call(weapon, dt, horizontal_angle, vertical_angle)
}

static HAND_AIMED: AtomicU64 = AtomicU64::new(0);

/// The address of the manned gun, or of the driven vehicle, whose guns the hands last aimed, so
/// that only a change is logged. It mixes the two and is only compared.
static LAST_AIMED: AtomicUsize = AtomicUsize::new(0);
