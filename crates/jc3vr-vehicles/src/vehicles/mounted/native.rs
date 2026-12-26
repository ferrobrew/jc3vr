//! The native mount constraints and pickup prompt a physically gripped mounted weapon uses, and
//! the vehicle it is mounted on.

use jc3gi::{
    equipment::weapon::WeaponBase,
    game::GameObject,
    interaction::{InteractionContext, InteractionContextFlags},
    physics::{Constraint, ConstraintFlags},
    vehicle::vehicle::Vehicle,
};
use jc3vr_body::controllers::physics::{
    refs::{Strong, Weak},
    vehicles::vehicle_of,
};
use jc3vr_core::game_ptr::GamePtr;

/// One mount constraint whose motor the mounted aim drives.
pub(super) struct Motor {
    weak: Weak,
    enabled: bool,
}

impl Motor {
    /// Stop the motor driving the gun while the hands hold it.
    ///
    /// # Safety
    /// The game thread; the constraint's weak reference is live.
    pub(super) unsafe fn disable(&self) {
        let Some(alive) = self.weak.lock() else {
            return;
        };
        let Some(constraint) = (unsafe { constraint(&alive) }) else {
            return;
        };
        let constraint = unsafe { &mut *constraint };
        if constraint.m_Flags.contains(ConstraintFlags::MOTOR_ENABLED) {
            unsafe { constraint.DisableMotor() };
        }
    }

    /// Put the motor back if it was driving before the hands took the gun.
    ///
    /// # Safety
    /// The game thread; the constraint's weak reference is live.
    pub(super) unsafe fn restore(&self) {
        if !self.enabled {
            return;
        }
        let Some(alive) = self.weak.lock() else {
            return;
        };
        let Some(constraint) = (unsafe { constraint(&alive) }) else {
            return;
        };
        let constraint = unsafe { &mut *constraint };
        if !constraint.m_Flags.contains(ConstraintFlags::MOTOR_ENABLED) {
            unsafe { constraint.EnableMotor() };
        }
    }
}

/// The pickup interaction context whose prompt the game offers while the hands hold the gun.
pub(super) struct Prompt {
    weak: Weak,
    disabled: bool,
}

impl Prompt {
    /// Hide the use prompt for as long as the hands hold the gun.
    ///
    /// # Safety
    /// The game thread; the context's weak reference is live.
    pub(super) unsafe fn suppress(&mut self) {
        let Some(alive) = self.weak.lock() else {
            return;
        };
        let object = alive.object();
        let context = unsafe { &*(object as *const InteractionContext) };
        let enabled = context.m_Flags.contains(InteractionContextFlags::ENABLED);
        if suppress(enabled, &mut self.disabled) {
            unsafe { (*object).Enable(false) };
        }
    }

    /// Put the prompt back if this module hid it.
    ///
    /// # Safety
    /// The game thread; the context's weak reference is live.
    pub(super) unsafe fn restore(&mut self) {
        if !self.disabled {
            return;
        }
        let Some(alive) = self.weak.lock() else {
            return;
        };
        let object = alive.object();
        let context = unsafe { &*(object as *const InteractionContext) };
        let enabled = context.m_Flags.contains(InteractionContextFlags::ENABLED);
        if restore(enabled, &mut self.disabled) {
            unsafe { (*object).Enable(true) };
        }
    }
}

/// The prompt's hide decision: whether the game's context must be disabled. The prompt is hidden
/// again whenever the game re-enables it while the hands still hold the gun.
fn suppress(enabled: bool, hidden: &mut bool) -> bool {
    if !enabled {
        return false;
    }
    *hidden = true;
    true
}

/// The prompt's restore decision: whether the game's context must be enabled again. The prompt is
/// restored only when this module hid it and the game has not enabled it since.
fn restore(enabled: bool, hidden: &mut bool) -> bool {
    if !*hidden {
        return false;
    }
    *hidden = false;
    !enabled
}

/// The mount constraints of a mounted weapon, deduplicated by control block. A constraint whose
/// weak reference is empty or does not resolve to a [`Constraint`] is skipped.
///
/// # Safety
/// The weapon is live on the game thread.
pub(super) unsafe fn motors(weapon: &WeaponBase) -> Vec<Motor> {
    let sources = [
        &weapon.m_ConstraintHorizontal,
        &weapon.m_ConstraintVertical[0],
        &weapon.m_ConstraintVertical[1],
    ];
    let mut seen = Vec::new();
    let mut motors = Vec::new();
    for source in sources {
        if source.pn.is_null() || seen.contains(&(source.px as usize, source.pn as usize)) {
            continue;
        }
        seen.push((source.px as usize, source.pn as usize));
        let weak = unsafe { Weak::of(source) };
        let Some(alive) = weak.lock() else {
            continue;
        };
        let Some(constraint) = (unsafe { constraint(&alive) }) else {
            continue;
        };
        let enabled = unsafe { &*constraint }
            .m_Flags
            .contains(ConstraintFlags::MOTOR_ENABLED);
        motors.push(Motor { weak, enabled });
    }
    motors
}

/// The constraints that hold a mounted weapon on its mount: the attach constraint and the
/// horizontal and vertical hinges, deduplicated by control block. Taken before the weapon is
/// detached, since the drop clears the weapon's references to them.
///
/// # Safety
/// The weapon is live on the game thread.
pub(super) unsafe fn mount_constraints(weapon: &WeaponBase) -> Vec<Weak> {
    let sources = [
        &weapon.m_ConstraintAttach,
        &weapon.m_ConstraintHorizontal,
        &weapon.m_ConstraintVertical[0],
        &weapon.m_ConstraintVertical[1],
    ];
    let mut seen = Vec::new();
    sources
        .into_iter()
        .filter(|source| !source.pn.is_null())
        .filter(|source| {
            let key = (source.px as usize, source.pn as usize);
            let fresh = !seen.contains(&key);
            seen.push(key);
            fresh
        })
        .map(|source| unsafe { Weak::of(source) })
        .collect()
}

/// Disable the constraints `constraints` in the physics world, freeing a torn weapon from its
/// mount: the drop removes only the attach constraint, and the hinges left enabled kept a gun torn
/// off a tripod on it. Returns how many were disabled.
///
/// # Safety
/// The game thread, outside the physics step.
pub(super) unsafe fn free_from_mount(constraints: &[Weak]) -> usize {
    let mut freed = 0;
    for weak in constraints {
        let Some(alive) = weak.lock() else {
            continue;
        };
        if unsafe { constraint(&alive) }.is_none() {
            continue;
        }
        // SAFETY: the strong reference keeps the constraint alive; its game object is at its start.
        unsafe { (*alive.object()).Enable(false) };
        freed += 1;
    }
    freed
}

/// The weapon's pickup prompt, if it has one.
///
/// # Safety
/// The weapon is live on the game thread, and its interaction context lives with it.
pub(super) unsafe fn prompt(weapon: &mut WeaponBase) -> Option<Prompt> {
    let context = unsafe { weapon.GetPickupContext() };
    if context.is_null() {
        return None;
    }
    let object = context.cast::<GameObject>();
    let weak = unsafe { Weak::of(&(*object).m_WeakThis) };
    weak.lock().map(|_| Prompt {
        weak,
        disabled: false,
    })
}

/// The vehicle the weapon is mounted on: the one its holder belongs to. `None` for a standalone
/// gun, whose holder is no vehicle or part of one, and for a gun without a holder.
///
/// # Safety
/// The weapon is live on the game thread.
pub(super) unsafe fn mounted_vehicle(weapon: &WeaponBase) -> Option<GamePtr<Vehicle>> {
    if weapon.m_Holder.pn.is_null() {
        return None;
    }
    let holder = unsafe { Weak::of(&weapon.m_Holder) }.lock()?;
    // The holder's reference names its `CGameObject` subobject; the vehicle test wants the physics
    // game object it belongs to.
    let holder = unsafe { GamePtr::new(holder.object())?.owning_physics_object() }?;
    unsafe { vehicle_of(holder) }
}

/// Whether the weapon is in the middle of a deferred start/stop/equip/unequip/drop. A temporary
/// shooter must not be written while one of those will run on the next pre-simulation update.
pub(super) fn lifecycle_pending(weapon: &WeaponBase) -> bool {
    weapon.m_DeferredStartUsing
        || weapon.m_DeferredStopUsing
        || weapon.m_DeferredEquip
        || weapon.m_DeferredUnequip
        || weapon.m_DeferredDrop
}

/// The constraint behind a locked weak reference, if the object is one.
unsafe fn constraint(alive: &Strong) -> Option<*mut Constraint> {
    let object = alive.object();
    if !unsafe { (*object).IsType(Constraint::TYPE_ID()) } {
        return None;
    }
    Some(object as *mut Constraint)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_prompt_is_hidden_while_held_and_restored_once() {
        let mut hidden = false;
        assert!(suppress(true, &mut hidden));
        assert!(hidden);
        // The game re-enabled the prompt while the hands still hold the gun: hide it again.
        assert!(suppress(true, &mut hidden));
        assert!(hidden);
        assert!(!suppress(false, &mut hidden));
        assert!(hidden);
        assert!(restore(false, &mut hidden));
        assert!(!hidden);
        assert!(!restore(false, &mut hidden));
    }

    #[test]
    fn a_prompt_the_game_left_enabled_is_not_restored() {
        let mut hidden = true;
        assert!(!restore(true, &mut hidden));
        assert!(!hidden);
    }

    #[test]
    fn a_prompt_this_module_never_hid_is_left_alone() {
        let mut hidden = false;
        assert!(!restore(false, &mut hidden));
        assert!(!restore(true, &mut hidden));
        assert!(!hidden);
    }
}
