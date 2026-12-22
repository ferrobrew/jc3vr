//! The model instances the local player carries, for the render side's ownership test: the
//! wingsuit and parachute objects' models, the boost wingsuit's guns, the guns and model parts of
//! every weapon the player carries, and the grappling hook's device on the forearm. Their render
//! infos join the player's own model slots in [`player_draw`], where the near-eye stipple reads them.
//!
//! The inventory's slots hold only some of the player's weapons. The mod keeps every other one, the
//! docked ones and those armed in a hand, beyond the slots, and the weapon handling hands those over
//! through the held-item seam ([`held::each_kept_weapon`]), with how far the stipple is held back on
//! a gun that is being aimed ([`held::aimed_solidity`]).

use std::{
    collections::BTreeSet,
    ffi::{CStr, c_char},
    ptr,
    sync::atomic::{AtomicBool, Ordering},
};

use jc3gi::{
    character::character::{AnimatedModel, Character},
    equipment::{
        grappling_hook::GrapplingHook,
        weapon::{ModelAttachementWeaponComponent, WeaponBase},
    },
    graphics_engine::model_instance::{ModelInstance, ModelInstanceFlags},
    physics::{PhysicsGameObject, RigidObject},
    skeletal_animated_object::SkeletalAnimatedObject,
};
use jc3vr_view::hooks::graphics_engine::player_draw::{self, CarriedModel, CarriedSource};
use parking_lot::Mutex;

use crate::controllers::{
    held::{self, native},
    physics::grapple_hook,
};

/// Publish the model instances `character` carries.
///
/// # Safety
///
/// `character` must be the live local character, read on the game thread.
pub(crate) unsafe fn publish(character: &Character) {
    let inventory = &character.m_Inventory;
    let mut models = Models::default();
    // SAFETY: per the contract; each pointer is checked for null before it is read, and the
    // wingsuit and parachute objects, the wingsuit's guns, the weapons, and the hook's children are
    // held alive by the strong references they are reached through.
    unsafe {
        if let Some(wingsuit) = inventory.m_Wingsuit.px.as_ref() {
            models.object(CarriedSource::Wingsuit, &wingsuit.base);
            for gun in wingsuit
                .m_Weapons
                .as_slice()
                .iter()
                .filter_map(|slot| slot.px.as_ref())
            {
                models.weapon(CarriedSource::WingsuitGun, gun);
            }
        }
        if let Some(parachute) = inventory.m_Parachute.px.as_ref() {
            models.object(CarriedSource::Parachute, &parachute.base);
        }
        for weapon in inventory
            .m_Weapons
            .iter()
            .filter_map(|slot| slot.px.as_ref())
        {
            models.weapon(CarriedSource::SlotWeapon, weapon);
        }
        held::each_kept_weapon(&mut |weapon| models.weapon(CarriedSource::KeptWeapon, weapon));
        if let Some(hook) = grapple_hook::of(character) {
            models.hook(hook);
        }
    }
    let models = models.0;
    // SAFETY: the instances were read from the live objects above.
    unsafe { report_blocks(&models) };
    report_counts(Counts::of(&models));
    let kept = player_draw::publish_player_carried(&models);
    if kept < models.len() && !TRUNCATION_WARNED.swap(true, Ordering::Relaxed) {
        tracing::warn!(
            kept,
            carried = models.len(),
            "near stipple: the player carries more models than the render side tracks; the rest \
             are drawn without the stipple"
        );
    }
}

/// How many models each source of [`publish`] gave.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
struct Counts {
    wingsuit: usize,
    wingsuit_guns: usize,
    parachute: usize,
    slot_weapons: usize,
    kept_weapons: usize,
    grapple: usize,
}

impl Counts {
    fn of(models: &[CarriedModel]) -> Self {
        let count = |source| models.iter().filter(|model| model.source == source).count();
        Self {
            wingsuit: count(CarriedSource::Wingsuit),
            wingsuit_guns: count(CarriedSource::WingsuitGun),
            parachute: count(CarriedSource::Parachute),
            slot_weapons: count(CarriedSource::SlotWeapon),
            kept_weapons: count(CarriedSource::KeptWeapon),
            grapple: count(CarriedSource::GrappleDevice),
        }
    }
}

/// Whether the truncation of [`publish`] has been reported.
static TRUNCATION_WARNED: AtomicBool = AtomicBool::new(false);

/// The counts [`report_counts`] last logged.
static LAST_COUNTS: Mutex<Option<Counts>> = Mutex::new(None);

/// The models [`report_blocks`] has logged, by source label and name hash.
static REPORTED_BLOCKS: Mutex<BTreeSet<(&'static str, u32)>> = Mutex::new(BTreeSet::new());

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
        slot_weapons = counts.slot_weapons,
        kept_weapons = counts.kept_weapons,
        grapple = counts.grapple,
        "near stipple: the models the player carries changed"
    );
}

/// Log the render-block types each model is drawn through, once per model: the stipple opens only
/// around the block types the render crate hooks, so a model with another is not wholly covered.
///
/// # Safety
///
/// Each model's instance must be live.
unsafe fn report_blocks(models: &[CarriedModel]) {
    for model in models {
        if !REPORTED_BLOCKS
            .lock()
            .insert((model.source.label(), model.model))
        {
            continue;
        }
        let blocks = unsafe { block_types(instance_of(model.info)) };
        tracing::info!(
            source = model.source.label(),
            model = format_args!("{:#010x}", model.model),
            blocks = blocks.into_iter().collect::<Vec<_>>().join(", "),
            "near stipple: the player carries a model"
        );
    }
}

/// The names of the render-block types in every LOD of `instance`'s model.
///
/// # Safety
///
/// `instance` must be null or live.
unsafe fn block_types(instance: *const ModelInstance) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    // SAFETY: the caller's contract; the instance holds its model alive, the model its blocks, and a
    // block type lives for the process.
    unsafe {
        let Some(model) = instance
            .as_ref()
            .and_then(|instance| instance.m_spModel.px.as_ref())
        else {
            return names;
        };
        for lod in 0..model.CountLods() {
            let mut blocks = ptr::null_mut();
            let count = model.GetRenderBlocks(lod as i32, &mut blocks) as usize;
            if blocks.is_null() {
                continue;
            }
            for index in 0..count {
                let Some(kind) = blocks
                    .add(index)
                    .read()
                    .as_mut()
                    .and_then(|block| block.GetType().as_ref())
                else {
                    continue;
                };
                let name = kind.GetTypeName();
                if !name.is_null() {
                    let name = CStr::from_ptr(name.cast::<c_char>());
                    names.insert(name.to_string_lossy().into_owned());
                }
            }
        }
    }
    names
}

/// The render info the draws of the model instance at `instance` receive.
fn info_of(instance: *const ModelInstance) -> usize {
    instance as usize + AnimatedModel::MODEL_INSTANCE_RBI_INFO_OFFSET as usize
}

/// The model instance whose draws receive `info`.
fn instance_of(info: usize) -> *const ModelInstance {
    (info - AnimatedModel::MODEL_INSTANCE_RBI_INFO_OFFSET as usize) as *const ModelInstance
}

/// The models gathered so far, each instance once.
#[derive(Default)]
struct Models(Vec<CarriedModel>);

impl Models {
    /// Add the model instance at `instance`, if there is one.
    ///
    /// # Safety
    ///
    /// `instance` must be null or live.
    unsafe fn instance(
        &mut self,
        source: CarriedSource,
        instance: *const ModelInstance,
        solid: f32,
    ) {
        // SAFETY: the caller's contract; the instance holds its model alive.
        let Some(live) = (unsafe { instance.as_ref() }) else {
            return;
        };
        let info = info_of(instance);
        if self.0.iter().any(|model| model.info == info) {
            return;
        }
        self.0.push(CarriedModel {
            info,
            source,
            model: unsafe { live.m_spModel.px.as_ref() }.map_or(0, |model| model.m_Id.m_Hash),
            shown: live.m_Flags.contains(ModelInstanceFlags::VISIBLE),
            solid,
        });
    }

    /// A worn object's model slots.
    ///
    /// # Safety
    ///
    /// `object` must be live.
    unsafe fn object(&mut self, source: CarriedSource, object: &SkeletalAnimatedObject) {
        for &instance in &object.m_AnimatedModel.m_ModelInstances {
            unsafe { self.instance(source, instance as *const ModelInstance, 0.0) };
        }
    }

    /// A weapon's guns and model parts, as solid as the weapon handling has it aimed.
    ///
    /// # Safety
    ///
    /// `weapon` must be live.
    unsafe fn weapon(&mut self, source: CarriedSource, weapon: &WeaponBase) {
        let solid = held::aimed_solidity(ptr::from_ref(weapon) as usize);
        for index in 0..unsafe { native::gun_count(weapon) } {
            if let Some(gun) = unsafe { native::gun_ptr(weapon, index) } {
                // SAFETY: each gun is its own object, live with the weapon.
                unsafe { self.instance(source, gun.as_ref().m_BaseModelInstance, solid) };
            }
        }
        for component in unsafe { weapon.m_WeaponComponents.as_slice() } {
            let Some(component) = (unsafe { component.px.as_mut() }) else {
                continue;
            };
            // SAFETY: the component belongs to the live weapon; the test also takes the barrel recoil
            // and spin parts, which derive from the model part.
            if unsafe { component.IsType(ModelAttachementWeaponComponent::TYPE_ID()) } {
                let part =
                    unsafe { &*(component as *mut _ as *const ModelAttachementWeaponComponent) };
                unsafe { self.instance(source, part.m_BaseModelInstance, solid) };
            }
        }
    }

    /// The models of the rigid objects among the grappling hook's children: the device on the
    /// forearm, which the hook holds no field for.
    ///
    /// # Safety
    ///
    /// `hook` must be live.
    unsafe fn hook(&mut self, hook: &GrapplingHook) {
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
            unsafe { self.instance(CarriedSource::GrappleDevice, rigid.m_ModelInstance, 0.0) };
        }
    }
}
