//! The model instances the local player carries, for the render side's ownership test: the
//! wingsuit and parachute objects' models, and each inventory weapon's guns and model parts. Their render infos
//! join the player's own model slots in [`player_draw`], where the near-eye stipple reads them.

use std::sync::atomic::{AtomicBool, Ordering};

use jc3gi::{
    character::character::{AnimatedModel, Character},
    equipment::weapon::{ModelAttachementWeaponComponent, WeaponBase},
    skeletal_animated_object::SkeletalAnimatedObject,
};
use jc3vr_view::hooks::graphics_engine::player_draw;

use crate::controllers::held::native;

/// Publish the render infos of the model instances `character` carries.
///
/// # Safety
///
/// `character` must be the live local character, read on the game thread.
pub(crate) unsafe fn publish(character: &Character) {
    let inventory = &character.m_Inventory;
    let mut infos = Vec::with_capacity(player_draw::CARRIED_INFO_SLOTS);
    // SAFETY: per the contract; each pointer is checked for null before it is read, and the
    // wingsuit and parachute objects and the weapons are held alive by the inventory's strong
    // references.
    unsafe {
        if let Some(wingsuit) = inventory.m_Wingsuit.px.as_ref() {
            object_infos(&wingsuit.base, &mut infos);
        }
        if let Some(parachute) = inventory.m_Parachute.px.as_ref() {
            object_infos(&parachute.base, &mut infos);
        }
        for weapon in inventory
            .m_Weapons
            .iter()
            .filter_map(|slot| slot.px.as_ref())
        {
            weapon_infos(weapon, &mut infos);
        }
    }
    infos.retain(|&info| info != 0);
    let kept = player_draw::publish_player_carried_infos(infos.iter().copied());
    if kept < infos.len() && !TRUNCATION_WARNED.swap(true, Ordering::Relaxed) {
        tracing::warn!(
            kept,
            carried = infos.len(),
            "near stipple: the player carries more models than the render side tracks; the rest \
             are drawn without the stipple"
        );
    }
}

/// Whether the truncation of [`publish`] has been reported.
static TRUNCATION_WARNED: AtomicBool = AtomicBool::new(false);

/// The render info the draws of the model instance at `instance` receive, or zero for none.
fn info_of(instance: usize) -> usize {
    if instance == 0 {
        0
    } else {
        instance + AnimatedModel::MODEL_INSTANCE_RBI_INFO_OFFSET as usize
    }
}

/// A worn object's model slots.
fn object_infos(object: &SkeletalAnimatedObject, infos: &mut Vec<usize>) {
    infos.extend(
        object
            .m_AnimatedModel
            .m_ModelInstances
            .iter()
            .map(|&instance| info_of(instance as usize)),
    );
}

/// A weapon's guns and model parts.
///
/// # Safety
///
/// `weapon` must be live.
unsafe fn weapon_infos(weapon: &WeaponBase, infos: &mut Vec<usize>) {
    for index in 0..unsafe { native::gun_count(weapon) } {
        if let Some(gun) = unsafe { native::gun_ptr(weapon, index) } {
            // SAFETY: each gun is its own object, live with the weapon.
            infos.push(info_of(
                unsafe { gun.as_ref() }.m_BaseModelInstance as usize,
            ));
        }
    }
    for component in unsafe { weapon.m_WeaponComponents.as_slice() } {
        let Some(component) = (unsafe { component.px.as_mut() }) else {
            continue;
        };
        // SAFETY: the component belongs to the live weapon; the test also takes the barrel recoil
        // and spin parts, which derive from the model part.
        if unsafe { component.IsType(ModelAttachementWeaponComponent::TYPE_ID()) } {
            let part = unsafe { &*(component as *mut _ as *const ModelAttachementWeaponComponent) };
            infos.push(info_of(part.m_BaseModelInstance as usize));
        }
    }
}
