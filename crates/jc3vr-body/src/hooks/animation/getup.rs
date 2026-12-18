//! The recovery from a ragdoll, made instant for the local player while the head is decoupled.
//!
//! A ragdoll that has settled matches its pose (`S_GETUP_POSEMATCHING`), blends back into the
//! animation (`S_GETUP_BLENDIN`), and plays the get-up (`S_GETUP`), a clip that stands Rico up out
//! of the pose the ragdoll fell in, which can be face down and facing away from the player. The view
//! would rise with his head through all of it, and the body would turn under the view at its end.
//!
//! The blend-in's state task hands the ragdoll back to the animation and places the root, upright
//! on the surface under the hips, over the blend's duration
//! ([`NGetUpFromRagdoll_Update`](jc3gi::animation::ragdoll::NGetUpFromRagdoll_Update)). The recovery
//! gives the task's update the whole blend at once, with the root's destination turned to face
//! where the body is steered ([`headpose::body_yaw_target`]), so that one update drops the
//! ragdoll's weight to zero and stands the root at its destination, facing the player. The machine
//! then moves from the blend-in to `S_IDLE` at the local controller's next pose evaluation, before
//! the get-up clip's pose is evaluated, and the held view cuts to the root
//! ([`take_recovery`], read by the view anchor) rather than following the head up as the idle's pose
//! rises under it. The ragdoll and its pose matching still play, with the view on the ragdoll's
//! head.

use std::sync::{
    LazyLock,
    atomic::{AtomicBool, Ordering},
};

use body_rig::math::angle::{heading, wrap, yaw_of};
use detours_macro::detour;
use glam::{Mat4, Quat, Vec3};
use jc3gi::{
    animation::ragdoll::{GetUpFromRagdollInstanceProperties, GetUpFromRagdollProperties},
    character::character::Character,
    state::StateContext,
    types::math::Matrix4,
};
use jc3vr_core::{hash::hashlittle, published::Counter};
use jc3vr_view::headpose;
use parking_lot::Mutex;
use re_utilities::hook_library::HookLibrary;

use crate::{
    controllers::{locomotion::config::LOCOMOTION_CONFIG, telemetry::report},
    hooks::{animation::leave_for_idle, input::locomotion::head_decoupled},
};

/// How often Rico has recovered from a ragdoll at once. Read by the body's debug readout.
pub static GET_UPS_SKIPPED: Counter = Counter::new();

pub(super) fn hook_library() -> HookLibrary {
    HookLibrary::new().with_static_binder(&UPDATE_GETUP_BINDER)
}

/// Move the body machine from the completed blend-in to the idle.
///
/// # Safety
///
/// `character` must be the live local player on the thread running its controller update, before
/// pose evaluation.
pub(super) unsafe fn skip_before_evaluation(character: &Character) {
    let Some(blend) = COMPLETED
        .lock()
        .take_if(|blend| blend.owner == owner_of(character))
    else {
        return;
    };
    // SAFETY: forwarded from the caller.
    let Some(moved) = (unsafe { leave_for_idle(character, *BLEND_IN) }) else {
        return;
    };
    if moved {
        GET_UPS_SKIPPED.bump();
        RECOVERED.store(true, Ordering::Release);
        report(
            "getup",
            None,
            "recovered from the ragdoll at once into the idle",
            || {
                Some(format!(
                    "from=S_GETUP_BLENDIN to=S_IDLE turned_deg={} health={} speed_mps={:.1}",
                    blend.turned.map_or("none".to_owned(), |turn| format!(
                        "{:.1}",
                        turn.to_degrees()
                    )),
                    // SAFETY: the local character, live on the thread running its update.
                    unsafe { character.GetHealth() },
                    Vec3::from(character.m_MeasuredWorldVelocity).length(),
                ))
            },
        );
    } else if !MISSING_IDLE_REPORTED.swap(true, Ordering::Relaxed) {
        tracing::warn!(target: "controllers", "getup: the body machine has no standing idle");
    }
}

/// Whether Rico recovered from a ragdoll at once since the last call. The view anchor takes it to
/// cut the held view to the root.
pub(crate) fn take_recovery() -> bool {
    RECOVERED.swap(false, Ordering::AcqRel)
}

#[detour(address = jc3gi::animation::ragdoll::NGetUpFromRagdoll_Update_ADDRESS)]
fn update_getup(
    context: *mut StateContext,
    properties: *const GetUpFromRagdollProperties,
    instance: *mut GetUpFromRagdollInstanceProperties,
) {
    // SAFETY: the task's own context, properties, and instance, live in the serial pass.
    let completed = unsafe { complete_blend_in(context, properties, instance) };
    UPDATE_GETUP
        .get()
        .unwrap()
        .call(context, properties, instance);
    if completed.is_some() {
        *COMPLETED.lock() = completed;
    }
}

/// A blend-in the recovery ran to its end, for the pose evaluation that leaves it.
#[derive(Debug, Copy, Clone)]
struct Completed {
    /// The character whose blend it was.
    owner: usize,
    /// How far the destination was turned from the facing the ragdoll's pose matched, radians, or
    /// `None` when the body has no steered heading and it kept that facing.
    turned: Option<f32>,
}

/// Give the local player's blend-in its whole blend in this update, facing its destination where
/// the body is steered. `None` when the update is not a blend-in of the local player's, or the
/// recovery does not apply.
///
/// # Safety
///
/// The arguments are the `NGetUpFromRagdoll` task's own, live on the thread running the serial
/// pre-physics pass.
unsafe fn complete_blend_in(
    context: *mut StateContext,
    properties: *const GetUpFromRagdollProperties,
    instance: *mut GetUpFromRagdollInstanceProperties,
) -> Option<Completed> {
    let (context, properties, instance) =
        unsafe { (context.as_ref()?, properties.as_ref()?, instance.as_mut()?) };
    if !properties.m_IsBlendIn
        || properties.m_BlendDuration.is_nan()
        || properties.m_BlendDuration <= 0.0
    {
        return None;
    }
    let character = unsafe { Character::GetLocalPlayerCharacter().as_ref() }?;
    let user = std::ptr::from_ref(character)
        .cast::<u8>()
        .wrapping_add(Character::GAME_OBJECT_BASE_OFFSET as usize);
    if !std::ptr::eq(context.m_User.cast::<u8>(), user)
        || !LOCOMOTION_CONFIG.query(|config| config.skips.getup)
        || !head_decoupled(character)
    {
        return None;
    }
    instance.m_BlendTime = properties.m_BlendDuration;
    let turned = headpose::body_yaw_target()
        .and_then(yaw_of)
        .and_then(|yaw| face(&mut instance.m_DestinationTransform, yaw));
    Some(Completed {
        owner: owner_of(character),
        turned,
    })
}

/// Stand `destination` upright facing the heading `yaw`, where it stands. Returns how far its
/// heading turned, radians, or `None` for a destination that is not a finite transform.
fn face(destination: &mut Matrix4, yaw: f32) -> Option<f32> {
    let matrix = Mat4::from(*destination);
    if !matrix.is_finite() {
        return None;
    }
    let (_, rotation, translation) = matrix.to_scale_rotation_translation();
    let from = heading(rotation);
    *destination = Mat4::from_rotation_translation(Quat::from_rotation_y(yaw), translation).into();
    Some(wrap(yaw - from))
}

fn owner_of(character: &Character) -> usize {
    std::ptr::from_ref(character) as usize
}

/// The completed blend-in, from the task's update to the pose evaluation that leaves it.
static COMPLETED: Mutex<Option<Completed>> = Mutex::new(None);
static RECOVERED: AtomicBool = AtomicBool::new(false);
static MISSING_IDLE_REPORTED: AtomicBool = AtomicBool::new(false);

/// The blend-in, by name hash.
static BLEND_IN: LazyLock<u32> = LazyLock::new(|| hashlittle(b"S_GETUP_BLENDIN"));

#[cfg(test)]
mod tests {
    use super::*;

    fn upright(yaw: f32, at: Vec3) -> Matrix4 {
        Mat4::from_rotation_translation(Quat::from_rotation_y(yaw), at).into()
    }

    #[test]
    fn the_destination_turns_to_the_heading_where_it_stands() {
        let at = Vec3::new(3.0, 1.0, -2.0);
        let mut destination = upright(0.5, at);
        let turned = face(&mut destination, -1.0).expect("a finite transform");
        assert!((turned + 1.5).abs() < 1e-5, "{turned}");
        let (_, rotation, translation) = Mat4::from(destination).to_scale_rotation_translation();
        assert!(translation.abs_diff_eq(at, 1e-6));
        assert!((heading(rotation) + 1.0).abs() < 1e-5);
    }

    #[test]
    fn a_tilted_destination_stands_upright() {
        let tilt = Quat::from_rotation_x(0.3) * Quat::from_rotation_y(2.0);
        let mut destination: Matrix4 =
            Mat4::from_rotation_translation(tilt, Vec3::new(0.0, 2.0, 0.0)).into();
        face(&mut destination, 0.25).expect("a finite transform");
        let up = Mat4::from(destination).y_axis.truncate();
        assert!(up.abs_diff_eq(Vec3::Y, 1e-5), "{up}");
    }

    #[test]
    fn the_turn_takes_the_short_way() {
        let mut destination = upright(3.0, Vec3::ZERO);
        let turned = face(&mut destination, -3.0).expect("a finite transform");
        assert!(turned.abs() < std::f32::consts::PI, "{turned}");
    }

    #[test]
    fn a_broken_destination_is_left_alone() {
        let mut destination = Matrix4 {
            data: [f32::NAN; 16],
        };
        assert!(face(&mut destination, 0.0).is_none());
        assert!(destination.data[0].is_nan());
    }

    #[test]
    fn the_name_hashes_to_the_id_the_graph_decodes_to() {
        // The id the animation graph tool prints for the state.
        assert_eq!(*BLEND_IN, 0xadce_0320);
    }
}
