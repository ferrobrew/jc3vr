//! The game's gives, routed into the loadout table. The design is the two-handed inventory's "The
//! takes" (`docs/mod/input/two-handed-inventory.md`), the engine side in
//! `docs/engine/gameplay/weapon-ownership-and-despawn.md`.
//!
//! Every weapon the game gives the player (a mission's, a challenge's, the graph script's, an
//! event's, a reward, and a rack's copy) takes one chain: [`Inventory::GivePlayerWeapon`] writes
//! the slot's respawn-table entry, and the spawned weapon arrives through
//! [`Inventory::WeaponSpawned`], which equips it when the entry says so (putting the wielded weapon
//! away) and replaces the slot's occupant. An ordinary world weapon never passes through it, and the respawn after a spawn reset
//! is the reset's own.
//!
//! So the give's detour records each give to the local player's inventory while the table runs and
//! no reset is under way, by slot and spawn tag, with whether it is a rack's copy (a give made
//! inside the pickup start of a weapon with unlimited stock). The arrival's detour, for a weapon
//! that matches a record, does not run the hand-over at once: it keeps the weapon and queues it,
//! and the next game stage hands it over on the game thread ([`input_tick`]), with the slot's
//! occupant first taken out of the slot onto the body where the table has it, and the entry's
//! equip turned off. The weapon is then in its slot, not equipped, and the table places it by its
//! give rule: an empty hand (the dominant first), else a free socket that fits it, else the
//! player's feet, where it is dropped. The reconcile then wields, arms, or docks it.
//!
//! A give made inside a rack-member request (a rack's pistol, or the copy a take asks of a rack
//! with unlimited stock) is staged instead: initialized through the arrival without its equip,
//! then taken out of the inventory and handed to the rack, which delivers it
//! ([`crate::controllers::weapons::hold::rack::paired::staged`]).
//!
//! A give the reset owns (one made before the reset began, as a checkpoint's restore is, or during
//! it) is left to the game and to the reset's completion, as is a give while a mission holds the
//! player's weapons (its give-back is the table's cache restored) and everything while the table
//! does not run.

mod authority;
#[cfg(test)]
mod tests;

use std::{cell::Cell, ptr};

use detours_macro::detour;
use jc3gi::{
    character::{
        character::Character,
        inventory::{Inventory, WeaponSlot},
    },
    equipment::weapon::WeaponBase,
    types::shared_ptr::SharedPtr,
};
use jc3vr_body::controllers::{hands::ik, physics::refs::Strong};
use jc3vr_core::{game_ptr::GamePtr, game_tick::GameTick, published::ReentryGuard};
use parking_lot::Mutex;
use re_utilities::hook_library::HookLibrary;

use crate::controllers::{
    loadout::{GiveSource, Place, live, slot_label},
    weapons::{
        engine::slot_of,
        hold::{
            equip, rack,
            rack::paired::{CopyRequest, Member},
        },
        inventory,
        inventory::{
            engine,
            gives::authority::{Authority, Identity},
            reconcile, slots,
        },
    },
};

pub(super) fn hook_library() -> HookLibrary {
    HookLibrary::new()
        .with_static_binder(&GIVE_PLAYER_WEAPON_BINDER)
        .with_static_binder(&WEAPON_SPAWNED_BINDER)
}

/// Run `start`, the local player's pickup start of a weapon with unlimited stock, noting that the
/// give it makes is a rack's copy.
pub(crate) fn within_copy_start(start: impl FnOnce()) {
    let _copy = ReentryGuard::enter(&COPY_START, true);
    start();
}

/// Run `start` as the request of the rack member `member`: the give it makes is recorded for that
/// member, as a rack's copy, and staged rather than placed. Does nothing while member requests are
/// closed.
pub(crate) fn within_member_start(member: Member, start: impl FnOnce()) {
    if STATE.lock().members_closed.is_some() {
        return;
    }
    let _member = ReentryGuard::enter(&MEMBER_START, Some(member));
    within_copy_start(start);
}

/// Ask the game for a finite rack pair's one additional actor: a give of the spawn tag `tag` into
/// the pistol slot, made as `member`'s request, without running the source's pickup.
///
/// # Safety
///
/// `owner` must be the live local player on the game thread before the world update, with no
/// pistol spawn pending, and `tag` the live source's own spawn tag.
pub(crate) unsafe fn request_member_copy(owner: &Character, member: Member, tag: i32) {
    within_member_start(member, || unsafe {
        let inventory = &raw const owner.m_Inventory as *mut Inventory;
        (*inventory).GivePlayerWeapon(tag, 0, WeaponSlot::E_SLOT_DUAL_WIELD, false, false, false);
    });
}

/// Why the paired rack members' requests stay closed until the game process restarts.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub(crate) enum MemberClosure {
    ReplacedGive,
    Reset,
    StandDown,
    InventoryChanged,
}

impl MemberClosure {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::ReplacedGive => "an unresolved rack-member give was replaced",
            Self::Reset => "a reset canceled an unresolved rack-member give",
            Self::StandDown => "inventory stand-down canceled an unresolved rack-member give",
            Self::InventoryChanged => {
                "inventory replacement canceled an unresolved rack-member give"
            }
        }
    }
}

/// Whether the rack members' requests are closed until the game process restarts.
pub(crate) fn members_closed() -> bool {
    STATE.lock().members_closed.is_some()
}

/// Whether a rack member's request may still own the pistol slot's arrival: one is recorded or
/// queued, or the requests are closed, since a canceled one is not known to have retired.
pub(crate) fn member_pending() -> bool {
    let state = STATE.lock();
    state.members_closed.is_some()
        || state.records.iter().flatten().any(|r| r.member.is_some())
        || state.queued.iter().any(|a| a.member.is_some())
}

/// Forget the gives recorded and queued: the spawn reset owns every give made before it. Called at
/// the reset's pre-reset event.
pub(crate) fn on_reset() {
    let queued = {
        let mut state = STATE.lock();
        state.pre_reset()
    };
    drop(queued);
    rack::paired::clear();
}

/// Hand the queued gives over and place them in the table. Called each input tick while the table
/// runs, before the table's feed, so the feed sees them where the table has them.
///
/// # Safety
///
/// `owner` must be the live local player character.
pub(crate) unsafe fn input_tick(game: &GameTick<'_>, owner: &mut Character) {
    let inventory = &raw mut owner.m_Inventory;
    observe_inventory(inventory);
    let queued = std::mem::take(&mut STATE.lock().queued);
    for arrival in queued {
        if STATE.lock().admits(&arrival, inventory as usize) {
            unsafe { hand_over(game, owner, arrival) };
        }
    }
}

/// Hand the queued gives over to the game as they came, the table not placing them. Called when
/// the table stops.
///
/// # Safety
///
/// The owner must be the live local player on the game thread before the world update.
pub(crate) unsafe fn stand_down(owner: &mut Character) {
    let inventory = &raw mut owner.m_Inventory;
    observe_inventory(inventory);
    rack::paired::clear();
    let mut state = STATE.lock();
    state.retire_records(MemberClosure::StandDown);
    let queued = std::mem::take(&mut state.queued);
    drop(state);
    for arrival in queued {
        if !STATE.lock().admits(&arrival, inventory as usize) {
            continue;
        }
        if arrival.member.is_some() {
            unsafe { (*engine::weapon_of(&arrival.weapon).as_ptr()).Despawn() };
        } else {
            let mut shared = shared_weapon(arrival.weapon);
            unsafe { call_original(inventory, &mut shared) };
        }
    }
}

/// The slots of the respawn table.
const SLOTS: usize = 8;

/// A give recorded at the give's call.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
struct Record {
    identity: Identity,
    tag_index: i32,
    source: GiveSource,
    member: Option<CopyRequest>,
}

/// A given weapon that arrived, held until the next input tick.
struct Arrival<W = Strong> {
    identity: Identity,
    weapon: W,
    slot: WeaponSlot,
    source: GiveSource,
    member: Option<CopyRequest>,
}

struct State<W = Strong> {
    authority: Authority,
    records: [Option<Record>; SLOTS],
    queued: Vec<Arrival<W>>,
    members_closed: Option<MemberClosure>,
}

impl<W> State<W> {
    fn replace_record(&mut self, slot: usize, record: Option<Record>, why: MemberClosure) {
        // An arrival matches its record only by slot and tag, so nothing shows that a superseded
        // member request has retired.
        if self.records[slot].is_some_and(|old| old.member.is_some())
            && self.members_closed.is_none()
        {
            self.members_closed = Some(why);
            tracing::warn!(target: "controllers", reason = ?why,
                restart_scope = "game_process", native_callback_retirement = "unproven",
                "inventory: paired rack-member requests stay disabled until the game restarts; {}; ordinary game gives remain enabled",
                why.label());
        }
        self.records[slot] = record;
    }

    fn retire_records(&mut self, why: MemberClosure) {
        for slot in 0..SLOTS {
            self.replace_record(slot, None, why);
        }
    }

    fn pre_reset(&mut self) -> Vec<Arrival<W>> {
        self.authority.invalidate();
        self.retire_records(MemberClosure::Reset);
        std::mem::take(&mut self.queued)
    }

    fn admits(&self, arrival: &Arrival<W>, inventory: usize) -> bool {
        self.authority.current(arrival.identity, inventory)
    }

    fn claim_record(&mut self, slot: usize, tag: i32, inventory: usize) -> Option<Record> {
        let record = self.records[slot].filter(|record| {
            record.tag_index == tag && self.authority.current(record.identity, inventory)
        })?;
        self.records[slot] = None;
        Some(record)
    }
}

static STATE: Mutex<State> = Mutex::new(State {
    authority: Authority::new(),
    records: [None; SLOTS],
    queued: Vec::new(),
    members_closed: None,
});

fn observe_inventory(inventory: *mut Inventory) {
    let retired = {
        let mut state = STATE.lock();
        if !state.authority.observe(inventory as usize) {
            return;
        }
        state.retire_records(MemberClosure::InventoryChanged);
        std::mem::take(&mut state.queued)
    };
    drop(retired);
}

thread_local! {
    /// Whether this thread is inside the local player's pickup start of a weapon with unlimited
    /// stock.
    static COPY_START: Cell<bool> = const { Cell::new(false) };
    static MEMBER_START: Cell<Option<Member>> = const { Cell::new(None) };
}

/// Whether `inventory` is the local player's.
fn is_local(inventory: *const Inventory) -> bool {
    // SAFETY: the detours are given live inventories.
    unsafe { inventory.as_ref() }.is_some_and(|i| ik::is_local_character(i.m_Character))
}

/// Whether the table places the gives now: it runs, no reset is under way, and no mission holds
/// the player's weapons (whose give-back the table restores from its cache).
fn table_places() -> bool {
    live::running() && !live::resetting() && !live::mission_holds()
}

/// A strong `boost::shared_ptr<CWeaponBase>` given up from `strong`, for a callee that releases
/// it.
fn shared_weapon(strong: Strong) -> SharedPtr<WeaponBase> {
    let shared = strong.into_raw();
    SharedPtr {
        // SAFETY: the caller's reference is a weapon's.
        px: GamePtr::new(shared.px).map_or(ptr::null_mut(), |object| {
            unsafe { object.downcast_unchecked::<WeaponBase>() }.as_ptr()
        }),
        pn: shared.pn,
    }
}

/// Run the game's hand-over of `weapon`, which releases it.
unsafe fn call_original(inventory: *mut Inventory, weapon: &mut SharedPtr<WeaponBase>) {
    WEAPON_SPAWNED.get().unwrap().call(inventory, weapon);
}

/// Hand `arrival` over to the slot without the equip, then place it in the table and make the game
/// follow.
unsafe fn hand_over(game: &GameTick<'_>, owner: &mut Character, arrival: Arrival) {
    let Arrival {
        weapon,
        slot,
        source,
        member,
        ..
    } = arrival;
    let inventory = &raw mut owner.m_Inventory;
    if let Some(request) = member {
        unsafe { stage_member(game, owner, inventory, weapon, slot, request) };
        return;
    }
    let object = engine::weapon_of(&weapon);
    let occupant = slots::object(&owner.m_Inventory, slot);
    if occupant.is_some_and(|occupant| occupant != object) {
        // The give's add would drop or despawn it; it stays where the table has it.
        unsafe { reconcile::vacate(owner, slot) };
    }
    let equipped = owner.m_Inventory.m_WeaponToSpawnEquippedWeapon;
    // The arrival equips the entry's equipped slot, and with none the selected slot; any other
    // slot named there equips nothing.
    if equipped == slot || equipped == WeaponSlot::E_NONE {
        owner.m_Inventory.m_WeaponToSpawnEquippedWeapon = WeaponSlot::E_NUM_WEAPON_SLOTS;
    }
    let mut shared = shared_weapon(weapon);
    unsafe { call_original(inventory, &mut shared) };
    // The arrival of the equipped slot's weapon clears the equipped slot.
    owner.m_Inventory.m_WeaponToSpawnEquippedWeapon = if equipped == slot {
        WeaponSlot::E_NONE
    } else {
        equipped
    };
    if !slots::holds(&owner.m_Inventory, slot, object) {
        tracing::info!(target: "controllers", slot = slot_label(slot), "inventory: the game's give did not arrive in its slot");
        return;
    }
    // SAFETY: the slot keeps the weapon alive.
    let Some(held) = (unsafe { inventory::held_of(object) }) else {
        return;
    };
    let Some(place) = live::given(held, source) else {
        return;
    };
    if matches!(place, Place::World(_)) {
        unsafe { equip::drop_occupant(owner, slot) };
    }
    unsafe { reconcile::apply(owner) };
    tracing::info!(
        target: "controllers",
        slot = slot_label(slot),
        source = source.label(),
        %place,
        "inventory: the game's give went to {place}"
    );
}

/// Initialize a rack member's actor through the game's arrival, without its equip, then take it out
/// of the slot and hand it to the rack rather than to the loadout table.
unsafe fn stage_member(
    game: &GameTick<'_>,
    owner: &mut Character,
    inventory: *mut Inventory,
    weapon: Strong,
    slot: WeaponSlot,
    request: CopyRequest,
) {
    let object = engine::weapon_of(&weapon);
    if inventory != &raw mut owner.m_Inventory || !rack::paired::waiting(request.member) {
        unsafe { (*engine::weapon_of(&weapon).as_ptr()).Despawn() };
        return;
    }
    let occupant = slots::object(&owner.m_Inventory, slot);
    if occupant.is_some_and(|occupant| occupant != object)
        && !unsafe { reconcile::vacate(owner, slot) }
    {
        unsafe { (*engine::weapon_of(&weapon).as_ptr()).Despawn() };
        tracing::warn!(target: "controllers", "rack: cannot preserve the slot occupant while staging a source member");
        return;
    }
    // A second reference, since the arrival consumes the shared pointer it is handed by value.
    let Some(retained) = (unsafe { engine::strong_to(&*engine::weapon_of(&weapon).as_ptr()) })
    else {
        unsafe { reconcile::apply(owner) };
        return;
    };
    let equipped = owner.m_Inventory.m_WeaponToSpawnEquippedWeapon;
    owner.m_Inventory.m_WeaponToSpawnEquippedWeapon = WeaponSlot::E_NUM_WEAPON_SLOTS;
    let mut shared = shared_weapon(weapon);
    unsafe { call_original(inventory, &mut shared) };
    owner.m_Inventory.m_WeaponToSpawnEquippedWeapon = if equipped == slot {
        WeaponSlot::E_NONE
    } else {
        equipped
    };
    let initialized = slots::holds(&owner.m_Inventory, slot, object);
    if initialized {
        unsafe { owner.m_Inventory.RemoveWeapon(slot) };
    }
    unsafe { reconcile::apply(owner) };
    if initialized {
        unsafe { rack::paired::staged(game, request.member, retained) };
    } else {
        unsafe { (*engine::weapon_of(&retained).as_ptr()).Despawn() };
        tracing::warn!(target: "controllers", "rack: the native give did not initialize its source member");
    }
}

#[detour(address = jc3gi::character::inventory::Inventory::GivePlayerWeapon_ADDRESS)]
fn give_player_weapon(
    inventory: *mut Inventory,
    tag_index: i32,
    ammo: i32,
    slot: WeaponSlot,
    start_equipped: bool,
    extra_ammo_to_inventory: bool,
    drop_old: bool,
) {
    let member = MEMBER_START
        .get()
        .map(|member| rack::paired::copy_request(member, ammo));
    if is_local(inventory) && engine::tracks(slot) {
        let identity = STATE.lock().authority.identity(inventory as usize);
        let record = identity.filter(|_| table_places()).map(|identity| Record {
            identity,
            tag_index,
            source: if COPY_START.get() {
                GiveSource::RackCopy
            } else {
                GiveSource::Game
            },
            member,
        });
        STATE
            .lock()
            .replace_record(slot as usize, record, MemberClosure::ReplacedGive);
    }
    GIVE_PLAYER_WEAPON.get().unwrap().call(
        inventory,
        tag_index,
        member.map_or(ammo, |request| request.ammo),
        slot,
        start_equipped && member.is_none(),
        extra_ammo_to_inventory && member.is_none(),
        drop_old && member.is_none(),
    );
}

#[detour(address = jc3gi::character::inventory::Inventory::WeaponSpawned_ADDRESS)]
fn weapon_spawned(inventory: *mut Inventory, weapon: *mut SharedPtr<WeaponBase>) {
    let queued = is_local(inventory) && unsafe { queue(inventory, weapon) };
    if !queued {
        WEAPON_SPAWNED.get().unwrap().call(inventory, weapon);
    }
}

/// Queue the arriving `weapon` for the next input tick when it is a give the table places, taking
/// over the reference the caller handed the arrival. Returns whether it was queued.
unsafe fn queue(inventory: *mut Inventory, weapon: *mut SharedPtr<WeaponBase>) -> bool {
    let Some(shared) = (unsafe { weapon.as_ref() }) else {
        return false;
    };
    // SAFETY: the arrival is given a live weapon.
    let Some(w) = (unsafe { shared.px.as_ref() }) else {
        return false;
    };
    let Some(slot) = (unsafe { slot_of(w) }).filter(|&slot| engine::tracks(slot)) else {
        return false;
    };
    let tag_index =
        unsafe { (*GamePtr::from_ref(w).game_object().as_ptr()).GetUniqueSpawnTagIndex() };
    if !table_places() {
        return false;
    }
    let mut state = STATE.lock();
    let Some(record) = state.claim_record(slot as usize, tag_index, inventory as usize) else {
        return false;
    };
    let object = SharedPtr {
        px: GamePtr::from_ref(w).game_object().as_ptr(),
        pn: shared.pn,
    };
    // SAFETY: the arrival owns the reference it is handed, which now falls to the queue.
    let Some(strong) = (unsafe { Strong::adopt(object) }) else {
        return false;
    };
    state.queued.push(Arrival {
        identity: record.identity,
        weapon: strong,
        slot,
        source: record.source,
        member: record.member,
    });
    true
}
