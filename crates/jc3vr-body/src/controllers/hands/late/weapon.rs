//! Re-pushing the held gun's model matrix and the placements of its attached particle effects
//! with the same correction the palette edit applies to the hand bones, so the gun, its muzzle
//! effect, and the hand never separate.
//!
//! The engine interpolates an attached effect's cached world placements between the last two ticks
//! at the frame's fraction inside the effect system's render job, on the schedule the gun model's
//! render transform follows. The job for a held gun's fully attached 3D effect therefore has its
//! two cached placements pre-multiplied by the rigid map from the gun's engine-interpolated pose to
//! its drawn pose for the duration of that job, so the effect leaves the drawn muzzle rather than
//! trailing the hand by the late update's correction.
//!
//! The weapon render update runs for every weapon in the world, so it is also where the systems
//! that follow world weapons observe them: each [`ObserveWeapon`] is registered once at install
//! ([`crate::contributions::BodyContributions::weapon_observers`]) and runs before the correction.

use std::{
    ffi::c_void,
    sync::atomic::{AtomicBool, Ordering},
};

use detours_macro::detour;
use glam::Mat4;
use jc3gi::{
    character::character::SafeBoneIndex,
    equipment::{
        attached_effects::{
            AttachedInstance, EffectInstanceData, EffectSystem, RotationMode, TransformType,
            TranslationMode,
        },
        weapon::{WeaponBase, WeaponData, WeaponState},
    },
    game::{GameObject, GameObjectRenderContext},
    types::math::Matrix4,
};
use jc3vr_core::{game_ptr::GamePtr, published::Stamp, render_frame::RenderFrameSlot};
use jc3vr_input::frame::Hand;
use parking_lot::RwLock;
use re_utilities::hook_library::HookLibrary;

use crate::{
    contributions,
    controllers::{
        aim::gun,
        hands::{
            ik,
            late::{
                frame,
                math::{lerp_transform, pose_matrix},
            },
        },
        held::{self, native},
    },
};

pub(super) fn hook_library() -> HookLibrary {
    HookLibrary::new()
        .with_static_binder(&WEAPON_UPDATE_RENDER_BINDER)
        .with_static_binder(&EFFECT_INSTANCE_UPDATE_RENDER_BINDER)
}

/// One observer's look at a world weapon in its render update.
///
/// # Safety
///
/// The weapon is live for the call, on the thread running its render update; an observer retains
/// only a weak reference to it.
pub type ObserveWeapon = unsafe fn(&WeaponBase);

/// One gun mesh's submitted pose, for comparison with its identified current collision body.
#[derive(Debug, Copy, Clone)]
pub struct RenderedGun {
    pub weapon: GamePtr<WeaponBase>,
    pub matrix: Mat4,
    pub fraction: f32,
    pub at: Stamp,
}

pub fn rendered_guns() -> [Option<RenderedGun>; 2] {
    RENDERED_GUNS.get().unwrap_or([None; 2])
}

pub(super) fn begin_frame() {
    RENDERED_GUNS.set([None; 2]);
    EFFECT_CORRECTIONS.write().clear();
    HAS_EFFECT_CORRECTIONS.store(false, Ordering::Release);
}

/// The hand that owns this gun, retaining paired-gun placement through native state changes.
pub fn gun_hand(
    weapon: GamePtr<WeaponBase>,
    state: WeaponState,
    bone: Option<u32>,
    index: usize,
    count: usize,
) -> Option<Hand> {
    let owner = held::holder(weapon);
    attachment_hand(state, bone, owner, index, count)
}

fn attachment_hand(
    state: WeaponState,
    bone: Option<u32>,
    owner: Option<Hand>,
    index: usize,
    count: usize,
) -> Option<Hand> {
    if index >= count {
        return None;
    }
    if !matches!(
        state,
        WeaponState::E_WS_WIELDING | WeaponState::E_WS_DUAL_WIELDING
    ) && owner.is_none()
    {
        return None;
    }
    owner
        .map(|hand| {
            if count > 1 && index % 2 == 1 {
                hand.other()
            } else {
                hand
            }
        })
        .or_else(|| bone.and_then(attach_hand))
}

/// The hand an attach bone belongs to, or `None` for a non-hand bone.
pub fn attach_hand(bone: u32) -> Option<Hand> {
    [
        (SafeBoneIndex::ATTACH_HAND_LEFT as u32, Hand::Left),
        (SafeBoneIndex::ATTACH_HAND_LEFT2 as u32, Hand::Left),
        (SafeBoneIndex::ATTACH_HAND_RIGHT as u32, Hand::Right),
        (SafeBoneIndex::ATTACH_HAND_RIGHT2 as u32, Hand::Right),
    ]
    .into_iter()
    .find(|&(safe, _)| safe == bone)
    .map(|(_, hand)| hand)
}

/// The engine's weapon render update, then the gun's model matrix re-pushed with the hand's
/// correction.
#[detour(address = jc3gi::equipment::weapon::WeaponBase::UpdateRender_ADDRESS)]
fn weapon_update_render(game_object: *mut c_void, context: *const GameObjectRenderContext) {
    WEAPON_UPDATE_RENDER
        .get()
        .unwrap()
        .call(game_object, context);
    unsafe { late_update_weapon(game_object, context) };
}

/// Re-push the model matrix of each gun of `game_object`'s weapon that the local player wields in
/// a hand attach bone, with that hand's correction.
unsafe fn late_update_weapon(game_object: *mut c_void, context: *const GameObjectRenderContext) {
    let (Some(context), Some(game_object)) = (
        unsafe { context.as_ref() },
        GamePtr::<GameObject>::new(game_object.cast()),
    ) else {
        return;
    };
    // SAFETY: the hooked update runs on a weapon's own `CGameObject` subobject.
    let native = unsafe { game_object.downcast_unchecked::<WeaponBase>() };
    let weapon = unsafe { &*native.as_ptr() };
    for observe in
        contributions::get().map_or(&[][..], |contributions| contributions.weapon_observers)
    {
        // SAFETY: this render invocation owns a live native weapon; the observer retains only a
        // weak reference.
        unsafe { observe(weapon) };
    }
    // A finite rack pair's second pistol is drawn apart from the first while neither is claimed.
    if let Some(offset) = held::rack_stack_offset(native)
        && let Some(mut gun) = unsafe { native::gun_ptr(weapon, 1) }
    {
        // SAFETY: the gun is its own object, live with the weapon.
        let gun = unsafe { gun.as_mut() };
        let mut rendered = lerp_transform(
            Mat4::from(gun.m_WorldMatrixT0),
            Mat4::from(gun.m_WorldMatrixT1),
            context.m_Dtf,
        );
        rendered.w_axis += offset.extend(0.0);
        if let Some(instance) = unsafe { gun.m_BaseModelInstance.as_mut() } {
            unsafe { instance.UpdateMatrix(&Matrix4::from(rendered)) };
        }
        return;
    }
    let local = ik::local_character();
    // `m_User` is a `weak_ptr<CCharacter>`; its first word is the character. Checked before the
    // frame lock, since this runs for every weapon in the world.
    let owned = held::holder(native).is_some();
    if local.is_none() || (GamePtr::new(weapon.m_User[0].cast()) != local && !owned) {
        return;
    }
    let Some(frame) = frame::current() else {
        return;
    };
    let state = weapon.m_State;
    let dtf = context.m_Dtf;
    let count = unsafe { gun::guns(weapon) }.count();
    for gun_index in 0..unsafe { native::gun_count(weapon) } {
        let Some(mut gun) = (unsafe { native::gun_ptr(weapon, gun_index) }) else {
            continue;
        };
        // SAFETY: each gun is its own object, not part of the weapon.
        let gun = unsafe { gun.as_mut() };
        let bone = gun
            .m_lBoneAttachementPerWeaponState
            .get(state as usize)
            .copied();
        let Some(hand) = gun_hand(native, state, bone, gun_index, count) else {
            continue;
        };
        let Some(instance) = (unsafe { gun.m_BaseModelInstance.as_mut() }) else {
            continue;
        };
        let matrices = [
            Mat4::from(gun.m_WorldMatrixT0),
            Mat4::from(gun.m_WorldMatrixT1),
        ];
        let delta = frame.hand_delta(hand, dtf);
        let rendered = delta.map_or_else(
            || lerp_transform(matrices[0], matrices[1], dtf),
            |d| pose_matrix(d) * frame::interpolate_in_character(matrices, dtf),
        );
        if delta.is_some() {
            let matrix = Matrix4::from(rendered);
            unsafe { instance.UpdateMatrix(&matrix) };
            frame::count_weapon_update();
            unsafe { record_effect_corrections(gun, rendered, context.m_Dt, dtf) };
        }
        let gun = RenderedGun {
            weapon: native,
            matrix: rendered,
            fraction: dtf,
            at: Stamp::now(),
        };
        RENDERED_GUNS.update([None; 2], |guns| guns[hand.index()] = Some(gun));
    }
}

/// The engine's effect render job, with a held gun's attached effect moved onto the gun's drawn
/// pose for the call.
#[detour(address = jc3gi::equipment::attached_effects::EffectInstanceData::BeginUpdateRenderJob_ADDRESS)]
fn effect_instance_update_render(
    instance: *mut EffectInstanceData,
    system: *mut EffectSystem,
    dt: f32,
    dtf: f32,
) {
    let original = || {
        EFFECT_INSTANCE_UPDATE_RENDER
            .get()
            .unwrap()
            .call(instance, system, dt, dtf)
    };
    let correction = HAS_EFFECT_CORRECTIONS
        .load(Ordering::Acquire)
        .then(|| {
            EFFECT_CORRECTIONS
                .read()
                .iter()
                .rev()
                .find(|c| {
                    c.instance == instance as usize
                        && c.dt.to_bits() == dt.to_bits()
                        && c.dtf.to_bits() == dtf.to_bits()
                })
                .map(|c| c.correction)
        })
        .flatten();
    let (Some(correction), Some(data)) = (correction, unsafe { instance.as_mut() }) else {
        original();
        return;
    };
    let previous = data.m_TransformT0;
    let current = data.m_TransformT1;
    data.m_TransformT0 = Matrix4::from(correction * Mat4::from(previous));
    data.m_TransformT1 = Matrix4::from(correction * Mat4::from(current));
    let _restore = RestoreEffectTransforms {
        instance,
        previous,
        current,
    };
    original();
}

/// The rigid correction that takes the placements of an attached effect riding a gun from the
/// gun's engine-interpolated pose to its drawn pose, for the effect's cached placements at the
/// frame fraction `dtf`.
///
/// `rendered` is the gun's drawn matrix; `gun_t1` is the gun's latest cached world matrix. The
/// effect's placement in the gun frame is `gun_t1.inverse() * effect_t1`, its drawn placement is
/// that carried by `rendered`, and its engine placement is the interpolation of its cached
/// placements.
fn effect_correction(
    rendered: Mat4,
    gun_t1: Mat4,
    effect_t0: Mat4,
    effect_t1: Mat4,
    dtf: f32,
) -> Option<Mat4> {
    let gun_inverse = gun_t1.inverse();
    let engine = effect_placement(effect_t0, effect_t1, dtf);
    let engine_inverse = engine.inverse();
    if !(gun_t1.determinant().abs() > f32::EPSILON
        && engine.determinant().abs() > f32::EPSILON
        && gun_inverse.is_finite()
        && engine_inverse.is_finite())
    {
        return None;
    }
    let correction = rendered * gun_inverse * effect_t1 * engine_inverse;
    correction.is_finite().then_some(correction)
}

/// The placement the effect render job interpolates from two cached world placements at the frame
/// fraction `dtf` (`CMatrix4f::Lerp`): the translation lerps linearly and the rotation takes the
/// shortest component-wise quaternion interpolation, normalized, rather than the slerp
/// [`lerp_transform`] uses for a transform's own interpolation.
fn effect_placement(t0: Mat4, t1: Mat4, dtf: f32) -> Mat4 {
    if dtf <= 0.0 {
        return t0;
    }
    if dtf >= 1.0 {
        return t1;
    }
    let (_, r0, p0) = t0.to_scale_rotation_translation();
    let (_, r1, p1) = t1.to_scale_rotation_translation();
    let r1 = if r0.dot(r1) < 0.0 { -r1 } else { r1 };
    let rotation = (r0 * (1.0 - dtf) + r1 * dtf).normalize();
    Mat4::from_rotation_translation(rotation, p0.lerp(p1, dtf))
}

/// Record the corrections for the effects of a held gun that is drawn with a hand correction.
///
/// # Safety
///
/// `gun` must be live, called from its render update before the frame's effect render job runs.
unsafe fn record_effect_corrections(gun: &WeaponData, rendered: Mat4, dt: f32, dtf: f32) {
    let gun_t1 = Mat4::from(gun.m_WorldMatrixT1);
    if !gun_t1.is_finite() {
        return;
    }
    let mut corrections = Vec::new();
    let mut attached = gun.m_AttachedEffects.m_PlayingInstances;
    let mut visited = 0usize;
    while !attached.is_null() && visited < MAX_ATTACHED_INSTANCES {
        visited += 1;
        // SAFETY: the container owns every playing instance until the next update removes it, and
        // the simulation is between updates during the render phase.
        let instance = unsafe { &*attached };
        attached = instance.m_NextPlaying;
        if !follows_attachment(instance)
            || !matches!(
                instance.m_TransformInfo.m_Type,
                TransformType::ETransformType_Transform3D
            )
        {
            continue;
        }
        // SAFETY: the attached instance owns the effect instance data while it is playing.
        let Some(data) = (unsafe { instance.m_EffectInstance.as_ref() }) else {
            continue;
        };
        if let Some(correction) = effect_correction(
            rendered,
            gun_t1,
            Mat4::from(data.m_TransformT0),
            Mat4::from(data.m_TransformT1),
            dtf,
        ) {
            corrections.push(EffectCorrection {
                instance: data as *const EffectInstanceData as usize,
                correction,
                dt,
                dtf,
            });
        }
    }
    if corrections.is_empty() {
        return;
    }
    EFFECT_CORRECTIONS.write().extend(corrections);
    HAS_EFFECT_CORRECTIONS.store(true, Ordering::Release);
}

/// Whether an attached instance follows its attachment in both position and rotation, so a rigid
/// correction applied to its placements moves it with the attachment.
fn follows_attachment(instance: &AttachedInstance) -> bool {
    matches!(
        instance.m_RotationMode,
        RotationMode::ERotationMode_ATTACHED | RotationMode::ERotationMode_ATTACHED_RANDOM_ROLL
    ) && instance.m_TranslationMode == TranslationMode::ETranslationMode_ATTACHED
}

/// The most playing attached instances walked on one gun's render update.
const MAX_ATTACHED_INSTANCES: usize = 64;

/// One playing attached effect placed on the drawn gun for the frame's effect render job.
#[derive(Debug, Copy, Clone)]
struct EffectCorrection {
    /// The address of the effect's instance data, an identity only: the job compares its own.
    instance: usize,
    correction: Mat4,
    dt: f32,
    dtf: f32,
}

/// Puts the engine's cached placements back when the effect render job returns.
struct RestoreEffectTransforms {
    instance: *mut EffectInstanceData,
    previous: Matrix4,
    current: Matrix4,
}

impl Drop for RestoreEffectTransforms {
    fn drop(&mut self) {
        if let Some(data) = unsafe { self.instance.as_mut() } {
            data.m_TransformT0 = self.previous;
            data.m_TransformT1 = self.current;
        }
    }
}

/// The guns as the frame's render update placed them, per frame so the draw task's readouts read
/// the frame they draw (see [`jc3vr_core::render_frame`]).
static RENDERED_GUNS: RenderFrameSlot<[Option<RenderedGun>; 2]> = RenderFrameSlot::new();
static EFFECT_CORRECTIONS: RwLock<Vec<EffectCorrection>> = RwLock::new(Vec::new());
static HAS_EFFECT_CORRECTIONS: AtomicBool = AtomicBool::new(false);

#[cfg(test)]
mod tests {
    use glam::{Quat, Vec3};

    use super::*;

    #[test]
    fn held_vehicle_weapons_keep_both_hands_without_selecting_a_native_slot() {
        let holster = Some(SafeBoneIndex::LEFT_HOLSTER as u32);
        for holder in Hand::BOTH {
            assert_eq!(
                attachment_hand(WeaponState::E_WS_HOLSTERED, holster, Some(holder), 0, 1),
                Some(holder)
            );
            assert_eq!(
                attachment_hand(WeaponState::E_WS_HOLSTERED, holster, Some(holder), 1, 2),
                Some(holder.other())
            );
        }
        assert_eq!(
            attachment_hand(WeaponState::E_WS_HOLSTERED, holster, None, 0, 1),
            None
        );
        assert_eq!(
            attachment_hand(
                WeaponState::E_WS_WIELDING,
                Some(SafeBoneIndex::ATTACH_HAND_RIGHT as u32),
                None,
                0,
                1
            ),
            Some(Hand::Right)
        );
    }

    #[test]
    fn hidden_pistol_meshes_cannot_replace_a_hands_rendered_gun() {
        for holder in Hand::BOTH {
            let mut rendered = [None; 2];
            for index in 0..2 {
                if let Some(hand) = attachment_hand(
                    WeaponState::E_WS_WIELDING,
                    Some(SafeBoneIndex::ATTACH_HAND_LEFT as u32),
                    Some(holder),
                    index,
                    1,
                ) {
                    rendered[hand.index()] = Some(index);
                }
            }
            assert_eq!(rendered[holder.index()], Some(0));
            assert_eq!(rendered[holder.other().index()], None);
            assert_eq!(
                attachment_hand(
                    WeaponState::E_WS_WIELDING,
                    Some(SafeBoneIndex::ATTACH_HAND_LEFT as u32),
                    None,
                    1,
                    1,
                ),
                None
            );
            assert_eq!(
                attachment_hand(WeaponState::E_WS_WIELDING, None, Some(holder), 0, 0),
                None
            );
        }
    }

    #[test]
    fn attach_bones_map_to_hands() {
        assert_eq!(
            attach_hand(SafeBoneIndex::ATTACH_HAND_RIGHT2 as u32),
            Some(Hand::Right)
        );
        assert_eq!(
            attach_hand(SafeBoneIndex::ATTACH_HAND_LEFT as u32),
            Some(Hand::Left)
        );
        assert_eq!(attach_hand(SafeBoneIndex::HEAD as u32), None);
    }

    #[test]
    fn a_held_guns_effect_correction_puts_it_on_the_drawn_gun() {
        let gun_t0 =
            Mat4::from_rotation_translation(Quat::from_rotation_y(0.2), Vec3::new(1.0, 2.0, 3.0));
        let gun_t1 =
            Mat4::from_rotation_translation(Quat::from_rotation_y(0.45), Vec3::new(1.1, 2.0, 2.7));
        let local =
            Mat4::from_rotation_translation(Quat::from_rotation_x(0.3), Vec3::new(0.0, 0.05, -0.6));
        let correction = Mat4::from_rotation_translation(
            Quat::from_rotation_z(-0.12),
            Vec3::new(0.02, -0.01, 0.015),
        );
        let dtf = 0.35;
        let rendered = correction * lerp_transform(gun_t0, gun_t1, dtf);
        let effect_t0 = gun_t0 * local;
        let effect_t1 = gun_t1 * local;
        let ratio = effect_correction(rendered, gun_t1, effect_t0, effect_t1, dtf).unwrap();
        let corrected = ratio * effect_placement(effect_t0, effect_t1, dtf);
        assert_matrix_close(corrected, rendered * local);
    }

    #[test]
    fn a_new_effects_correction_starts_from_its_spawn_placement() {
        let gun_t0 =
            Mat4::from_rotation_translation(Quat::from_rotation_y(-0.3), Vec3::new(0.0, 1.0, 0.0));
        let gun_t1 = Mat4::from_rotation_translation(
            Quat::from_rotation_y(-0.1),
            Vec3::new(0.05, 1.0, -0.1),
        );
        let local =
            Mat4::from_rotation_translation(Quat::from_rotation_y(0.4), Vec3::new(0.0, 0.04, -0.7));
        let correction = Mat4::from_rotation_translation(
            Quat::from_rotation_x(0.15),
            Vec3::new(-0.015, 0.01, 0.02),
        );
        let dtf = 0.6;
        let rendered = correction * lerp_transform(gun_t0, gun_t1, dtf);
        let spawned = gun_t1 * local;
        let ratio = effect_correction(rendered, gun_t1, spawned, spawned, dtf).unwrap();
        assert_matrix_close(ratio * spawned, rendered * local);
    }

    #[test]
    fn a_still_gun_needs_no_effect_correction() {
        let gun =
            Mat4::from_rotation_translation(Quat::from_rotation_y(0.4), Vec3::new(1.0, 2.0, 3.0));
        let local =
            Mat4::from_rotation_translation(Quat::from_rotation_x(0.3), Vec3::new(0.0, 0.05, -0.6));
        let effect = gun * local;
        let ratio = effect_correction(gun, gun, effect, effect, 0.35).unwrap();
        assert_matrix_close(ratio, Mat4::IDENTITY);
    }

    #[test]
    fn a_degenerate_effect_placement_is_not_corrected() {
        let gun = Mat4::IDENTITY;
        assert!(effect_correction(gun, gun, Mat4::ZERO, Mat4::ZERO, 0.5).is_none());
    }

    fn assert_matrix_close(actual: Mat4, expected: Mat4) {
        let actual = actual.to_cols_array();
        let expected = expected.to_cols_array();
        let error = actual
            .iter()
            .zip(expected)
            .map(|(a, e)| (a - e).abs())
            .fold(0.0_f32, f32::max);
        assert!(
            error < 1e-4,
            "matrix differs by {error}: {actual:?} vs {expected:?}"
        );
    }
}
