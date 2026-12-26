//! The VR inventory: every weapon the player owns, holds, or has let go of nearby, as one object
//! that belongs to the world, a hand, or the body. The design is in
//! `docs/mod/input/two-handed-inventory.md`, the engine side in
//! `docs/engine/gameplay/weapon-ownership-and-despawn.md`.
//!
//! - [`world`]: the game's side of the loadout table's weapons, what became of each that no slot,
//!   the carry set, or a hand keeps, and the pins' references;
//! - [`pins`]: which weapons lying in the world are kept from the game's despawn;
//! - [`sockets`]: the places on the body a weapon beyond the slots docks;
//! - [`slots`]: the inventory's weapon slots, read in one place;
//! - [`carry`]: the table's weapons on the body that no slot holds, kept alive, placed, and shown;
//! - [`reconcile`]: the game's slots, its wielded weapon, and the weapons armed in the hands, made
//!   to follow the table each tick;
//! - [`persist`] and [`restore`]: the carried weapons across resets, saves, and loads;
//! - [`missions`]: the missions' holds of the player's weapons and the checkpoint snapshot;
//! - [`challenges`]: the challenges' holds of the player's weapons;
//! - [`lost`]: the lost-weapon return;
//! - [`traversal`]: the base layer's weapon tasks refused, and the forced neutral state undone;
//! - [`gives`]: the game's gives, placed by the table rather than equipped;
//! - [`ammo`]: the ammunition auto-pickup, for every weapon the table has on the body;
//! - [`engine`]: the engine reads behind them;
//! - [`game_view`]: the game's own inventory, captured for the readouts;
//! - [`docked_view`]: the docked guns' in-world diagnostic;
//! - [`sidecar`]: the writer of the carried weapons' sidecar file, off the game thread;
//! - [`spawn_safety`]: the unload containment for the restore's and the second pistol's spawn
//!   callbacks;
//! - [`reset`]: the spawn system's reset, which replaces or removes every weapon;
//! - [`tuning`]: the tuning, with the loadout table's and the weapon wheel's.
//!
//! Each input tick feeds the live loadout table ([`crate::controllers::loadout::live`]) what the
//! game did, and then makes the game follow it. The table is the record of every weapon the player
//! has, the ones lying in the world included, which the pins read, and the only writer of where
//! they are.
//!
//! A weapon is kept alive and out of the game's despawn by a strong reference: an inventory slot
//! is one, and the inventory takes its own for a weapon it pins. Everything here runs on the input
//! tick on the game thread before the world update, except the reset's detour, which takes the
//! state's lock only for the local player's inventory.

mod ammo;
pub(crate) mod carry;
mod challenges;
mod docked_view;
pub mod engine;
pub mod game_view;
pub(crate) mod gives;
pub mod lost;
mod missions;
pub mod persist;
pub mod pins;
pub mod reconcile;
mod reset;
pub mod restore;
pub mod sidecar;
pub(crate) mod slots;
pub mod sockets;
pub mod spawn_safety;
pub mod traversal;
pub mod tuning;
mod world;

use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::Instant,
};

use jc3gi::{
    character::{character::Character, inventory::WeaponSlot},
    equipment::weapon::WeaponBase,
};
use jc3vr_body::controllers::physics::{
    characters::character_position, local_player::LocalPlayer, refs::Strong,
};
use jc3vr_core::game_tick::GameTick;
use jc3vr_input::frame::Hand;
use parking_lot::Mutex;
use re_utilities::hook_library::HookLibrary;

use crate::{
    contributions,
    controllers::{
        loadout::{ItemKind, ObjectAddress, Place, Restored, SlotObject, Socket, TakeSource, live},
        weapons::{
            c4,
            dual_wield::single,
            engine as weapons_engine, grenade, hold,
            hold::{armed, use_item},
            hud_feed::lost_weapons,
            inventory::{
                engine::ObjectKey, game_view::GameInventory, pins::WorldWeapon, tuning::INVENTORY,
                world::World,
            },
        },
    },
};

/// The inventory's hooks, aggregated by [`crate::controllers::weapons::hook_library`].
pub(crate) fn hook_library() -> HookLibrary {
    HookLibrary::new()
        .with_hook_library(reset::hook_library())
        .with_hook_library(carry::hook_library())
        .with_hook_library(missions::hook_library())
        .with_hook_library(challenges::hook_library())
        .with_hook_library(gives::hook_library())
        .with_hook_library(ammo::hook_library())
        .with_hook_library(traversal::hook_library())
}

/// The inventory's readout.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct InventoryStatus {
    /// Whether the last input tick ran the inventory.
    pub active: bool,
    /// How many weapons the loadout table has on the body, the hands included.
    pub owned: usize,
    /// The weapons the table has lying in the world, each with its distance and its pin.
    pub world: Vec<WorldWeapon>,
    /// The carried weapons: each one's slot and socket.
    pub carried: Vec<(WeaponSlot, Socket)>,
    /// How many weapons the player let go of another character holds.
    pub with_others: usize,
    /// Weapons pinned and forgotten since the payload loaded.
    pub pins: u64,
    pub forgotten: u64,
    /// The spawn system resets seen since the payload loaded.
    pub resets: u64,
    /// Whether the carried weapons are stashed while a mission holds the player's weapons.
    pub stashed: bool,
    /// Weapons a pickup would have replaced that kept their place on the body, since the payload
    /// loaded.
    pub carried_replaced: u64,
}

impl InventoryStatus {
    /// How many weapons in the world are pinned.
    pub fn pinned(&self) -> usize {
        self.world.iter().filter(|w| w.pinned).count()
    }
}

pub fn status() -> InventoryStatus {
    STATE.lock().status.clone()
}

/// Why a UI snapshot cannot be read without waiting.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum StatusUnavailable {
    /// No owner has published a snapshot yet.
    Uninitialized,
    /// The publication is being replaced.
    Busy,
}

/// The last completed inventory readout, with no engine references or owner guards.
#[derive(Debug)]
pub struct InventoryReadout {
    pub status: InventoryStatus,
    pub published_at: Instant,
    revision: u64,
    /// The game's own inventory, as of the last input tick that read it.
    pub game: Option<GameInventory>,
    /// The single pistols in `status.world`, captured with the readout.
    pub world_singles: Vec<ObjectAddress>,
}

/// Read the last publication without acquiring the inventory owner or copying its vectors.
pub fn peek_status() -> Result<Arc<InventoryReadout>, StatusUnavailable> {
    let publication = UI_STATUS.try_lock().ok_or(StatusUnavailable::Busy)?;
    publication
        .as_ref()
        .map(Arc::clone)
        .ok_or(StatusUnavailable::Uninitialized)
}

/// What an input tick of the inventory hands back to the weapon handling.
pub(crate) struct Folded {
    /// The weapon the game wielded in the hands as the tick folded it, after the restore's and the
    /// gives' own draws.
    pub wielded: Option<ObjectKey>,
    /// The wielded weapon's arrival in a hand, when it came into one this tick.
    pub arrival: Option<live::Arrival>,
}

/// Fold one input tick of the game into the loadout table, make the game's slots and hands follow
/// the table ([`reconcile`]), and act on the pins. `dominant` is the dominant hand, whose hip takes
/// a pistol first, and which a weapon the game wields on its own lands in when it is free.
///
/// The wielded weapon is read after the restore and the gives have run, since either can draw a
/// weapon into a hand: against a reading from before the draw, the weapon in the hand would look
/// like one the game had holstered on its own, and the table would put it back on its socket.
///
/// The table runs while the weapon handling does. The scheme leaving the controllers stops it
/// ([`stand_down`]): the table is put back into the game's slots, and the game's own one-weapon
/// model runs. The weapons the slots cannot hold stay carried, stashed until the table runs again,
/// which starts it from the slots and brings them back onto their sockets.
///
/// # Safety
///
/// `owner` must be the live local player character.
pub(crate) unsafe fn input_tick(
    game: &GameTick<'_>,
    owner: &mut Character,
    dominant: Hand,
) -> Folded {
    traversal::publish(true);
    // Read before the inventory's lock: each is behind its own subsystem's lock.
    let others = held_others();
    let slots = unsafe { live_slots(owner) };
    let spawning =
        engine::tracked_slots().any(|slot| owner.m_Inventory.m_WeaponPendingSpawn[slot as usize]);
    let restore_ready = live::begin_tick(
        dominant,
        &slots,
        spawning,
        INVENTORY.get().loadout.settle_wait(),
    );
    unsafe { restore::input_tick(game, owner, restore_ready) };
    unsafe { use_item::input_tick(owner) };
    unsafe { gives::input_tick(game, owner) };
    unsafe { resume() };
    let wielding = unsafe { hold::wielded(owner) };
    let mut state = STATE.lock();
    state.status.active = true;
    let player = character_position(owner);
    let slots = unsafe { engine::slots(owner) };
    unsafe { missions::input_tick() };
    for (_, weapon) in &slots {
        // SAFETY: the slot keeps the weapon alive.
        unsafe { state.world.watch(weapon) };
    }
    let tuning = INVENTORY.get();
    let offsets = &tuning.sockets;
    // A pistol on a hip sits in its holster, unless the game's pair takes both holsters.
    let pair = slots
        .iter()
        .find(|(s, _)| s.kind.slot == WeaponSlot::E_SLOT_DUAL_WIELD)
        .is_some_and(|(s, _)| !single::is(s.object));
    carry::set_offsets(|socket| sockets::placed_offset(offsets, socket, pair));
    let carried = unsafe { carry::seen() };
    for (seen, _) in &carried {
        // SAFETY: the carry set keeps the weapon alive.
        unsafe { state.world.watch(&*(seen.object as *const WeaponBase)) };
    }
    // SAFETY: the wielded weapon was read live this tick.
    let wielded = wielding.and_then(|object| unsafe { held_of(object) });
    if let Some(held) = wielded {
        // SAFETY: as above; a heavy weapon is in no tracked slot, and is watched here.
        unsafe {
            state
                .world
                .watch(&*(held.object.get() as *const WeaponBase))
        };
    }
    let armed = Hand::BOTH.map(|hand| armed::in_hand(hand).and_then(ObjectAddress::from_address));
    let live_slots: Vec<SlotObject> = slots
        .iter()
        .filter_map(|(s, _)| live_slot(s.object))
        .collect();
    let live_carried: Vec<(ObjectAddress, u32)> = carried
        .iter()
        .filter_map(|(s, _)| Some((ObjectAddress::from_address(s.object)?, s.kind.tag_hash)))
        .collect();
    // The table's weapons in no slot, the carry set, or a hand of the game's, and the ones another
    // character took, are asked what became of them.
    let kept_by_game = |object: &ObjectAddress| {
        live_slots.iter().any(|slot| slot.object == *object)
            || live_carried.iter().any(|(o, _)| o == object)
            || wielded.is_some_and(|w| w.object == *object)
            || armed.contains(&Some(*object))
    };
    let unplaced: Vec<ObjectAddress> = live::bound()
        .into_iter()
        .map(|(object, _)| object)
        .filter(|object| !kept_by_game(object))
        .chain(state.world.with_others())
        .collect();
    let fates = unsafe { state.world.fates(&unplaced, owner, player) };
    let arrival = live::input_tick(&live::Tick {
        slots: &live_slots,
        carried: &live_carried,
        wielded,
        armed,
        fates: &fates,
        others: &others,
        expect_s: INVENTORY.get().loadout.expect_s,
    });
    let returning: Vec<(lost::Lying, Option<Strong>)> = live::bound()
        .into_iter()
        .filter_map(|(object, place)| match place {
            Place::World(departure) => Some((object, departure)),
            Place::Hand(_) | Place::Socket(_) => None,
        })
        .map(|(object, departure)| {
            let strong = state.world.strong_of(object);
            // SAFETY: the strong reference keeps the weapon alive while it is read.
            let at = strong
                .as_ref()
                .and_then(|s| unsafe { weapons_engine::gun_position(&*engine::weapon_of(s)) });
            (
                lost::Lying {
                    object,
                    departure,
                    at,
                },
                strong,
            )
        })
        .collect();
    unsafe {
        lost::input_tick(
            owner,
            lost::LostTick {
                rules: &tuning.lost,
                player,
                lying: returning,
            },
        )
    };
    let lying: Vec<ObjectAddress> = live::bound()
        .into_iter()
        .filter(|(_, place)| matches!(place, Place::World(_)))
        .map(|(object, _)| object)
        .collect();
    let plan = pins::plan(&state.world.world(&lying), &tuning.pins);
    state.status.pins += state.world.apply(&plan);
    if !plan.forget.is_empty() {
        state.status.forgotten += plan.forget.len() as u64;
        live::forgotten(&plan.forget);
    }
    let bound = live::bound();
    let kept: Vec<ObjectAddress> = bound.iter().map(|(object, _)| *object).collect();
    let lying: Vec<ObjectAddress> = bound
        .iter()
        .filter(|(_, place)| matches!(place, Place::World(_)))
        .map(|(object, _)| *object)
        .collect();
    let taken: Vec<ObjectAddress> = fates
        .iter()
        .filter(|(_, fate)| *fate == live::Fate::HeldByOther)
        .map(|(object, _)| *object)
        .collect();
    state
        .world
        .settle(&kept, &lying, &taken, tuning.pins.forget_m);
    lost_weapons::publish(state.world.markers(&lying));
    let world = state.world.world(&lying);
    state.status.owned = bound.len() - world.len();
    state.status.world = world;
    state.status.carried = carried
        .iter()
        .map(|(seen, socket)| (seen.kind.slot, *socket))
        .collect();
    state.status.with_others = state.world.held_by_others();
    state.status.stashed = carry::stashed();
    let tracked: Vec<ObjectKey> = kept
        .iter()
        .copied()
        .chain(state.world.with_others())
        .map(ObjectAddress::get)
        .collect();
    // The single pistols lying in the world are kept to their first gun too.
    let singles: Vec<ObjectAddress> = lying
        .iter()
        .copied()
        .filter(|object| single::is(object.get()))
        .collect();
    let world_singles: Vec<Strong> = state.world.strong(&singles);
    drop(state);
    for strong in &world_singles {
        // SAFETY: the strong reference keeps the weapon alive while it is written.
        unsafe { single::hide_extra(&mut *engine::weapon_of(strong)) };
    }
    drop(world_singles);
    unsafe {
        single::input_tick(
            game,
            owner,
            &single::Tick {
                dominant,
                tracked: &tracked,
            },
        )
    };
    unsafe { reconcile::apply(owner) };
    let slot_objects: Vec<usize> = slots::occupied(&owner.m_Inventory)
        .map(|(_, weapon)| weapon.as_ptr() as usize)
        .collect();
    // SAFETY: the slots were read live this tick.
    unsafe { ammo::publish(&slot_objects) };
    ammo::watch(&owner.m_Inventory);
    STATE.lock().game = Some(unsafe { game_view::capture(owner) });
    // SAFETY: the live local player, on the game thread before the world update.
    unsafe { docked_view::submit(owner) };
    publish_status();
    Folded {
        wielded: wielding,
        arrival,
    }
}

/// Keep the loadout table and the game's slots in step on an input tick the weapon handling does
/// not run: begin the table's tick from the live slots, restore and reconcile them, and publish the
/// views.
pub fn maintenance_tick(game: &GameTick<'_>, dominant: Hand) {
    if jc3vr_core::is_shutting_down() || !jc3vr_core::hooks::in_gameplay() {
        return;
    }
    let Some(mut local_player) = LocalPlayer::get(game) else {
        return;
    };
    let owner = local_player.character_mut();
    let slots = unsafe { live_slots(owner) };
    let spawning =
        engine::tracked_slots().any(|slot| owner.m_Inventory.m_WeaponPendingSpawn[slot as usize]);
    let ready = live::begin_tick(
        dominant,
        &slots,
        spawning,
        INVENTORY.get().loadout.settle_wait(),
    );
    if !ready {
        return;
    }
    STATE.lock().status.active = true;
    traversal::publish(true);
    unsafe { restore::input_tick(game, owner, ready) };
    unsafe { resume() };
    unsafe { reconcile::apply(owner) };
    live::publish_status();
    STATE.lock().game = Some(unsafe { game_view::capture(owner) });
    unsafe { docked_view::submit(owner) };
    publish_status();
}

/// Stop the table for the scheme leaving the controllers
/// ([`crate::controllers::weapons::StandDownScope::Loadout`]); it does nothing once stopped.
pub(crate) fn stand_down(game: &GameTick<'_>) {
    let Some(mut local_player) = LocalPlayer::get(game) else {
        return;
    };
    let owner = local_player.character_mut();
    // SAFETY: the live local player, in the game stage on the game thread before the world update.
    STATE.lock().game = Some(unsafe { game_view::capture(owner) });
    unsafe { stop(owner, "the controllers are not in use") };
}

/// Stop the table (`why` for the log): put it back into the game's slots, so the game's own
/// one-weapon model takes over with the best of what the player has, and keep the weapons the
/// slots cannot hold carried and stashed until the table runs again. Does nothing while the table
/// is stopped.
///
/// # Safety
///
/// `owner` must be the live local player character, on the game thread before the world update.
unsafe fn stop(owner: &mut Character, why: &str) {
    restore::give::clear_pending();
    unsafe { use_item::stand_down() };
    unsafe { gives::stand_down(owner) };
    ammo::clear();
    lost::clear();
    traversal::publish(false);
    let active = STATE.lock().status.active;
    if active {
        unsafe { reconcile::project_back(owner) };
    }
    // The safe grenades' actors and queued releases retire outside the table's lock; their native
    // removal waits for the serialized render boundary.
    grenade::safe::reset();
    live::stop();
    if !active {
        publish_status();
        return;
    }
    STATE.lock().release_all(why);
    if carry::count() > 0 {
        unsafe { carry::set_stashed(true) };
        KEPT_STOPPED.store(true, Ordering::Relaxed);
        tracing::info!(
            target: "controllers",
            carried = carry::count(),
            why,
            "inventory: the table stopped; the weapons beyond the slots are kept stashed"
        );
    } else {
        restore::clear();
        single::clear();
    }
    publish_status();
}

/// The table runs again after a stop that kept the weapons beyond the slots: it started from the
/// slots, and each kept weapon comes back onto its socket, with any a reset recorded meanwhile.
///
/// # Safety
///
/// The game thread, before the world update, after the table's start.
unsafe fn resume() {
    if !KEPT_STOPPED.swap(false, Ordering::Relaxed) {
        return;
    }
    let kept = unsafe { carry::seen() };
    for (seen, socket) in &kept {
        // SAFETY: the carry set keeps the weapon alive.
        let Some(weapon) = (unsafe { (seen.object as *const WeaponBase).as_ref() }) else {
            continue;
        };
        let (Some(object), Some(weapon)) = (engine::object_address(weapon), unsafe {
            engine::weapon_type(weapon)
        }) else {
            continue;
        };
        live::restored(Restored {
            object,
            weapon,
            socket: *socket,
        });
    }
    unsafe { carry::set_stashed(false) };
    let respawning = restore::give_back();
    tracing::info!(
        target: "controllers",
        kept = kept.len(),
        respawning,
        "inventory: the table runs again; the kept weapons are back on the body"
    );
}

/// Whether the last stop kept the weapons beyond the slots for the table's next start.
static KEPT_STOPPED: AtomicBool = AtomicBool::new(false);

/// The weapon at `object`, read live this tick, as the table takes one into a hand: a weapon of
/// a tracked slot, or a heavy weapon, which the table holds only while a hand holds it.
///
/// # Safety
///
/// `object` must be a live weapon, read this tick.
pub(crate) unsafe fn held_of(object: ObjectKey) -> Option<live::Held> {
    let weapon = unsafe { (object as *const WeaponBase).as_ref() }?;
    Some(live::Held {
        object: engine::object_address(weapon)?,
        weapon: unsafe { engine::weapon_type(weapon) }
            .filter(|w| engine::tracks(w.slot()) || w.slot() == WeaponSlot::E_SLOT_HEAVY)?,
    })
}

/// What the hands hold that is not a weapon, from the subsystems that hold them: the physical
/// hands' props, the throw's grenade or the caught one, and the C4 throw's charge, each with the
/// hands that threw theirs since the last tick.
fn held_others() -> live::HeldOthers {
    let mut hands = [None; 2];
    let props = contributions::get().map_or([None; 2], |c| (c.held_props)());
    for (hand, prop) in Hand::BOTH.into_iter().zip(props) {
        // The table holds the object by its address, as an identity.
        hands[hand.index()] = prop
            .and_then(|object| ObjectAddress::from_address(object.address()))
            .map(|object| live::HeldOther {
                object,
                kind: ItemKind::Prop,
                source: TakeSource::World,
            });
    }
    let grenade =
        grenade::held().map(|(hand, object, source)| (hand, object, ItemKind::Grenade, source));
    let charge =
        c4::held().map(|(hand, object)| (hand, object, ItemKind::Charge, TakeSource::Pouch));
    for (hand, object, kind, source) in grenade.into_iter().chain(charge) {
        if let Some(object) = ObjectAddress::from_address(object) {
            hands[hand.index()] = Some(live::HeldOther {
                object,
                kind,
                source,
            });
        }
    }
    let grenades = grenade::take_thrown();
    let charges = c4::take_thrown();
    live::HeldOthers {
        hands,
        thrown: Hand::BOTH.map(|h| grenades[h.index()] || charges[h.index()]),
    }
}

/// The weapons in `owner`'s tracked slots, as the live table reads them.
///
/// # Safety
///
/// `owner` must be the live local player character.
unsafe fn live_slots(owner: &Character) -> Vec<SlotObject> {
    unsafe { engine::slots(owner) }
        .into_iter()
        .filter_map(|(seen, _)| live_slot(seen.object))
        .collect()
}

/// The slot weapon at `object`, which its slot keeps alive, as the live table reads it.
fn live_slot(object: ObjectKey) -> Option<SlotObject> {
    // SAFETY: the slot keeps the weapon alive on the input tick.
    let weapon = unsafe { (object as *const WeaponBase).as_ref() }?;
    Some(SlotObject {
        object: engine::object_address(weapon)?,
        weapon: unsafe { engine::weapon_type(weapon) }?,
    })
}

/// The spawn system is resetting: release every weapon the inventory keeps and forget them all,
/// since the reset removes the weapons in the world and replaces the slots' weapons.
///
/// Each part of the weapon handling resets its own state, in this order, which matters where a step
/// reads what a later one releases or forgets (the safe grenades and the gives depend on no other
/// step):
///
/// 1. the reload's records and ammunition, while the weapons they name are still alive;
/// 2. the safe grenades, whose actors retire;
/// 3. the live loadout table, told which carried weapons the reset releases, read from the carry
///    set before it lets go of them in step 7;
/// 4. the gives in flight;
/// 5. the restore's record of the carried weapons for the respawn (`restore::on_pre_reset`), with
///    whether the slot's pistol is a single one, read before step 6 forgets it, and whether a
///    respawn's lone pistol gets a twin;
/// 6. the single pistols, covered for the slot's new pistol, which can arrive before the restore
///    runs;
/// 7. the inventory's own state, then the carry set, which releases its weapons.
///
/// The respawn's restore is set due at the post-reset event (`restore::on_post_reset`, in
/// [`reset`]), and a load or the frontend's reset retires the safe grenades on its own.
fn on_reset() {
    crate::controllers::weapons::reload::on_pre_reset();
    let released: Vec<ObjectAddress> = carry::objects()
        .into_iter()
        .filter_map(ObjectAddress::from_address)
        .collect();
    grenade::safe::reset();
    live::reset_began(&released);
    gives::on_reset();
    let slot_single = single::slot_single();
    let lone = restore::on_pre_reset(
        carry::records(),
        slot_single,
        carry::stashed(),
        live::reset_is_respawn(),
    );
    single::on_reset(Some(slot_single), lone);
    let mut state = STATE.lock();
    state.status.resets += 1;
    state.release_all("the spawn system reset");
    drop(state);
    let carried = carry::release_all();
    if carried > 0 {
        tracing::info!(target: "controllers", carried, "inventory: released the carried weapons");
    }
    publish_status();
}

fn count_carried_replaced() {
    STATE.lock().status.carried_replaced += 1;
    publish_status();
}

fn publish_status() {
    let (status, game, revision) = {
        let state = STATE.lock();
        let revision = UI_REVISION.fetch_add(1, Ordering::Relaxed);
        (state.status.clone(), state.game.clone(), revision)
    };
    let world_singles = status
        .world
        .iter()
        .filter(|weapon| single::is(weapon.object.get()))
        .map(|weapon| weapon.object)
        .collect();
    let readout = InventoryReadout {
        status,
        published_at: Instant::now(),
        revision,
        game,
        world_singles,
    };
    let readout = Arc::new(readout);
    let mut publication = UI_STATUS.lock();
    if publication
        .as_ref()
        .is_some_and(|current| current.revision > revision)
    {
        return;
    }
    let previous = publication.replace(readout);
    drop(publication);
    drop(previous);
}

static UI_STATUS: Mutex<Option<Arc<InventoryReadout>>> = Mutex::new(None);
static UI_REVISION: AtomicU64 = AtomicU64::new(0);

struct State {
    world: World,
    status: InventoryStatus,
    game: Option<GameInventory>,
}

impl State {
    fn release_all(&mut self, why: &str) {
        if self.status.active {
            tracing::info!(target: "controllers", why, "inventory: released every weapon");
        }
        self.world.clear();
        self.status.active = false;
        self.status.owned = 0;
        self.status.world.clear();
        self.status.carried.clear();
        self.status.with_others = 0;
    }
}

static STATE: Mutex<State> = Mutex::new(State {
    world: World::new(),
    status: InventoryStatus {
        active: false,
        owned: 0,
        world: Vec::new(),
        carried: Vec::new(),
        with_others: 0,
        pins: 0,
        forgotten: 0,
        resets: 0,
        stashed: false,
        carried_replaced: 0,
    },
    game: None,
});

#[cfg(test)]
mod status_tests {
    use std::{num::NonZeroUsize, sync::mpsc, thread, time::Duration};

    use super::*;

    #[test]
    fn actual_ui_query_is_owned_nonblocking_and_preserves_the_legacy_fields() {
        let previous_publication = UI_STATUS.lock().take();
        assert!(matches!(
            peek_status(),
            Err(StatusUnavailable::Uninitialized)
        ));
        let original = status();
        let expected = InventoryStatus {
            active: true,
            owned: 3,
            world: vec![WorldWeapon {
                object: ObjectAddress::new(NonZeroUsize::new(1).unwrap()),
                distance_m: Some(4.5),
                pinned: true,
            }],
            carried: vec![(WeaponSlot::E_SLOT_DUAL_WIELD, Socket::Hip(Hand::Left))],
            with_others: 2,
            pins: 7,
            forgotten: 8,
            resets: 9,
            stashed: true,
            carried_replaced: 10,
        };
        STATE.lock().status = expected.clone();
        publish_status();
        assert_eq!(status(), expected);
        let first = peek_status().unwrap();
        assert_eq!(first.status, expected);

        let owner = STATE.lock();
        let (send, receive) = mpsc::channel();
        let query = thread::spawn(move || send.send(peek_status()).unwrap());
        let result = receive.recv_timeout(Duration::from_secs(1));
        drop(owner);
        query.join().unwrap();
        let readout = result
            .expect("the actual UI query must not wait for STATE")
            .unwrap();
        assert!(Arc::ptr_eq(&first, &readout));
        assert_eq!(readout.status, expected);

        let publication = UI_STATUS.lock();
        assert!(matches!(peek_status(), Err(StatusUnavailable::Busy)));
        drop(publication);
        STATE.lock().status = original;
        *UI_STATUS.lock() = previous_publication;
        assert_eq!(readout.status, expected);
    }
}
