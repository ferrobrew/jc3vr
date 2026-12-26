//! The rounds written into the weapon: whole magazines and single rounds loaded, the native total
//! adopted into the chamber partition, chamber rounds ejected and fed, and a revolver's cylinder
//! dumped.

use jc3gi::equipment::weapon::WeaponBase;
use jc3vr_body::controllers::held::native::gun_count;
use jc3vr_core::game_ptr::GamePtr;

use crate::controllers::weapons::{
    dual_wield::single,
    engine::{credit_reserve, gun_at_mut, reserve},
    hold::armed,
    reload::{
        ammo,
        ammo::{Ammo, NativeAmmo},
        chamber::Chamber,
        engine::{magazine_part, owned_handle, read, unlimited, user_mut},
    },
};

/// Seat a magazine of `rounds` from the world into the weapon at `address`: the rounds still
/// counted in the weapon go back to the reserve, the magazine holds the seated magazine's rounds
/// and the magazine part shows again. The retained-magazine admission has already checked its size.
///
/// # Safety
///
/// The weapon must be owned and live on the input thread, outside the world update.
pub(crate) unsafe fn load_rounds(address: GamePtr<WeaponBase>, rounds: i32) {
    let Some(mut source) = (unsafe { owned_handle(address) }) else {
        return;
    };
    let weapon = unsafe { source.as_mut() };
    unsafe { armed::release_fire(weapon) };
    let partition = current_ammo(weapon);
    let chambers = partition.map_or(0, Ammo::chamber_rounds);
    let leftover = weapon.m_MagazineAmmo.max(0) - chambers;
    let unlimited = unsafe { unlimited(weapon) };
    if !unlimited && let Some(user) = unsafe { user_mut(weapon) } {
        unsafe { credit_reserve(user, weapon, leftover) };
    }
    let total = ammo::change(address, |ammo| {
        ammo.insert(rounds);
        ammo.total()
    })
    .unwrap_or(rounds);
    unsafe { weapon.SetMagazineAmmo(total) };
    weapon.m_KeepReloading = false;
    weapon.m_WeaponIsWithoutMagazine = false;
    unsafe { show_magazine(weapon) };
}

/// Load a whole magazine into the weapon at `address` through its own reload, show its magazine
/// part again, and end a shell-by-shell reload's loop. With `replace_spent`, the round the fresh
/// one replaces (a one-round launcher's spent round) is discarded first: its count and any burst
/// it left unfinished go with it, so the reload draws a whole fresh round from the reserve.
/// Returns whether it loaded: the reload refilled the magazine, or the magazine was out and is in
/// again with rounds in it (the rounds of a magazine that left the gun still counted in it, which
/// the reload leaves where they are).
///
/// # Safety
///
/// The weapon must be owned and live on the input thread, outside the world update.
pub unsafe fn load_full(address: GamePtr<WeaponBase>, replace_spent: bool) -> bool {
    let Some(mut source) = (unsafe { owned_handle(address) }) else {
        return false;
    };
    let weapon = unsafe { source.as_mut() };
    unsafe { armed::release_fire(weapon) };
    let was_out = weapon.m_WeaponIsWithoutMagazine;
    if replace_spent {
        unsafe { discard_spent_round(weapon) };
    }
    let partition = current_ammo(weapon);
    let chambers = partition.map_or(0, Ammo::chamber_rounds);
    ammo::magazine_only(address, true);
    if let Some(partition) = partition {
        unsafe { weapon.SetMagazineAmmo(partition.reload_start()) };
    }
    let refilled = unsafe { weapon.Reload() };
    // The game's reload fills a single pistol to the pair's size; it holds half.
    if let Some(user) = unsafe { user_mut(weapon) } {
        unsafe { single::clamp_magazine(user, weapon) };
    }
    let magazine = weapon.m_MagazineAmmo.max(0);
    if chambers > 0 {
        unsafe { weapon.SetMagazineAmmo(magazine + chambers) };
    }
    ammo::change(address, |ammo| ammo.reload_finish(magazine));
    ammo::magazine_only(address, false);
    weapon.m_KeepReloading = false;
    weapon.m_WeaponIsWithoutMagazine = false;
    unsafe { show_magazine(weapon) };
    refilled || (was_out && weapon.m_MagazineAmmo > 0)
}

/// Discard the spent round of a one-round launcher before a fresh one replaces it: empty its
/// magazine and end each gun's burst ([`WeaponData::m_BurstShotsLeft`]). A burst counts its round
/// against the magazine only at its last shot ([`WeaponBase::ConsumeAmmoBase`]), so a burst cut
/// short leaves the spent round's count in the magazine, where the reload would see a full
/// magazine and refill nothing; a burst left running would fire the fresh round at once.
///
/// [`WeaponBase::ConsumeAmmoBase`]: jc3gi::equipment::weapon::WeaponBase::ConsumeAmmoBase
/// [`WeaponData::m_BurstShotsLeft`]: jc3gi::equipment::weapon::WeaponData::m_BurstShotsLeft
///
/// # Safety
///
/// As [`load_full`].
unsafe fn discard_spent_round(weapon: &mut WeaponBase) {
    for index in 0..unsafe { gun_count(weapon) } {
        if let Some(gun) = unsafe { gun_at_mut(weapon, index) } {
            gun.m_BurstShotsLeft = 0;
        }
    }
    if weapon.m_MagazineAmmo != 0 {
        unsafe { weapon.SetMagazineAmmo(0) };
    }
}

/// Load one round into the weapon at `address`, taking it from the reserve unless the ammunition
/// is unlimited. Returns whether it loaded.
///
/// # Safety
///
/// The weapon must be owned and live on the input thread, outside the world update.
pub(crate) unsafe fn load_one(address: GamePtr<WeaponBase>) -> bool {
    let Some(mut source) = (unsafe { owned_handle(address) }) else {
        return false;
    };
    let weapon = unsafe { source.as_mut() };
    current_ammo(weapon);
    if !unsafe { read(weapon) }.has_space() {
        return false;
    }
    unsafe { armed::release_fire(weapon) };
    let unlimited = unsafe { unlimited(weapon) };
    let reserve = unsafe { reserve(weapon) };
    if !unlimited && reserve <= 0 {
        return false;
    }
    let ammo = weapon.m_MagazineAmmo.max(0) + 1;
    unsafe { weapon.SetMagazineAmmo(ammo) };
    if !unlimited && let Some(user) = unsafe { user_mut(weapon) } {
        let ammo_type = weapon.m_AmmunitionType;
        unsafe { user.m_Inventory.SetAmmoCount(ammo_type, reserve - 1, true) };
    }
    weapon.m_WeaponIsWithoutMagazine = false;
    current_ammo(weapon);
    true
}

/// Write the native loaded total of the weapon at `address` and adopt it into the chamber
/// partition, which keeps its chambers and gives the rest to the magazine. Returns whether the
/// weapon was found.
///
/// # Safety
///
/// The weapon must be owned and live on the input thread, outside the world update.
pub(crate) unsafe fn set_loaded(address: GamePtr<WeaponBase>, total: i32) -> bool {
    let Some(mut source) = (unsafe { owned_handle(address) }) else {
        return false;
    };
    let weapon = unsafe { source.as_mut() };
    unsafe { weapon.SetMagazineAmmo(total) };
    current_ammo(weapon);
    true
}

/// Adopt `total` into the chamber partition of the weapon at `address` with its magazine in, as the
/// shot's native total before it is written. Returns `total`.
pub(crate) fn refill_partition(address: GamePtr<WeaponBase>, total: i32) -> i32 {
    ammo::change(address, |ammo| {
        ammo.reconcile(NativeAmmo { total, out: false });
    });
    total
}

pub(crate) unsafe fn set_shot_ammo(address: GamePtr<WeaponBase>, total: i32) {
    if let Some(mut source) = unsafe { owned_handle(address) } {
        unsafe { source.as_mut().SetMagazineAmmo(total) };
    }
}

fn current_ammo(weapon: &WeaponBase) -> Option<Ammo> {
    ammo::change(GamePtr::from_ref(weapon), |ammo| {
        ammo.reconcile(NativeAmmo {
            total: weapon.m_MagazineAmmo,
            out: weapon.m_WeaponIsWithoutMagazine,
        });
        *ammo
    })
}

/// Read the current loaded-round count and magazine presence after this tick's reload operations.
///
/// # Safety
///
/// The weapon must be owned and live on the input thread, outside the world update.
pub(crate) unsafe fn action_ammo(address: GamePtr<WeaponBase>) -> Option<(i32, bool)> {
    let weapon = unsafe { &*address.as_ptr() };
    Some((
        current_ammo(weapon).map_or(weapon.m_MagazineAmmo.max(0), |ammo| ammo.magazine),
        !weapon.m_WeaponIsWithoutMagazine,
    ))
}

/// Discard a live round extracted by a hand-worked action, without firing or refunding it.
///
/// # Safety
///
/// The weapon must be owned and live on the input thread, outside the world update.
pub(crate) unsafe fn eject_chamber_round(
    address: GamePtr<WeaponBase>,
    gun: usize,
) -> Option<(i32, bool)> {
    let mut source = unsafe { owned_handle(address) }?;
    let weapon = unsafe { source.as_mut() };
    let partition = current_ammo(weapon);
    let total = if partition.is_some() {
        ammo::change(address, |ammo| {
            ammo.eject(gun);
            ammo.total()
        })?
    } else {
        (weapon.m_MagazineAmmo - 1).max(0)
    };
    // ConsumeAmmo also changes burst state and can debit reserve ammunition. A rack only discards
    // the chamber-owned round; SetMagazineAmmo keeps the native HUD in sync.
    unsafe { weapon.SetMagazineAmmo(total) };
    unsafe { action_ammo(address) }
}

pub(crate) fn feed_chamber(address: GamePtr<WeaponBase>, gun: usize) -> Option<Chamber> {
    ammo::change(address, |ammo| ammo.feed(gun))
}

/// Empty a revolver's cylinder, its chambers dumped: the rounds still in it go back to the reserve
/// unless the ammunition is unlimited. Returns how many rounds it held.
///
/// # Safety
///
/// The weapon must be owned and live on the input thread, outside the world update.
pub(crate) unsafe fn dump_cylinder(address: GamePtr<WeaponBase>) -> Option<i32> {
    let mut source = unsafe { owned_handle(address) }?;
    let weapon = unsafe { source.as_mut() };
    let rounds = weapon.m_MagazineAmmo.max(0);
    if !unsafe { unlimited(weapon) }
        && let Some(user) = unsafe { user_mut(weapon) }
    {
        unsafe { credit_reserve(user, weapon, rounds) };
    }
    if weapon.m_MagazineAmmo != 0 {
        unsafe { weapon.SetMagazineAmmo(0) };
    }
    current_ammo(weapon);
    Some(rounds)
}

/// Show the weapon's magazine part, as the reload clips' enable message does.
unsafe fn show_magazine(weapon: &WeaponBase) {
    if let Some(part) = unsafe { magazine_part(weapon) }
        && !part.m_Enabled
    {
        unsafe { part.Enable(true) };
    }
}
