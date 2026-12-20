//! The model instances the local player carries, for the render side's ownership test: the
//! wingsuit and parachute objects' models, the boost wingsuit's guns, each inventory weapon's guns
//! and model parts, and the grappling hook's device on the forearm. Their render infos join the
//! player's own model slots in [`player_draw`], where the near-eye stipple reads them.

use std::{
    ptr,
    sync::atomic::{AtomicBool, Ordering},
};

use jc3gi::{
    character::character::{AnimatedModel, Character},
    equipment::{
        grappling_hook::GrapplingHook,
        weapon::{ModelAttachementWeaponComponent, WeaponBase},
    },
    physics::{PhysicsGameObject, RigidObject},
    skeletal_animated_object::SkeletalAnimatedObject,
};
use jc3vr_view::hooks::graphics_engine::player_draw;
use parking_lot::Mutex;

use crate::controllers::{held::native, physics::grapple_hook};

/// Publish the render infos of the model instances `character` carries.
///
/// # Safety
///
/// `character` must be the live local character, read on the game thread.
pub(crate) unsafe fn publish(character: &Character) {
    let inventory = &character.m_Inventory;
    let mut infos = Vec::with_capacity(player_draw::CARRIED_INFO_SLOTS);
    let mut counts = Counts::default();
    // SAFETY: per the contract; each pointer is checked for null before it is read, and the
    // wingsuit and parachute objects, the wingsuit's guns, the weapons, and the hook's children are
    // held alive by the strong references they are reached through.
    unsafe {
        if let Some(wingsuit) = inventory.m_Wingsuit.px.as_ref() {
            counts.wingsuit = counted(&mut infos, |infos| object_infos(&wingsuit.base, infos));
            counts.wingsuit_guns = counted(&mut infos, |infos| {
                for gun in wingsuit
                    .m_Weapons
                    .as_slice()
                    .iter()
                    .filter_map(|slot| slot.px.as_ref())
                {
                    weapon_infos(gun, infos);
                }
            });
        }
        if let Some(parachute) = inventory.m_Parachute.px.as_ref() {
            counts.parachute = counted(&mut infos, |infos| object_infos(&parachute.base, infos));
        }
        counts.weapons = counted(&mut infos, |infos| {
            for weapon in inventory
                .m_Weapons
                .iter()
                .filter_map(|slot| slot.px.as_ref())
            {
                weapon_infos(weapon, infos);
            }
        });
        if let Some(hook) = grapple_hook::of(character) {
            counts.grapple = counted(&mut infos, |infos| hook_infos(hook, infos));
        }
    }
    report_counts(counts);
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

/// How many render infos each source of [`publish`] gave.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
struct Counts {
    wingsuit: usize,
    wingsuit_guns: usize,
    parachute: usize,
    weapons: usize,
    grapple: usize,
}

/// Whether the truncation of [`publish`] has been reported.
static TRUNCATION_WARNED: AtomicBool = AtomicBool::new(false);

/// The counts [`report_counts`] last logged.
static LAST_COUNTS: Mutex<Option<Counts>> = Mutex::new(None);

/// How many render infos `push` adds to `infos`.
fn counted(infos: &mut Vec<usize>, push: impl FnOnce(&mut Vec<usize>)) -> usize {
    let before = infos.len();
    push(infos);
    infos.len() - before
}

/// Log the counts when they change: an item is equipped, dropped, or streamed in.
fn report_counts(counts: Counts) {
    let mut last = LAST_COUNTS.lock();
    if *last == Some(counts) {
        return;
    }
    *last = Some(counts);
    tracing::info!(
        wingsuit = counts.wingsuit,
        wingsuit_guns = counts.wingsuit_guns,
        parachute = counts.parachute,
        weapons = counts.weapons,
        grapple = counts.grapple,
        "near stipple: the models the player carries changed"
    );
}

/// Push the render info the draws of the model instance at `instance` receive, if there is one.
fn push_instance(infos: &mut Vec<usize>, instance: usize) {
    if instance != 0 {
        infos.push(instance + AnimatedModel::MODEL_INSTANCE_RBI_INFO_OFFSET as usize);
    }
}

/// A worn object's model slots.
fn object_infos(object: &SkeletalAnimatedObject, infos: &mut Vec<usize>) {
    for &instance in &object.m_AnimatedModel.m_ModelInstances {
        push_instance(infos, instance as usize);
    }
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
            push_instance(infos, unsafe { gun.as_ref() }.m_BaseModelInstance as usize);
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
            push_instance(infos, part.m_BaseModelInstance as usize);
        }
    }
}

/// The models of the rigid objects among the grappling hook's children: the device on the
/// forearm, which the hook holds no field for.
///
/// # Safety
///
/// `hook` must be live.
unsafe fn hook_infos(hook: &GrapplingHook, infos: &mut Vec<usize>) {
    for child in unsafe { hook.base.m_Children.as_slice() } {
        let Some(child) = (unsafe { child.px.as_ref() }) else {
            continue;
        };
        // SAFETY: a child is a live game object's `CGameObject` subobject, which a rigid object
        // carries at the physics game object's base offset.
        if !unsafe { child.IsType(RigidObject::TYPE_ID()) } {
            continue;
        }
        let rigid = unsafe {
            &*ptr::from_ref(child)
                .byte_sub(PhysicsGameObject::GAME_OBJECT_BASE_OFFSET as usize)
                .cast::<RigidObject>()
        };
        push_instance(infos, rigid.m_ModelInstance as usize);
    }
}
