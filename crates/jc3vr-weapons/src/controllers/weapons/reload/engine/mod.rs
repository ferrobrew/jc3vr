//! The reload's engine reads, calls, and detours.
//!
//! Input reads use the tick's weapon addresses. Physical magazine detachment executes only from
//! the native serial post-physics character callback after its consumer resolves current ownership.
//! Detach calls keep no owner borrow across reentrant engine calls.
//!
//! - [`Character::StartReloadingWieldingWeapon`]: every animated reload start, refused while the
//!   local player's weapon is reloaded by hand ([`gate`]) or while the empty-gun check refuses it
//!   ([`empty::refuses_check_request`]).
//! - [`WeaponBase::UpdateWeapon_Parallel`]: each gun's update, run with its fire inputs zeroed and
//!   its fire released while the reload holds the local player's gun from firing.
//! - [`SniperWeapon::UpdateFromUserPostSim_Parallel`]: the bolt rifle's update, run with its
//!   bolt-action setting cleared so it never queues the bolt act, and the rifle's own bolt lock
//!   ([`SniperWeapon::m_HasFiredThisInput`]) cleared once the trigger is let go
//!   ([`trigger_released`]), so the rifle fires once per pull with no bolt act.
//!
//! [`gate`]: crate::controllers::weapons::reload::gate
//! [`empty::refuses_check_request`]: crate::controllers::weapons::empty::refuses_check_request
//! [`trigger_released`]: detours::trigger_released

mod detach;
mod detours;
mod load;

use std::{ptr, ptr::NonNull, sync::OnceLock};

pub(super) use detach::{DetachOutcome, borrow_spare, detach_serial};
// The detach's pure accounting is exercised directly by the reload's tests.
#[cfg(test)]
pub(super) use detach::{dropped_magazine_rounds, finish_detach};
pub(super) use detours::hook_library;
use glam::Mat4;
use jc3gi::{
    animation::symbol_table::EventIdSymbolTable,
    character::character::Character,
    equipment::weapon::{
        ModelAttachementWeaponComponent, ReloadType, SniperWeapon, WeaponBase, WeaponComponentType,
        WeaponData,
    },
};
use jc3vr_body::{
    controllers::{
        aim::gun,
        hands::{ik, ik::TickTarget, late},
        held::native::gun_ptr,
    },
    hooks::character::acts::resolve_act_id,
};
use jc3vr_core::game_ptr::GamePtr;
use jc3vr_input::frame::{Hand, Pose};
pub use load::load_full;
pub(super) use load::{
    action_ammo, dump_cylinder, eject_chamber_round, feed_chamber, refill_partition, set_loaded,
    set_shot_ammo,
};
pub(crate) use load::{load_one, load_rounds};

use crate::controllers::weapons::{
    dual_wield::single,
    engine::{FULL_WEIGHT, gun_at, limited_ammo},
    inventory::{carry, slots as inventory_slots},
    reload::{ammo, bones, chamber::ActionKind, frames, render},
    sounds,
    sounds::GunSound,
};

/// What the reload reads of a weapon each tick.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub struct Reading {
    /// The weapon's class, as its raw value.
    pub class: i32,
    pub name_hash: u32,
    /// The magazine size; negative means no limit.
    pub capacity: i32,
    pub magazine: i32,
    /// Chamber-owned rounds already included in `magazine`.
    pub(crate) chambers: i32,
    /// The game's magazine-out flag.
    pub out: bool,
    /// The weapon has unlimited magazines or an untimed reload.
    pub exempt: bool,
    /// The local player's rounds for the weapon come without limit ([`unlimited`]).
    pub unlimited: bool,
}

impl Reading {
    pub(super) fn magazine_rounds(self) -> i32 {
        magazine_rounds(self.magazine, self.chambers)
    }

    pub(super) fn has_space(self) -> bool {
        self.magazine_rounds() < self.capacity
    }
}

/// Native loaded totals include protected chamber rounds, which do not occupy magazine space.
fn magazine_rounds(total: i32, chambers: i32) -> i32 {
    total.max(0).saturating_sub(chambers.max(0)).max(0)
}

/// Read `weapon`.
///
/// # Safety
///
/// `weapon` must be live; game thread before the world update.
pub unsafe fn read(weapon: &WeaponBase) -> Reading {
    // Read as raw values: an unset class or reload type is out of its enum's range.
    let class = unsafe { (&raw const weapon.m_Class).cast::<i32>().read() };
    let reload_type = unsafe { (&raw const weapon.m_ReloadType).cast::<i32>().read() };
    let capacity = unsafe { single::magazine_size(weapon) };
    Reading {
        class,
        name_hash: weapon.m_WeaponNameHash,
        capacity,
        magazine: weapon.m_MagazineAmmo,
        chambers: ammo::protected_rounds(GamePtr::from_ref(weapon)),
        out: weapon.m_WeaponIsWithoutMagazine,
        exempt: reload_type == ReloadType::E_RELOAD_NO_ANIMATION as i32
            || unsafe { limited_ammo(weapon) }.is_none(),
        unlimited: unsafe { unlimited(weapon) },
    }
}

/// Whether gun `index` of `weapon` is partway through a burst: the weapon fires, and the burst its
/// pull loaded has shots left ([`WeaponData::m_BurstShotsLeft`]).
///
/// [`WeaponData::m_BurstShotsLeft`]: jc3gi::equipment::weapon::WeaponData::m_BurstShotsLeft
///
/// # Safety
///
/// As [`read`].
pub(crate) unsafe fn bursting(weapon: &WeaponBase, index: usize) -> bool {
    weapon.m_IsFiring
        && unsafe { gun_ptr(weapon, index) }
            .is_some_and(|gun| unsafe { gun.as_ref() }.m_BurstShotsLeft != 0)
}

/// Whether the local player's rounds for `weapon` come without limit: the game's own rule
/// ([`WeaponBase::HasUnlimitedAmmo`]) as it reads with the local player as the holder, whoever
/// the weapon's user is. The player's half is [`Character::HasUnlimitedAmmo`] (the game's
/// unlimited-ammunition option, or the challenge-island mode); the weapon's is its tuning's
/// [`WeaponTuning::m_unlimited_ammo`]. The weapon's own query reads its user, which for a gun taken
/// from another character, or one only armed in a hand, need not be the player, and answers for a
/// character that is not the player with true.
///
/// [`WeaponTuning::m_unlimited_ammo`]: jc3gi::equipment::weapon::WeaponTuning::m_unlimited_ammo
///
/// # Safety
///
/// `weapon` must be live. The local character is the one the input tick publishes
/// ([`ik::local_character`]), so this may run on the weapon's update thread.
pub(super) unsafe fn unlimited(weapon: &WeaponBase) -> bool {
    let player = ik::local_character()
        .is_some_and(|player| unsafe { (*player.as_ptr()).HasUnlimitedAmmo() });
    player || unsafe { weapon.m_Tuning.as_ref() }.is_some_and(|tuning| tuning.m_unlimited_ammo)
}

/// Which gun entries belong to the weapon, independent of hand-pose tracking.
///
/// # Safety
///
/// As [`read`].
pub(super) unsafe fn gun_topology(weapon: &WeaponBase) -> [bool; 2] {
    let mut topology = [false; 2];
    for (entry, gun) in unsafe { gun::guns(weapon) }.take(2).enumerate() {
        topology[entry] = gun.is_some_and(|gun| std::ptr::eq(gun.m_Owner, weapon));
    }
    topology
}

/// The index of `weapon`'s gun that rides `hand`.
///
/// # Safety
///
/// As [`read`].
pub unsafe fn gun_index(weapon: &WeaponBase, hand: Hand) -> Option<usize> {
    unsafe { gun::guns(weapon) }.position(|gun| {
        gun.and_then(|g| {
            g.m_lBoneAttachementPerWeaponState
                .get(weapon.m_State as usize)
        })
        .and_then(|&bone| late::attach_hand(bone))
            == Some(hand)
    })
}

/// Gun `index` of `weapon` relative to the wrist, measured against the wrist target `target` its
/// placement followed. `None` unless the target was reached at full weight.
///
/// # Safety
///
/// As [`read`].
pub(crate) unsafe fn measure_gun(
    weapon: &WeaponBase,
    index: usize,
    target: TickTarget,
    world_scale: f32,
) -> Option<Pose> {
    if target.weight < FULL_WEIGHT {
        return None;
    }
    let gun = unsafe { gun::guns(weapon) }.nth(index).flatten()?;
    frames::gun_in_wrist(Mat4::from(gun.m_WorldMatrixT1), target.wrist, world_scale)
}

/// Resolve an identity to its original current native source, never to a pointer from the key.
/// The caller's input or owner-update phase must retain that source and serialize native access.
unsafe fn owned_handle(address: GamePtr<WeaponBase>) -> Option<NonNull<WeaponBase>> {
    let owner = unsafe { Character::GetLocalPlayerCharacter().as_ref() }?;
    inventory_slots::handle(&owner.m_Inventory, address)
        .or_else(|| unsafe { carry::weapon_handle(address) })
}

/// The magazine spawn tag of gun `index` of the weapon at `address`.
///
/// # Safety
///
/// The weapon must be owned and live on the input thread, outside the world update.
pub(crate) unsafe fn magazine_tag(address: GamePtr<WeaponBase>, index: usize) -> Option<i32> {
    let mut source = unsafe { owned_handle(address) }?;
    let weapon = unsafe { source.as_mut() };
    let gun = unsafe { gun_at(weapon, index) }?;
    Some(gun.m_MagazineUniqueTag)
}

/// The local player character's world matrix.
///
/// # Safety
///
/// The game thread, before the world update.
pub(crate) unsafe fn local_player_matrix() -> Option<Mat4> {
    let player = unsafe { Character::GetLocalPlayerCharacter().as_ref() }?;
    Some(Mat4::from(player.m_WorldMatrixT1))
}

/// Tell the weapon at `address` that its action was worked by hand: the bolt rifle's lock cleared
/// and, with `clip`, the gun's own bolt or pump clip played.
///
/// # Safety
///
/// The weapon must be owned and live on the input thread, outside the world update.
pub(crate) unsafe fn cycled(address: GamePtr<WeaponBase>, kind: ActionKind, clip: bool) {
    let Some(mut source) = (unsafe { owned_handle(address) }) else {
        return;
    };
    let weapon = unsafe { source.as_mut() };
    let act = match kind {
        ActionKind::Bolt => {
            if is_sniper(weapon) {
                let sniper = unsafe { &mut *ptr::from_mut(weapon).cast::<SniperWeapon>() };
                sniper.m_HasFiredThisInput = false;
            }
            sniper_bolt_act()
        }
        ActionKind::Pump => pump_act(),
        _ => None,
    };
    let Some(act) = act.filter(|_| clip) else {
        return;
    };
    let act = act as u32;
    let count = unsafe { gun::guns(weapon) }.count();
    for index in 0..count {
        if let Some(mut gun) = unsafe { gun_ptr(weapon, index) } {
            unsafe { gun.as_mut().DoAct(&act) };
        }
    }
}

/// Play `sound` on gun `index` of the weapon at `address` ([`sounds::play`]). Returns the usage
/// played.
///
/// # Safety
///
/// The weapon must be owned and live on the input thread, outside the world update.
pub(super) unsafe fn play_sound(
    address: GamePtr<WeaponBase>,
    index: usize,
    sound: GunSound,
) -> Option<u32> {
    let source = unsafe { owned_handle(address) }?;
    unsafe { sounds::play(source.as_ref(), index, sound) }
}

/// Play the magazine-in sound on gun `index` of the weapon at `address`, where the round seats
/// ([`GunSound::Seat`]). Returns the usage played.
///
/// # Safety
///
/// As [`play_sound`].
pub(super) unsafe fn play_seat_sound(address: GamePtr<WeaponBase>, index: usize) -> Option<u32> {
    unsafe { play_sound(address, index, GunSound::Seat) }
}

/// Play the dry-fire click on gun `index` of the weapon at `address`, as the refusal of an action
/// the gun will not take ([`GunSound::Refuse`]). Returns the usage played.
///
/// # Safety
///
/// As [`play_sound`].
pub(super) unsafe fn play_refuse_sound(address: GamePtr<WeaponBase>, index: usize) -> Option<u32> {
    unsafe { play_sound(address, index, GunSound::Refuse) }
}

/// Whether the bolt rifle at `address` has fired since its bolt was last worked: its bolt lock
/// ([`SniperWeapon::m_HasFiredThisInput`]), which the worked bolt clears ([`cycled`]). `false` for
/// any other weapon.
///
/// # Safety
///
/// As [`play_sound`].
pub(super) unsafe fn bolt_fired(address: GamePtr<WeaponBase>) -> bool {
    let Some(source) = (unsafe { owned_handle(address) }) else {
        return false;
    };
    let weapon = unsafe { source.as_ref() };
    is_sniper(weapon)
        && unsafe { &*ptr::from_ref(weapon).cast::<SniperWeapon>() }.m_HasFiredThisInput
}

/// Gun `index` of the weapon at `address`, whose skeleton the action's bone rides.
///
/// # Safety
///
/// The weapon must be owned and live on the input thread, outside the world update.
pub(crate) unsafe fn gun_of(
    address: GamePtr<WeaponBase>,
    index: usize,
) -> Option<GamePtr<WeaponData>> {
    let source = unsafe { owned_handle(address) }?;
    unsafe { gun_ptr(source.as_ref(), index) }.map(GamePtr::from)
}

/// Gun `index` of the weapon at `address`'s world matrix, as of the last simulation tick.
///
/// # Safety
///
/// The weapon must be owned and live on the input thread, outside the world update.
pub(super) unsafe fn gun_world(address: GamePtr<WeaponBase>, index: usize) -> Option<Mat4> {
    let source = unsafe { owned_handle(address) }?;
    let gun = unsafe { gun_at(source.as_ref(), index) }?;
    let matrix = Mat4::from(gun.m_WorldMatrixT1);
    matrix.is_finite().then_some(matrix)
}

/// Whether gun `index` of the weapon at `address` has the bone named by `hash` in its own
/// skeleton, through its animation controller.
///
/// # Safety
///
/// The weapon must be owned and live on the input thread, outside the world update.
pub(super) unsafe fn gun_has_bone(address: GamePtr<WeaponBase>, index: usize, hash: u32) -> bool {
    let Some(source) = (unsafe { owned_handle(address) }) else {
        return false;
    };
    let Some(gun) = (unsafe { gun_at(source.as_ref(), index) }) else {
        return false;
    };
    let Some(model) = (unsafe { gun.m_AnimatedModel.as_ref() }) else {
        return false;
    };
    let Some(controller) = (unsafe { model.m_AnimationController.as_ref() }) else {
        return false;
    };
    unsafe { bones::bone_index(controller, hash) }.is_some()
}

/// The weapon's user, mutably: the character is its own object, not part of the weapon.
unsafe fn user_mut<'a>(weapon: *const WeaponBase) -> Option<&'a mut Character> {
    unsafe { (weapon.as_ref()?.m_User[0] as *mut Character).as_mut() }
}

/// The weapon's round part: the model part the game's reload hides and shows, by name, or a
/// launcher's rocket ([`render::is_round_part`]).
pub(super) unsafe fn magazine_part<'a>(
    weapon: *const WeaponBase,
) -> Option<&'a mut ModelAttachementWeaponComponent> {
    unsafe { model_parts(weapon) }.find(|p| render::is_round_part(p.m_NameHash))
}

/// The weapon's plain model parts, as the game's own part lookup takes them: by component kind.
/// Each component is its own object, not part of the weapon.
unsafe fn model_parts<'a>(
    weapon: *const WeaponBase,
) -> impl Iterator<Item = &'a mut ModelAttachementWeaponComponent> {
    unsafe { weapon.as_ref() }
        .map_or(&[][..], |w| unsafe { w.m_WeaponComponents.as_slice() })
        .iter()
        .filter_map(|c| unsafe { c.px.as_mut() })
        .filter(|c| c.m_Type == WeaponComponentType::E_WEAPON_COMPONENT_MODEL_ATTACHEMENT)
        .map(|c| unsafe { &mut *(c as *mut _ as *mut ModelAttachementWeaponComponent) })
}

/// Show or hide the magazine part of the weapon at `address`.
///
/// # Safety
///
/// The weapon must be owned and live on the input thread, outside the world update.
pub(crate) unsafe fn show_magazine_part(address: GamePtr<WeaponBase>, shown: bool) {
    let Some(source) = (unsafe { owned_handle(address) }) else {
        return;
    };
    if let Some(part) = unsafe { magazine_part(source.as_ptr()) }
        && part.m_Enabled != shown
    {
        unsafe { part.Enable(shown) };
    }
}

fn is_sniper(weapon: &WeaponBase) -> bool {
    let class = unsafe { (&raw const weapon.m_Class).cast::<i32>().read() };
    class == jc3gi::equipment::weapon::WeaponClass::E_WEAPON_CLASS_SNIPER as i32
}

/// The gun-side bolt act's runtime id, once the symbol table is live.
fn sniper_bolt_act() -> Option<i32> {
    static ID: OnceLock<i32> = OnceLock::new();
    cached(&ID, EventIdSymbolTable::ACT_SNIPER_BOLT_ACTION)
}

/// The gun-side pump act's runtime id, once the symbol table is live.
fn pump_act() -> Option<i32> {
    static ID: OnceLock<i32> = OnceLock::new();
    cached(&ID, EventIdSymbolTable::ACT_SHOTGUN_PUMP)
}

fn cached(cell: &OnceLock<i32>, name: &std::ffi::CStr) -> Option<i32> {
    if let Some(id) = cell.get() {
        return Some(*id);
    }
    let id = resolve_act_id(name)?;
    Some(*cell.get_or_init(|| id))
}
