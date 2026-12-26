//! The live-object binding beside the table's item identity.
//!
//! A native binding can await a replacement object across a spawn reset. Bindings establish
//! neither engine liveness nor resource ownership.

use std::{fmt, num::NonZeroUsize};

use jc3gi::{
    character::inventory::WeaponSlot,
    equipment::{explosive::Explosive, weapon::WeaponBase},
    physics::PhysicsGameObject,
};
use jc3vr_core::game_ptr::GamePtr;

use crate::controllers::loadout::{item::slot_label, safe_items::SafeItemBinding};

/// A live game object's address, as the key the table knows it by: a weapon's start, a prop's
/// physics game object, or a held grenade's or charge's start.
///
/// It stays an integer because it mixes the three and the table only ever compares it; the item's
/// kind says which it is. It is built from a typed pointer of one of the three, so an object's
/// `CGameObject` address cannot become one. The one way back to a pointer is
/// [`ItemView::weapon_ptr`](crate::controllers::loadout::ItemView::weapon_ptr), for an item whose
/// kind says it is a weapon.
#[derive(Debug, Copy, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ObjectAddress(NonZeroUsize);

impl ObjectAddress {
    /// The address of no object, for the tests that only compare one.
    #[cfg(test)]
    pub(crate) const fn new(address: NonZeroUsize) -> ObjectAddress {
        ObjectAddress(address)
    }

    /// The address as an integer, for a recorded or logged value.
    pub const fn get(self) -> usize {
        self.0.get()
    }

    fn of<T>(object: GamePtr<T>) -> ObjectAddress {
        ObjectAddress(
            NonZeroUsize::new(object.address()).expect("loadout: a game pointer is never null"),
        )
    }
}

impl From<GamePtr<WeaponBase>> for ObjectAddress {
    fn from(weapon: GamePtr<WeaponBase>) -> ObjectAddress {
        ObjectAddress::of(weapon)
    }
}

impl From<GamePtr<PhysicsGameObject>> for ObjectAddress {
    fn from(prop: GamePtr<PhysicsGameObject>) -> ObjectAddress {
        ObjectAddress::of(prop)
    }
}

impl From<GamePtr<Explosive>> for ObjectAddress {
    fn from(explosive: GamePtr<Explosive>) -> ObjectAddress {
        ObjectAddress::of(explosive)
    }
}

impl fmt::Display for ObjectAddress {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:#x}", self.0)
    }
}

/// An item's native object, pending native binding, or actor-free model identity.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum Binding {
    /// A live object.
    Live(ObjectAddress),
    /// None yet: the item waits for the game's object of its type.
    Awaiting(Awaiting),
    /// A runtime actor-free item whose model resource is retained by its provider.
    SafeItem(SafeItemBinding),
}

impl Binding {
    /// The live object's address, while bound to one.
    pub const fn address(self) -> Option<ObjectAddress> {
        match self {
            Binding::Live(address) => Some(address),
            Binding::Awaiting(_) => None,
            Binding::SafeItem(_) => None,
        }
    }
}

impl fmt::Display for Binding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Binding::Live(address) => write!(f, "object {address}"),
            Binding::Awaiting(Awaiting::Slot(slot)) => write!(
                f,
                "waiting for the spawn reset's new weapon in the {} slot",
                slot_label(*slot)
            ),
            Binding::Awaiting(Awaiting::Respawn) => f.write_str("waiting to be spawned again"),
            Binding::SafeItem(binding) => write!(f, "safe item, {}", binding.lease),
        }
    }
}

/// What an unbound item waits for.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum Awaiting {
    /// The spawn reset's new object of the item's type in this slot.
    Slot(WeaponSlot),
    /// A spawn of the item's type: an item a restore brings back whose object is gone.
    Respawn,
}
