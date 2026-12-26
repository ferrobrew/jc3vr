//! Typed pointers to the game's objects, and the conversions between an object's addresses.
//!
//! One game object circulates under two addresses. A physics query, a body's owner, and the
//! engine's own class pointers name the start of the object, where its `CPhysicsGameObject` base
//! lies; a weak or shared reference, a weapon's holder, and the run-time type tests name the
//! `CGameObject` subobject inside it. Reading one as the other calls a virtual through the wrong
//! vtable, so a [`GamePtr`] carries the class it points at and the two never convert silently:
//!
//! - `GamePtr::physics_object` and `GamePtr::game_object` go from a class that starts with its
//!   physics game object ([`PhysicsClass`]) to its bases, which every such object has;
//! - `GamePtr::downcast` goes back from either address, through the engine's run-time type test,
//!   and `GamePtr::downcast_unchecked` without it, where the caller already knows the class.
//!
//! An explosive circulates under three. Its start is what the engine's class pointers name, its
//! physics game object lies further in and is what its body's owner names, and its `CGameObject`
//! subobject is a little past that. It has its own conversions: `GamePtr::<Explosive>::body_owner`,
//! `GamePtr::<Explosive>::game_object`, and back from its game object, `GamePtr::explosive`.
//!
//! These are the only places a subobject's offset is applied to a typed pointer.

use std::{
    fmt,
    hash::{Hash, Hasher},
    ptr::NonNull,
};

use jc3gi::{
    character::character::Character,
    equipment::{explosive::Explosive, weapon::WeaponBase},
    game::GameObject,
    physics::{PhysicsGameObject, RigidObject},
    vehicle::{parts::VehiclePartGameObject, vehicle::Vehicle},
};

/// A non-null pointer to a `T` in the game's memory.
///
/// It is an address with a type: holding, copying, comparing, or converting one touches no memory
/// and says nothing about whether the object still lives. Only a dereference does, and every one is
/// `unsafe` and written out at its site.
///
/// A physics game object is accepted where one is expected:
///
/// ```
/// # use jc3gi::{game::GameObject, physics::PhysicsGameObject};
/// # use jc3vr_core::game_ptr::GamePtr;
/// fn wants_physics_object(_: GamePtr<PhysicsGameObject>) {}
/// fn pass(object: GamePtr<PhysicsGameObject>) {
///     wants_physics_object(object);
/// }
/// ```
///
/// and its `CGameObject` subobject is not:
///
/// ```compile_fail,E0308
/// # use jc3gi::{game::GameObject, physics::PhysicsGameObject};
/// # use jc3vr_core::game_ptr::GamePtr;
/// fn wants_physics_object(_: GamePtr<PhysicsGameObject>) {}
/// fn pass(object: GamePtr<GameObject>) {
///     wants_physics_object(object);
/// }
/// ```
///
/// A weapon reaches its game object only through the named conversion:
///
/// ```
/// # use jc3gi::{equipment::weapon::WeaponBase, game::GameObject};
/// # use jc3vr_core::game_ptr::GamePtr;
/// fn wants_game_object(_: GamePtr<GameObject>) {}
/// fn pass(weapon: GamePtr<WeaponBase>) {
///     wants_game_object(weapon.game_object());
/// }
/// ```
///
/// ```compile_fail,E0308
/// # use jc3gi::{equipment::weapon::WeaponBase, game::GameObject};
/// # use jc3vr_core::game_ptr::GamePtr;
/// fn wants_game_object(_: GamePtr<GameObject>) {}
/// fn pass(weapon: GamePtr<WeaponBase>) {
///     wants_game_object(weapon);
/// }
/// ```
///
/// An explosive's start is not its body's owner, so it has no `physics_object`:
///
/// ```
/// # use jc3gi::{equipment::explosive::Explosive, physics::PhysicsGameObject};
/// # use jc3vr_core::game_ptr::GamePtr;
/// fn wants_physics_object(_: GamePtr<PhysicsGameObject>) {}
/// fn pass(charge: GamePtr<Explosive>) {
///     wants_physics_object(charge.body_owner());
/// }
/// ```
///
/// ```compile_fail,E0599
/// # use jc3gi::{equipment::explosive::Explosive, physics::PhysicsGameObject};
/// # use jc3vr_core::game_ptr::GamePtr;
/// fn wants_physics_object(_: GamePtr<PhysicsGameObject>) {}
/// fn pass(charge: GamePtr<Explosive>) {
///     wants_physics_object(charge.physics_object());
/// }
/// ```
#[repr(transparent)]
pub struct GamePtr<T>(NonNull<T>);

// SAFETY: the pointer owns nothing and lends nothing. Safe code can only copy it, compare it, print
// it, or offset it to a base, none of which reads the object, so moving or sharing the address
// between threads cannot race. Reaching the object takes an `unsafe` dereference, whose caller
// answers for the thread the engine allows it on and for the object being alive there.
unsafe impl<T> Send for GamePtr<T> {}
// SAFETY: as for `Send`; a shared `GamePtr` gives out only copies of the address.
unsafe impl<T> Sync for GamePtr<T> {}

impl<T> GamePtr<T> {
    /// The pointer `ptr`, or `None` for null. The caller's pointer type says what is there, so an
    /// integer or an untyped pointer is cast at the one place that knows what it was read from.
    #[inline]
    pub const fn new(ptr: *const T) -> Option<Self> {
        match NonNull::new(ptr.cast_mut()) {
            Some(ptr) => Some(Self(ptr)),
            None => None,
        }
    }

    /// The pointer to the live object `object`.
    #[inline]
    pub const fn from_ref(object: &T) -> Self {
        Self(NonNull::from_ref(object))
    }

    /// The raw pointer, to dereference or to hand to the engine.
    #[inline]
    pub const fn as_ptr(self) -> *mut T {
        self.0.as_ptr()
    }

    /// The address as an integer, for an identity key, a recorded value, or the log. Nothing turns
    /// it back into a pointer.
    #[inline]
    pub fn address(self) -> usize {
        self.as_ptr() as usize
    }
}

/// A handle a caller already checked for null.
impl<T> From<NonNull<T>> for GamePtr<T> {
    #[inline]
    fn from(ptr: NonNull<T>) -> Self {
        Self(ptr)
    }
}

impl<T: PhysicsClass> GamePtr<T> {
    /// The object as its `CPhysicsGameObject` base, as a physics query and a body's owner name it.
    #[inline]
    pub const fn physics_object(self) -> GamePtr<PhysicsGameObject> {
        GamePtr(self.0.cast())
    }

    /// The object's `CGameObject` subobject, as references, holders, and the type tests name it.
    #[inline]
    pub fn game_object(self) -> GamePtr<GameObject> {
        offset(self, GAME_OBJECT_OFFSET)
    }

    /// Whether the object is of the class `type_id` names, or derives from it
    /// ([`GameObject::IsType`]).
    ///
    /// # Safety
    ///
    /// The object must be live, on a thread that may read it.
    #[inline]
    pub unsafe fn is_type(self, type_id: *const u32) -> bool {
        unsafe { (*self.game_object().as_ptr()).IsType(type_id) }
    }
}

impl GamePtr<PhysicsGameObject> {
    /// The object as a `T`, when the engine's type test says it is one.
    ///
    /// # Safety
    ///
    /// As [`GamePtr::is_type`].
    #[inline]
    pub unsafe fn downcast<T: PhysicsClass>(self) -> Option<GamePtr<T>> {
        unsafe { self.is_type(T::type_id()) }.then(|| GamePtr(self.0.cast()))
    }

    /// The object as a `T`, where the caller already knows it is one and a second type test would
    /// be another read of the object.
    ///
    /// # Safety
    ///
    /// The object must have been tested to be a `T`, or read from where only a `T` is stored.
    #[inline]
    pub const unsafe fn downcast_unchecked<T: PhysicsClass>(self) -> GamePtr<T> {
        GamePtr(self.0.cast())
    }
}

impl GamePtr<GameObject> {
    /// The object this `CGameObject` subobject belongs to as a `T`, when the engine's type test
    /// says it is one.
    ///
    /// # Safety
    ///
    /// The object must be live, on a thread that may read it.
    #[inline]
    pub unsafe fn downcast<T: PhysicsClass>(self) -> Option<GamePtr<T>> {
        if !unsafe { (*self.as_ptr()).IsType(T::type_id()) } {
            return None;
        }
        GamePtr::new(self.as_ptr().wrapping_byte_sub(GAME_OBJECT_OFFSET).cast())
    }

    /// The object this `CGameObject` subobject belongs to as a `T`, where the caller already knows
    /// it is one and a type test would be another read of the object.
    ///
    /// # Safety
    ///
    /// The object must have been tested to be a `T`, or read from where only a `T` is stored.
    #[inline]
    pub unsafe fn downcast_unchecked<T: PhysicsClass>(self) -> GamePtr<T> {
        offset_back(self, GAME_OBJECT_OFFSET)
    }

    /// The explosive this `CGameObject` subobject belongs to. There is no tested form: every
    /// reference the mod follows here is one that only an explosive is stored in.
    ///
    /// # Safety
    ///
    /// The object must be an explosive's, read from where only an explosive is stored.
    #[inline]
    pub unsafe fn explosive(self) -> GamePtr<Explosive> {
        offset_back(self, EXPLOSIVE_GAME_OBJECT_OFFSET)
    }

    /// The physics game object this `CGameObject` subobject belongs to, or `None` for an object
    /// without one.
    ///
    /// # Safety
    ///
    /// As [`GamePtr::downcast`].
    #[inline]
    pub unsafe fn owning_physics_object(self) -> Option<GamePtr<PhysicsGameObject>> {
        unsafe { self.downcast() }
    }
}

/// An explosive's addresses. A grenade and a planted charge start with their explosive, so either
/// is cast to one where it is read.
impl GamePtr<Explosive> {
    /// The explosive's `CGameObject` subobject, as weak references and its render update name it.
    #[inline]
    pub fn game_object(self) -> GamePtr<GameObject> {
        offset(self, EXPLOSIVE_GAME_OBJECT_OFFSET)
    }

    /// The physics game object inside the explosive, as its body's owner and a physics query name
    /// it.
    #[inline]
    pub fn body_owner(self) -> GamePtr<PhysicsGameObject> {
        offset(self, EXPLOSIVE_GAME_OBJECT_OFFSET - GAME_OBJECT_OFFSET)
    }
}

/// A class whose `CPhysicsGameObject` base lies at its start, so that a pointer to the object is a
/// pointer to its physics game object. An explosive is not one: its physics game object lies inside
/// it ([`Explosive::GAME_OBJECT_BASE_OFFSET`]), and it has conversions of its own.
///
/// # Safety
///
/// The class must start with its `CPhysicsGameObject` base, and [`Self::type_id`] must return the
/// class's own run-time type id.
pub unsafe trait PhysicsClass {
    /// The class's run-time type id, for [`GameObject::IsType`].
    ///
    /// # Safety
    ///
    /// The game's image must be loaded; the engine registers the id on first use.
    unsafe fn type_id() -> *const u32;
}

// SAFETY: the base itself.
unsafe impl PhysicsClass for PhysicsGameObject {
    unsafe fn type_id() -> *const u32 {
        unsafe { PhysicsGameObject::TYPE_ID() }
    }
}

// SAFETY: a character carries its `CGameObject` where a physics game object does (checked below),
// and a physics query reports the character's own address.
unsafe impl PhysicsClass for Character {
    unsafe fn type_id() -> *const u32 {
        unsafe { Character::TYPE_ID() }
    }
}

// SAFETY: a vehicle carries its `CGameObject` at a character's offset (see [`Vehicle`]), and a
// physics query reports the vehicle's own address.
unsafe impl PhysicsClass for Vehicle {
    unsafe fn type_id() -> *const u32 {
        unsafe { Vehicle::TYPE_ID() }
    }
}

// SAFETY: a rigid object is a physics game object (see [`RigidObject`]).
unsafe impl PhysicsClass for RigidObject {
    unsafe fn type_id() -> *const u32 {
        unsafe { RigidObject::TYPE_ID() }
    }
}

// SAFETY: a loosened vehicle part is a rigid object (see [`VehiclePartGameObject`]).
unsafe impl PhysicsClass for VehiclePartGameObject {
    unsafe fn type_id() -> *const u32 {
        unsafe { VehiclePartGameObject::TYPE_ID() }
    }
}

// SAFETY: a weapon is a physics game object (see [`WeaponBase`]) that carries its `CGameObject`
// where one does (checked below).
unsafe impl PhysicsClass for WeaponBase {
    unsafe fn type_id() -> *const u32 {
        unsafe { WeaponBase::TYPE_ID() }
    }
}

// Written out rather than derived: a derive would ask the same of `T`, which the pointer does not
// need.
impl<T> Copy for GamePtr<T> {}

impl<T> Clone for GamePtr<T> {
    #[inline]
    fn clone(&self) -> Self {
        *self
    }
}

impl<T> PartialEq for GamePtr<T> {
    #[inline]
    fn eq(&self, other: &Self) -> bool {
        self.0 == other.0
    }
}

impl<T> Eq for GamePtr<T> {}

impl<T> Hash for GamePtr<T> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.0.hash(state);
    }
}

/// The address as an integer prints, in decimal unless the format asks otherwise: a tracking
/// recording keeps some values as their `Debug` text, and an address in one reads as an integer.
impl<T> fmt::Debug for GamePtr<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(&self.address(), f)
    }
}

/// The subobject `bytes` into the object at `object`.
#[inline]
fn offset<T, U>(object: GamePtr<T>, bytes: usize) -> GamePtr<U> {
    // Wrapping, as the address is not checked to be a live allocation here; a live object's
    // subobject lies inside it, so the result is never null.
    GamePtr::new(object.as_ptr().wrapping_byte_add(bytes).cast())
        .expect("game pointer: a subobject's address wrapped to null")
}

/// The object whose subobject `bytes` into it is at `subobject`.
#[inline]
fn offset_back<T, U>(subobject: GamePtr<T>, bytes: usize) -> GamePtr<U> {
    // Wrapping, as in `offset`; the object holding a live subobject starts past null.
    GamePtr::new(subobject.as_ptr().wrapping_byte_sub(bytes).cast())
        .expect("game pointer: an object's address wrapped to null")
}

/// How far into a physics game object its `CGameObject` subobject lies.
const GAME_OBJECT_OFFSET: usize = PhysicsGameObject::GAME_OBJECT_BASE_OFFSET as usize;

/// How far into an explosive its `CGameObject` subobject lies, past its physics game object's
/// start.
const EXPLOSIVE_GAME_OBJECT_OFFSET: usize = Explosive::GAME_OBJECT_BASE_OFFSET as usize;

// The classes whose own offset the bindings name must agree with the base's, or `game_object`
// would be wrong for them.
const _: () = {
    assert!(Character::GAME_OBJECT_BASE_OFFSET == PhysicsGameObject::GAME_OBJECT_BASE_OFFSET);
    assert!(WeaponBase::GAME_OBJECT_BASE_OFFSET == PhysicsGameObject::GAME_OBJECT_BASE_OFFSET);
};

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    /// A pointer to no object, which nothing here dereferences.
    fn at<T>(address: usize) -> GamePtr<T> {
        GamePtr::new(address as *const T).unwrap()
    }

    #[test]
    fn a_null_pointer_is_none() {
        assert_eq!(GamePtr::<Vehicle>::new(std::ptr::null()), None);
        assert_eq!(at::<Vehicle>(0x1000).address(), 0x1000);
    }

    #[test]
    fn an_optional_pointer_is_as_wide_as_a_raw_one() {
        assert_eq!(size_of::<Option<GamePtr<Vehicle>>>(), size_of::<usize>());
    }

    #[test]
    fn a_class_shares_its_address_with_its_physics_object_and_not_with_its_game_object() {
        let weapon = at::<WeaponBase>(0x1000);
        assert_eq!(weapon.physics_object().address(), 0x1000);
        assert_eq!(
            weapon.game_object().address(),
            0x1000 + WeaponBase::GAME_OBJECT_BASE_OFFSET as usize
        );
        assert_eq!(weapon.game_object(), weapon.physics_object().game_object());
    }

    #[test]
    fn a_known_class_goes_back_from_its_game_object_to_its_start() {
        let weapon = at::<WeaponBase>(0x1000);
        // SAFETY: the conversion reads nothing, and the subobject is the weapon's own.
        let back = unsafe { weapon.game_object().downcast_unchecked::<WeaponBase>() };
        assert_eq!(back, weapon);
    }

    #[test]
    fn an_explosives_three_addresses_differ_and_lead_to_each_other() {
        let explosive = at::<Explosive>(0x1000);
        let owner = explosive.body_owner();
        let object = explosive.game_object();
        assert_ne!(owner.address(), explosive.address());
        assert_ne!(object.address(), owner.address());
        assert_eq!(owner.game_object(), object);
        // SAFETY: the conversion reads nothing, and the subobject is the explosive's own.
        assert_eq!(unsafe { object.explosive() }, explosive);
    }

    #[test]
    fn pointers_are_equal_and_hash_alike_by_address() {
        let set = HashSet::from([at::<Vehicle>(0x1000), at(0x1000), at(0x2000)]);
        assert_eq!(set.len(), 2);
        assert!(set.contains(&at(0x2000)));
    }

    #[test]
    fn a_pointer_prints_as_its_address_does() {
        let pointer = at::<Vehicle>(0x1a40);
        assert_eq!(format!("{pointer:?}"), format!("{:?}", 0x1a40usize));
        assert_eq!(format!("{pointer:#x?}"), "0x1a40");
    }

    #[test]
    fn a_pointer_crosses_threads() {
        fn crosses<T: Send + Sync>() {}
        crosses::<GamePtr<Vehicle>>();
    }
}
