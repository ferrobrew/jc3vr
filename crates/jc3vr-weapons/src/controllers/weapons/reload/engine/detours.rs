//! The reload's detours: the reload start, each gun's update, and the bolt rifle's update.

use detours_macro::detour;
use jc3gi::{
    character::character::Character,
    equipment::weapon::{SniperWeapon, WeaponBase, WeaponData, WeaponInputs},
    types::math::Vector3,
};
use jc3vr_body::controllers::hands::ik;
use jc3vr_core::game_ptr::GamePtr;
use re_utilities::hook_library::HookLibrary;

use crate::controllers::weapons::{empty, fire, hold::armed, reload::gate};

pub(crate) fn hook_library() -> HookLibrary {
    HookLibrary::new()
        .with_static_binder(&START_RELOADING_WIELDING_WEAPON_BINDER)
        .with_static_binder(&SNIPER_UPDATE_FROM_USER_POST_SIM_PARALLEL_BINDER)
        .with_static_binder(&UPDATE_WEAPON_PARALLEL_BINDER)
}

/// A character's reload start, refused while the empty-gun check refuses it or while the local
/// player's weapon is reloaded by hand (see [`gate`]).
#[detour(address = jc3gi::character::character::Character::StartReloadingWieldingWeapon_ADDRESS)]
fn start_reloading_wielding_weapon(character: *mut Character) {
    let local = ik::local_character();
    // The per-hand tick's guns each ask for the wielded weapon's reload from their own check.
    // SAFETY: the game passes the live character whose reload it starts.
    let is_local = unsafe { character.as_ref() }.is_some_and(|c| c.m_IsLocalCharacter);
    if empty::refuses_check_request(character)
        || gate::stops_reload(GamePtr::new(character), local, is_local)
    {
        return;
    }
    START_RELOADING_WIELDING_WEAPON
        .get()
        .unwrap()
        .call(character);
}

/// A gun's update, with its fire inputs zeroed for the call while the reload holds the local
/// player's gun from firing.
#[detour(address = WeaponBase::UpdateWeapon_Parallel_ADDRESS)]
fn update_weapon_parallel(
    weapon: *mut WeaponBase,
    dt: f32,
    gun_data: *mut WeaponData,
    input: *const WeaponInputs,
) -> bool {
    let blocked = unsafe { weapon.as_ref() }
        .filter(|weapon| weapon.m_IsUserLocalPlayer)
        .is_some_and(|weapon| {
            unsafe { fire::gun_hand(weapon, gun_data) }
                .is_some_and(|hand| gate::holds_fire(GamePtr::from_ref(weapon), hand))
        });
    if blocked && let Some(weapon) = unsafe { weapon.as_mut() } {
        unsafe { armed::release_fire(weapon) };
    }
    let filtered = unsafe { input.as_ref() }.map(|input| reload_input(*input, blocked));
    let input = filtered.as_ref().map_or(input, |input| input as *const _);
    UPDATE_WEAPON_PARALLEL
        .get()
        .unwrap()
        .call(weapon, dt, gun_data, input)
}

fn reload_input(input: WeaponInputs, blocked: bool) -> WeaponInputs {
    if blocked {
        WeaponInputs {
            m_PrimaryFireInput: 0.0,
            m_SecondaryFireInput: 0.0,
        }
    } else {
        input
    }
}

/// The bolt rifle's update, with its bolt-action setting cleared for the call and its bolt lock
/// cleared once the trigger is let go.
#[detour(address = jc3gi::equipment::weapon::SniperWeapon::UpdateFromUserPostSim_Parallel_ADDRESS)]
fn sniper_update_from_user_post_sim_parallel(
    sniper: *mut SniperWeapon,
    dt: f32,
    aim_position: *const Vector3,
    input: *const WeaponInputs,
) {
    let original = || {
        SNIPER_UPDATE_FROM_USER_POST_SIM_PARALLEL
            .get()
            .unwrap()
            .call(sniper, dt, aim_position, input)
    };
    let local =
        unsafe { sniper.cast::<WeaponBase>().as_ref() }.is_some_and(|w| w.m_IsUserLocalPlayer);
    let native = GamePtr::new(sniper.cast::<WeaponBase>());
    if !(local && native.is_some_and(gate::self_cycling)) {
        return original();
    }
    let Some(s) = (unsafe { sniper.as_mut() }) else {
        return original();
    };
    let bolt_action = std::mem::replace(&mut s.m_BoltAction, false);
    original();
    let Some(s) = (unsafe { sniper.as_mut() }) else {
        return;
    };
    s.m_BoltAction = bolt_action;
    // SAFETY: the update's own input and its weapon's tuning, live for the call.
    let released = unsafe { input.as_ref() }.is_some_and(|input| {
        let tuning = unsafe { sniper.cast::<WeaponBase>().as_ref() }
            .and_then(|w| unsafe { w.m_Tuning.as_ref() });
        trigger_released(
            input.m_PrimaryFireInput,
            tuning.map(|t| t.m_trigger_sensitivity),
        )
    });
    if released {
        s.m_HasFiredThisInput = false;
    }
}

/// Whether a primary trigger reading of `input` counts as let go against the weapon's thresholds
/// ([`WeaponTuning::m_trigger_sensitivity`]): at or below the value a pulled trigger must stay
/// above, or at rest without thresholds.
///
/// [`WeaponTuning::m_trigger_sensitivity`]: jc3gi::equipment::weapon::WeaponTuning::m_trigger_sensitivity
pub(super) fn trigger_released(input: f32, sensitivity: Option<[f32; 2]>) -> bool {
    let hold = sensitivity.map_or(0.0, |[_, hold]| hold);
    input.is_finite() && input <= hold.max(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reload_hold_masks_only_the_current_call_and_preserves_future_input() {
        let input = WeaponInputs {
            m_PrimaryFireInput: 1.0,
            m_SecondaryFireInput: 0.75,
        };
        let blocked = reload_input(input, true);
        assert_eq!(blocked.m_PrimaryFireInput, 0.0);
        assert_eq!(blocked.m_SecondaryFireInput, 0.0);
        assert_eq!(input.m_PrimaryFireInput, 1.0);
        assert_eq!(input.m_SecondaryFireInput, 0.75);
        let resumed = reload_input(input, false);
        assert_eq!(resumed.m_PrimaryFireInput, input.m_PrimaryFireInput);
        assert_eq!(resumed.m_SecondaryFireInput, input.m_SecondaryFireInput);
    }

    #[test]
    fn the_bolt_lock_clears_once_the_trigger_falls_below_its_hold() {
        let thresholds = Some([0.5, 0.2]);
        assert!(!trigger_released(1.0, thresholds));
        assert!(!trigger_released(0.3, thresholds));
        assert!(trigger_released(0.2, thresholds));
        assert!(trigger_released(0.0, thresholds));
        assert!(trigger_released(0.0, None));
        assert!(!trigger_released(0.1, None));
        assert!(!trigger_released(f32::NAN, thresholds));
    }
}
