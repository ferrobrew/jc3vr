//! The models of a thing a hand can take ([`ModelSet`]), for the outline that shows it can
//! ([`glow`](crate::controllers::grab::glow)).
//!
//! Only a model the engine can outline is one of them, and none is where the thing's main one cannot be, so
//! that what would hardly glow keeps its ring.
//!
//! A provider reads them where it has the live object, and the set then only names them: an address in
//! it is compared with those of the models being drawn and never followed.

use std::num::NonZeroUsize;

use jc3gi::{
    equipment::weapon::{ModelAttachementWeaponComponent, WeaponBase},
    game::GameObject,
    graphics_engine::model_instance::ModelInstance,
    physics::PhysicsGameObject,
    vehicle::parts::PartInstance,
};
use jc3vr_view::outline::Reach;

use crate::controllers::held::native;

/// The addresses of a few model instances, each with how far its outline can reach.
#[derive(Debug, Copy, Clone, PartialEq, Eq, Default)]
pub struct ModelSet {
    models: [Option<(usize, Reach)>; ModelSet::CAPACITY],
}

impl ModelSet {
    /// A gun with its parts, and a character with what he wears, have no more.
    pub const CAPACITY: usize = 12;

    pub const EMPTY: Self = Self {
        models: [None; Self::CAPACITY],
    };

    /// The set of the one model instance at `model`, or of none for null.
    ///
    /// # Safety
    ///
    /// `model` must be null or live.
    pub unsafe fn one(model: *const ModelInstance) -> Self {
        let mut set = Self::EMPTY;
        // SAFETY: forwarded from the caller.
        unsafe { set.add(model) };
        set
    }

    /// The set of the instances at these addresses.
    pub fn of(models: impl IntoIterator<Item = (usize, Reach)>) -> Self {
        let mut set = Self::EMPTY;
        for (model, reach) in models {
            set.insert(model, reach);
        }
        set
    }

    /// The guns and the model parts of `weapon`.
    ///
    /// # Safety
    ///
    /// `weapon` must be null or live, on a thread its parts do not change under.
    pub unsafe fn of_weapon(weapon: *const WeaponBase) -> Self {
        let mut set = Self::EMPTY;
        // SAFETY: per this function's contract; the guns and the components belong to the weapon, and the
        // barrel recoil and spin parts, which the type test also takes, derive from the model part.
        unsafe {
            let Some(weapon) = weapon.as_ref() else {
                return set;
            };
            let guns = native::gun_count(weapon);
            for index in 0..guns {
                if let Some(gun) = native::gun_ptr(weapon, index) {
                    set.add(gun.as_ref().m_BaseModelInstance);
                }
            }
            if guns > 0 && set.is_empty() {
                return set;
            }
            for component in weapon.m_WeaponComponents.as_slice() {
                let Some(component) = component.px.as_mut() else {
                    continue;
                };
                if component.IsType(ModelAttachementWeaponComponent::TYPE_ID()) {
                    let part = &*std::ptr::from_mut(component)
                        .cast_const()
                        .cast::<ModelAttachementWeaponComponent>();
                    set.add(part.m_BaseModelInstance);
                }
            }
        }
        set
    }

    /// Gun `index` of `weapon` where it holds a pair that is taken one at a time, and all of a weapon
    /// with one gun.
    ///
    /// # Safety
    ///
    /// As [`Self::of_weapon`].
    pub unsafe fn of_gun(weapon: *const WeaponBase, index: usize) -> Self {
        // SAFETY: forwarded from the caller.
        unsafe {
            match weapon.as_ref() {
                Some(pair) if native::gun_count(pair) > 1 => native::gun_ptr(pair, index)
                    .map_or(Self::EMPTY, |gun| {
                        Self::one(gun.as_ref().m_BaseModelInstance)
                    }),
                _ => Self::of_weapon(weapon),
            }
        }
    }

    /// The models of the physics game object at `object`: a gun with its parts, a character with what he
    /// wears, or a loose object. A vehicle has none of its own, only its parts do ([`Self::of_part`]).
    ///
    /// # Safety
    ///
    /// `object` must be a live [`PhysicsGameObject`], on the game thread.
    pub unsafe fn of_object(object: NonZeroUsize) -> Self {
        // SAFETY: per this function's contract; the subobject lies at this offset in every one.
        unsafe {
            let game_object = &*((object.get()
                + PhysicsGameObject::GAME_OBJECT_BASE_OFFSET as usize)
                as *const GameObject);
            if game_object.IsType(WeaponBase::TYPE_ID()) {
                return Self::of_weapon(object.get() as *const WeaponBase);
            }
            let mut set = Self::EMPTY;
            for index in 0..game_object.GetNumModels().min(Self::CAPACITY as u64) {
                set.add(game_object.GetModelByIndex(index));
                if set.is_empty() {
                    break;
                }
            }
            if set.is_empty() {
                set.add(game_object.GetModel());
            }
            set
        }
    }

    /// The model of a vehicle's part, such as a door.
    ///
    /// # Safety
    ///
    /// `part` must be live, on the game thread.
    pub unsafe fn of_part(part: &PartInstance) -> Self {
        // SAFETY: a live part's model instance is live.
        unsafe { Self::one(part.m_PartModelInstance) }
    }

    pub fn is_empty(&self) -> bool {
        self.models[0].is_none()
    }

    pub fn iter(&self) -> impl Iterator<Item = (usize, Reach)> + '_ {
        self.models.iter().copied().flatten()
    }

    /// Add the instance at `model`, unless it is null or cannot be outlined.
    ///
    /// # Safety
    ///
    /// `model` must be null or live.
    unsafe fn add(&mut self, model: *const ModelInstance) {
        // SAFETY: per this function's contract.
        if let Some(reach) = unsafe { model.as_ref().and_then(|live| Reach::of(live)) } {
            self.insert(model as usize, reach);
        }
    }

    /// Hold the instance at `model`, unless it is in the set already or one too many.
    fn insert(&mut self, model: usize, reach: Reach) {
        if self.iter().any(|(other, _)| other == model) {
            return;
        }
        if let Some(free) = self.models.iter_mut().find(|slot| slot.is_none()) {
            *free = Some((model, reach));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_set_holds_each_model_once_up_to_its_capacity() {
        assert!(ModelSet::EMPTY.is_empty());
        let set = ModelSet::of([(1, Reach::Fine), (2, Reach::Wide), (1, Reach::Fine)]);
        let models: Vec<_> = set.iter().collect();
        assert_eq!(models, [(1, Reach::Fine), (2, Reach::Wide)]);
        let many = ModelSet::of((1..=2 * ModelSet::CAPACITY).map(|model| (model, Reach::Fine)));
        assert_eq!(many.iter().count(), ModelSet::CAPACITY);
    }
}
