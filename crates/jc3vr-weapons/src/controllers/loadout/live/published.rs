//! The live table as the placement and the other detours read it: each hand's weapon, lock-free,
//! and the place of every item the table has on the body.
//!
//! The detours run on the simulation's worker threads for every character, so the hands' weapons
//! are published as one pointer per hand ([`hand_of`], [`in_hand`]), compared before any lock. What
//! each hand holds of any kind ([`held_kind`]) is behind a leaf lock, and the places on the body
//! and the items there ([`place_of`], [`item_of`]) behind another. All of them are written from the
//! table under its lock, after every fold that can move an item: at the end of each input tick, and
//! at once for the moves the hands make between ticks, so the next placement already follows them.
//! A change of a hand's weapon drops the take's captured grip placements
//! ([`crate::controllers::weapons::hold::take::invalidate_handle_placements`]) before the new hands
//! are published.

use std::{
    ptr,
    sync::atomic::{AtomicPtr, Ordering},
};

use jc3gi::equipment::weapon::WeaponBase;
use jc3vr_core::game_ptr::GamePtr;
use jc3vr_input::frame::Hand;
use parking_lot::Mutex;

use crate::controllers::{
    loadout::{
        binding::ObjectAddress,
        item::{ItemId, ItemKind},
        table::{Loadout, Place},
    },
    weapons::hold::take::invalidate_handle_placements,
};

/// The hand holding `weapon`, when the table has it in one.
pub fn hand_of(weapon: GamePtr<WeaponBase>) -> Option<Hand> {
    Hand::BOTH
        .into_iter()
        .find(|&hand| in_hand(hand) == Some(weapon))
}

/// What the table has in `hand`, of any kind, when it has an item there.
pub fn held_kind(hand: Hand) -> Option<ItemKind> {
    HELD.lock()[hand.index()]
}

/// The weapon in `hand`, when the table has one there.
#[inline]
pub fn in_hand(hand: Hand) -> Option<GamePtr<WeaponBase>> {
    GamePtr::new(HANDS[hand.index()].load(Ordering::Relaxed))
}

/// Where on the body the table has `weapon`: a hand or a socket.
pub fn place_of(weapon: GamePtr<WeaponBase>) -> Option<Place> {
    let address = ObjectAddress::from(weapon);
    PLACES
        .lock()
        .iter()
        .find(|(object, _, _)| *object == address)
        .map(|&(_, _, place)| place)
}

/// The item the table binds to `weapon` on the body.
pub fn item_of(weapon: GamePtr<WeaponBase>) -> Option<ItemId> {
    let address = ObjectAddress::from(weapon);
    PLACES
        .lock()
        .iter()
        .find(|(object, _, _)| *object == address)
        .map(|&(_, item, _)| item)
}

/// Publish `table`'s hands and its places on the body.
pub(super) fn publish(table: &Loadout) {
    #[cfg(test)]
    let _guard = PUBLICATION_TEST_LOCK.lock();
    let weapons = Hand::BOTH.map(|hand| {
        table
            .held(hand)
            .and_then(|item| item.weapon_ptr())
            .map_or(ptr::null_mut(), GamePtr::as_ptr)
    });
    if Hand::BOTH
        .into_iter()
        .any(|hand| HANDS[hand.index()].load(Ordering::Relaxed) != weapons[hand.index()])
    {
        // Under the table's lock: the invalidation takes only its own leaf lock.
        invalidate_handle_placements();
    }
    for hand in Hand::BOTH {
        HANDS[hand.index()].store(weapons[hand.index()], Ordering::Relaxed);
    }
    *HELD.lock() = Hand::BOTH.map(|hand| table.held(hand).map(|item| item.kind));
    let mut places = PLACES.lock();
    places.clear();
    places.extend(table.items().filter_map(|item| {
        let object = item.binding.address()?;
        match item.place {
            Place::Hand(_) | Place::Socket(_) => Some((object, item.id, item.place)),
            Place::World(_) => None,
        }
    }));
}

/// Publish an empty table: the table stopped.
pub(super) fn clear() {
    #[cfg(test)]
    let _guard = PUBLICATION_TEST_LOCK.lock();
    invalidate_handle_placements();
    for hand in &HANDS {
        hand.store(ptr::null_mut(), Ordering::Relaxed);
    }
    *HELD.lock() = [None; 2];
    PLACES.lock().clear();
}

#[cfg(test)]
static PUBLICATION_TEST_LOCK: parking_lot::ReentrantMutex<()> =
    parking_lot::ReentrantMutex::new(());

static HANDS: [AtomicPtr<WeaponBase>; 2] = [const { AtomicPtr::new(ptr::null_mut()) }; 2];
/// What each hand holds, of any kind, by [`Hand::index`].
static HELD: Mutex<[Option<ItemKind>; 2]> = Mutex::new([None; 2]);
static PLACES: Mutex<Vec<(ObjectAddress, ItemId, Place)>> = Mutex::new(Vec::new());

#[cfg(test)]
mod tests {
    use std::num::NonZeroU64;

    use super::*;
    use crate::controllers::loadout::{BodyLayout, Departure, safe_items::ItemLeaseId};

    #[test]
    fn safe_item_moves_publish_hand_occupancy_without_a_native_alias() {
        let _guard = PUBLICATION_TEST_LOCK.lock();
        let mut table = Loadout::new(BodyLayout::full(Hand::Right));
        let item = table
            .admit_safe_item(ItemLeaseId::new(NonZeroU64::MIN), Hand::Left)
            .unwrap();
        publish(&table);
        assert_eq!(held_kind(Hand::Left), Some(ItemKind::Grenade));
        assert_eq!(in_hand(Hand::Left), None);
        assert!(PLACES.lock().is_empty());
        let item = table
            .move_safe_item(item, Place::Hand(Hand::Right))
            .unwrap();
        publish(&table);
        assert_eq!(held_kind(Hand::Left), None);
        assert_eq!(held_kind(Hand::Right), Some(ItemKind::Grenade));
        assert_eq!(in_hand(Hand::Right), None);
        let item = table
            .move_safe_item(item, Place::World(Departure::Dropped))
            .unwrap();
        publish(&table);
        assert_eq!(held_kind(Hand::Right), None);
        assert_eq!(table.retire_safe_item(item), Ok(item.binding.lease));
        publish(&table);
        assert!(PLACES.lock().is_empty());
        clear();
    }
}
