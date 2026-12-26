//! The native weapon object's accessors: the guns in its gun list. Pure pointer reads, shared by
//! the hands' render-time late update and the weapon handling.

use std::ptr::NonNull;

use jc3gi::equipment::weapon::{WeaponBase, WeaponData};

/// How many guns `weapon`'s gun list holds, a single pistol's hidden second gun included.
///
/// # Safety
///
/// `weapon` must be live.
pub unsafe fn gun_count(weapon: &WeaponBase) -> usize {
    let list = &weapon.m_lWeaponData;
    if list.m_Begin.is_null() || list.m_End < list.m_Begin {
        0
    } else {
        unsafe { list.m_End.offset_from(list.m_Begin) as usize }
    }
}

/// Gun `index` of `weapon`, as its list points to it: each gun is its own object, not part of the
/// weapon.
///
/// # Safety
///
/// `weapon` must be live.
pub unsafe fn gun_ptr(weapon: &WeaponBase, index: usize) -> Option<NonNull<WeaponData>> {
    if index >= unsafe { gun_count(weapon) } {
        return None;
    }
    NonNull::new(unsafe { *weapon.m_lWeaponData.m_Begin.add(index) })
}
