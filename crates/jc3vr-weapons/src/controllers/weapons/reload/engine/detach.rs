//! The magazine's detachment: the spare prop thrown as the game's throw-away-magazine message
//! throws it, its retention as a loose magazine, and the spare props a gun borrows from another
//! weapon.

use std::{ffi::CString, ptr::NonNull};

use glam::{Mat4, Vec3};
use jc3gi::{
    character::character::Character,
    equipment::weapon::{WeaponBase, WeaponData},
    physics::RigidObject,
    spawn_system::SpawnSystem,
    types::math::Matrix4,
};
use jc3vr_body::controllers::held::native::{gun_count, gun_ptr};
use jc3vr_core::game_ptr::GamePtr;
use parking_lot::Mutex;

use crate::controllers::weapons::reload::{
    ammo,
    ammo::NativeAmmo,
    engine::{magazine_part, owned_handle, show_magazine_part, unlimited},
    loose,
    loose::{EjectRounds, Loose, Retention},
    wells,
};

/// Drop the magazine of gun `index` of the weapon at `address` as the game's throw-away-magazine
/// message does: the spare prop thrown from the magazine part (hiding it) or from the gun, the next
/// spare requested, and the magazine-out flag set.
///
/// # Safety
///
/// `address` must have just been resolved from the current character's owned inventory, and this
/// call must execute inside the native serial post-physics character callback.
pub(crate) unsafe fn detach_serial(
    address: GamePtr<WeaponBase>,
    index: usize,
    retention: Option<&Retention>,
) -> DetachOutcome {
    unsafe { detach_magazine(address, index, retention.is_some(), retention) }
}

/// The engine drop and retention are separate operations with separate accounting.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(crate) enum DetachOutcome {
    NoThrow,
    /// The prop could not be retained; rounds remain in the weapon for native reload accounting.
    DroppedUnretained,
    Retained(Loose),
}

unsafe fn detach_magazine(
    address: GamePtr<WeaponBase>,
    index: usize,
    retain: bool,
    reserved: Option<&Retention>,
) -> DetachOutcome {
    let Some(source) = (unsafe { owned_handle(address) }) else {
        return DetachOutcome::NoThrow;
    };
    let weapon = source.as_ptr();
    let Some(DetachInputs {
        character,
        part,
        rounds,
        gun,
        spare,
    }) = (unsafe { detach_inputs(weapon, index) })
    else {
        return DetachOutcome::NoThrow;
    };
    let origin = unsafe { weapon.as_ref() }
        .and_then(|w| wells::lookup(w.m_WeaponNameHash))
        .and_then(|e| e.spare_origin_m)
        .filter(|o| o.is_finite());
    let partition = ammo::change(address, |ammo| {
        ammo.reconcile(NativeAmmo {
            total: rounds,
            out: false,
        });
        *ammo
    });
    let unlimited = unsafe { weapon.as_ref() }.is_some_and(|w| unsafe { unlimited(w) });
    let magazine_rounds =
        dropped_magazine_rounds(unlimited, partition.map_or(rounds, |ammo| ammo.magazine));
    let execute = |retention: Option<&Retention>| {
        if retention.is_some_and(|r| !r.matches(GamePtr::from(gun), spare)) {
            return DetachOutcome::NoThrow;
        }
        // No owner borrow crosses either engine call: both can re-enter the owner through old pointers.
        // A gun without its spare prop yet has nothing to throw: the magazine leaves with no prop,
        // its part hidden as the throw would hide it, and the spawn after it requests the next
        // spare.
        let throw = || {
            if spare.is_none() {
                unsafe { show_magazine_part(address, false) };
                true
            } else {
                unsafe { throw_spare(gun.as_ptr(), character, part, origin) }
            }
        };
        let (thrown, retained) = if let Some(retention) = retention {
            EjectRounds::with(retention, magazine_rounds, throw)
        } else {
            (throw(), None)
        };
        finish_detach(
            (thrown, retained),
            || unsafe { (*gun.as_ptr()).SpawnMagazineObject() },
            |retained| unsafe {
                (&raw mut (*weapon).m_WeaponIsWithoutMagazine).write(true);
                if let Some(total) = ammo::change(address, |ammo| {
                    ammo.detach(retained);
                    ammo.total()
                }) {
                    (*weapon).SetMagazineAmmo(total);
                } else if retained {
                    (*weapon).SetMagazineAmmo(0);
                }
            },
        )
    };
    if !retain || spare.is_none() {
        execute(None)
    } else if let Some(reserved) = reserved {
        execute(Some(reserved))
    } else {
        loose::with_admission(
            || Retention::reserve(GamePtr::from(gun), spare),
            DetachOutcome::NoThrow,
            |reservation| execute(Some(reservation)),
        )
    }
}

/// What a detach reads from the weapon before any engine call can change it.
struct DetachInputs {
    character: *mut Character,
    part: u32,
    rounds: i32,
    gun: NonNull<WeaponData>,
    spare: Option<GamePtr<RigidObject>>,
}

unsafe fn detach_inputs(weapon: *mut WeaponBase, index: usize) -> Option<DetachInputs> {
    let (character, rounds) = {
        let base = unsafe { weapon.as_ref() }?;
        if base.m_WeaponIsWithoutMagazine {
            return None;
        }
        (base.m_User[0] as *mut Character, base.m_MagazineAmmo.max(0))
    };
    let part = unsafe { magazine_part(weapon) }
        .map_or(WeaponData::NO_MAGAZINE_MODEL_NAME_HASH, |p| p.m_NameHash);
    let gun = unsafe { gun_ptr(weapon.as_ref()?, index) }?;
    let spare = GamePtr::new(unsafe { gun.as_ref() }.m_MagazineObject.px);
    Some(DetachInputs {
        character,
        part,
        rounds,
        gun,
        spare,
    })
}

/// Drop `gun`'s spare magazine for `character` from the part `part`. A gun with no magazine part
/// drops it from its own transform; one that borrows another weapon's spare
/// ([`wells::WellEntry::spare_from`]) drops it from its transform moved to where the borrowed
/// model's origin sits seated, `origin`, so it leaves from the built-in magazine. The transform is
/// moved only for the call and put back after.
///
/// # Safety
///
/// As [`WeaponData::ThrowAwayMagazineObject`]: the gun is live, on the thread the drop runs on.
unsafe fn throw_spare(
    gun: *mut WeaponData,
    character: *mut Character,
    part: u32,
    origin: Option<Vec3>,
) -> bool {
    let Some(origin) = origin.filter(|_| part == WeaponData::NO_MAGAZINE_MODEL_NAME_HASH) else {
        return unsafe { (*gun).ThrowAwayMagazineObject(character, part) };
    };
    let world = unsafe { &raw mut (*gun).m_WorldMatrixT1 };
    let saved = unsafe { world.read() };
    let moved = Mat4::from(saved) * Mat4::from_translation(origin);
    unsafe { world.write(Matrix4::from(moved)) };
    let thrown = unsafe { (*gun).ThrowAwayMagazineObject(character, part) };
    unsafe { world.write(saved) };
    thrown
}

/// Give each gun of the weapon at `address` that has no magazine prop the spare magazine prop the
/// wells table borrows for it ([`wells::WellEntry::spare_from`]), and request its first spare, so
/// the game spawns, drops, and respawns the borrowed prop as it does a gun's own. Returns whether
/// a gun took the borrowed tag this call. `name_hash` is the weapon's, as read this tick.
///
/// # Safety
///
/// The game thread, before the world update; the weapon is the local player's, read this tick.
pub(crate) unsafe fn borrow_spare(address: GamePtr<WeaponBase>, name_hash: u32) -> bool {
    let Some(tag) = wells::lookup(name_hash).and_then(|e| e.spare_from.as_deref()) else {
        return false;
    };
    let Some(mut source) = (unsafe { owned_handle(address) }) else {
        return false;
    };
    let weapon = unsafe { source.as_mut() };
    let mut unique = None;
    let mut borrowed = false;
    for index in 0..unsafe { gun_count(weapon) } {
        let Some(gun) = (unsafe { gun_ptr(weapon, index) }) else {
            continue;
        };
        let gun = gun.as_ptr();
        if unsafe { (*gun).m_MagazineUniqueTag } != WeaponData::NO_MAGAZINE_UNIQUE_TAG {
            continue;
        }
        let Some(resolved) = *unique.get_or_insert_with(|| unsafe { unique_tag(tag) }) else {
            return borrowed;
        };
        unsafe {
            (*gun).m_MagazineUniqueTag = resolved;
            (*gun).SpawnMagazineObject();
        }
        borrowed = true;
    }
    if borrowed {
        tracing::info!(
            target: "controllers",
            weapon = format_args!("{:#010x}", weapon.m_WeaponNameHash),
            tag,
            "reload: the gun borrows another weapon's spare magazine"
        );
    }
    borrowed
}

/// The spawn system's unique tag for the tag string `tag`, or `None` when it names no definition.
/// The definitions are built once when the system initializes, so each tag is resolved once.
///
/// # Safety
///
/// The game thread.
unsafe fn unique_tag(tag: &str) -> Option<i32> {
    static RESOLVED: Mutex<Vec<(String, Option<i32>)>> = Mutex::new(Vec::new());
    if let Some((_, unique)) = RESOLVED.lock().iter().find(|(t, _)| t == tag) {
        return *unique;
    }
    let tags = CString::new(tag).ok()?;
    let system = unsafe { SpawnSystem::get() }?;
    let unique = Some(unsafe { system.GetUniqueTag(tags.as_ptr().cast()) }).filter(|&u| u != 0);
    if unique.is_none() {
        tracing::warn!(
            target: "controllers",
            tag,
            "reload: the borrowed spare magazine's tag names no spawn definition"
        );
    }
    RESOLVED.lock().push((tag.to_owned(), unique));
    unique
}

/// The rounds a dropped magazine carries into the world, of the `magazine` rounds it held. With
/// unlimited rounds every seated magazine is kept full, so a dropped one carries none of its own: a
/// magazine from the world is filled once it seats, and none of the rounds the unlimited
/// ammunition made can reach a later finite load through it.
pub(crate) fn dropped_magazine_rounds(unlimited: bool, magazine: i32) -> i32 {
    if unlimited { 0 } else { magazine.max(0) }
}

pub(crate) fn finish_detach(
    result: (bool, Option<Loose>),
    spawn: impl FnOnce(),
    commit: impl FnOnce(bool),
) -> DetachOutcome {
    let (thrown, retained) = result;
    if !thrown {
        return DetachOutcome::NoThrow;
    }
    spawn();
    commit(retained.is_some());
    retained.map_or(DetachOutcome::DroppedUnretained, DetachOutcome::Retained)
}
