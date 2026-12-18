//! The wingsuit's opening kept from diving below the fall, for the local player while the head is
//! decoupled.
//!
//! On entering an opening, the wingsuit's movement task picks the direction the opening turns the
//! flight onto from the camera's input matrix
//! ([`WingsuitActionParams::m_TargetVelocityDir`](jc3gi::character::wingsuit_action_params::WingsuitActionParams::m_TargetVelocityDir)),
//! and through the opening's alignment segments the air physics turns the velocity, keeping its
//! speed, and Rico's body toward it. Behind a gamepad the camera trails Rico nearly level. In the
//! headset it is the player's own view, which looks down at the ground as the player jumps off a
//! ledge, so the opening would turn the fall's speed into a dive at the ground as steep as the
//! look, and an opening from a small jump would crash a second later.
//!
//! A post-call detour on the task's entry ([`NStateTask_MovementWingSuitTask::OnEnter`]) raises a
//! target that points further down than the fall's own direction (its recorded
//! [`m_InitialVelocityDir`](jc3gi::character::wingsuit_action_params::WingsuitActionParams::m_InitialVelocityDir))
//! to the fall's pitch, less the input tuning's `wingsuit_opening.max_dive_below_fall_deg`,
//! keeping its heading ([`kept_from_diving`]). The opening still turns the flight toward where the
//! player looks, and a camera looking less steeply down than the fall is the game's as it is.
//! The switch is the locomotion skips' `wingsuit_opening_dive`.
//!
//! [`NStateTask_MovementWingSuitTask::OnEnter`]: jc3gi::input::parachute::NStateTask_MovementWingSuitTask::OnEnter

use std::ffi::c_void;

use detours_macro::detour;
use glam::Vec3;
use jc3gi::{character::character::Character, state::StateContext, types::math::Vector3};
use jc3vr_core::published::Counter;
use re_utilities::hook_library::HookLibrary;

use crate::{
    controllers::locomotion::config::LOCOMOTION_CONFIG,
    hooks::input::{locomotion::head_decoupled, tuning::INPUT_HOOKS},
};

pub fn hook_library() -> HookLibrary {
    HookLibrary::new().with_static_binder(&WINGSUIT_TASK_ENTER_BINDER)
}

/// How many openings were kept from diving below the fall. Read by the Air feature's readout.
pub static OPENINGS_LEVELLED: Counter = Counter::new();

/// The direction an opening turns the flight onto, `target`, kept from pointing further down than
/// the fall's own direction `fall` by more than `max_below` radians: its pitch raised to that
/// floor where it is lower, its heading kept. The fall's own pitch counts as level when it rises,
/// as the game never aims an opening upward. `None` where the target already keeps to the floor,
/// or where a direction is not finite. A target that points straight down takes the fall's
/// heading, and with no heading in either it is left alone.
pub(crate) fn kept_from_diving(fall: Vec3, target: Vec3, max_below: f32) -> Option<Vec3> {
    if !fall.is_finite() || !target.is_finite() || !max_below.is_finite() {
        return None;
    }
    let pitch = |direction: Vec3| {
        let length = direction.length();
        (length > f32::EPSILON).then(|| (direction.y / length).clamp(-1.0, 1.0).asin())
    };
    let target_pitch = pitch(target)?;
    let fall_pitch = pitch(fall).unwrap_or(0.0).min(0.0);
    let floor = fall_pitch - max_below.max(0.0);
    if target_pitch >= floor {
        return None;
    }
    let flat = |direction: Vec3| Vec3::new(direction.x, 0.0, direction.z).try_normalize();
    let heading = flat(target).or_else(|| flat(fall))?;
    Some(heading * floor.cos() + Vec3::Y * floor.sin())
}

#[detour(address = jc3gi::input::parachute::NStateTask_MovementWingSuitTask::OnEnter_ADDRESS)]
fn wingsuit_task_enter(context: *mut StateContext, properties: *mut c_void, instance: *mut c_void) {
    WINGSUIT_TASK_ENTER
        .get()
        .unwrap()
        .call(context, properties, instance);
    // SAFETY: the task's own context, live for the call, on the thread running the state machine.
    unsafe { keep_opening_from_diving(context) };
}

/// Raise the local player's opening target to the fall's pitch, where the switch is on and the head
/// is decoupled.
///
/// # Safety
///
/// `context` is the wingsuit task's context, live on the thread running the state machine.
unsafe fn keep_opening_from_diving(context: *mut StateContext) {
    let Some(context) = (unsafe { context.as_ref() }) else {
        return;
    };
    // SAFETY: the local player, if any, is live on the thread running its state machines.
    let Some(character) = (unsafe { Character::GetLocalPlayerCharacter().as_mut() }) else {
        return;
    };
    let user = std::ptr::from_ref(character)
        .cast::<u8>()
        .wrapping_add(Character::GAME_OBJECT_BASE_OFFSET as usize);
    if !std::ptr::eq(context.m_User.cast::<u8>(), user)
        || !LOCOMOTION_CONFIG.query(|config| config.skips.wingsuit_opening_dive)
        || !head_decoupled(character)
    {
        return;
    }
    let max_below = INPUT_HOOKS
        .get()
        .wingsuit_opening
        .max_dive_below_fall_deg
        .to_radians();
    let params = &mut character.m_WingsuitActionParams;
    let fall = Vec3::from(params.m_InitialVelocityDir);
    let target = Vec3::from(params.m_TargetVelocityDir);
    let Some(kept) = kept_from_diving(fall, target, max_below) else {
        return;
    };
    params.m_TargetVelocityDir = Vector3::from(kept);
    OPENINGS_LEVELLED.bump();
    let degrees = |direction: Vec3| direction.y.clamp(-1.0, 1.0).asin().to_degrees();
    tracing::info!(
        target: "controllers",
        fall_pitch_deg = degrees(fall),
        camera_pitch_deg = degrees(target),
        kept_pitch_deg = degrees(kept),
        "wingsuit: the opening keeps to the fall's pitch rather than diving where the view looks"
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn direction(heading_deg: f32, pitch_deg: f32) -> Vec3 {
        let (heading, pitch) = (heading_deg.to_radians(), pitch_deg.to_radians());
        Vec3::new(
            heading.sin() * pitch.cos(),
            pitch.sin(),
            heading.cos() * pitch.cos(),
        )
    }

    fn pitch_deg(direction: Vec3) -> f32 {
        direction.y.asin().to_degrees()
    }

    #[test]
    fn a_view_looking_down_does_not_steepen_the_fall() {
        // A small jump's fall, 20 degrees down, with the view looking 51 degrees down to the left.
        let kept = kept_from_diving(direction(0.0, -20.0), direction(30.0, -51.0), 0.0)
            .expect("the dive is raised");
        assert!((pitch_deg(kept) + 20.0).abs() < 1e-3, "{}", pitch_deg(kept));
        assert!((kept.length() - 1.0).abs() < 1e-5);
        // The heading is still the view's.
        let heading = kept.x.atan2(kept.z).to_degrees();
        assert!((heading - 30.0).abs() < 1e-3, "{heading}");
    }

    #[test]
    fn a_view_level_with_the_fall_or_above_it_is_the_games() {
        assert_eq!(
            kept_from_diving(direction(0.0, -40.0), direction(10.0, -25.0), 0.0),
            None
        );
        assert_eq!(
            kept_from_diving(direction(0.0, -20.0), direction(0.0, -20.0), 0.0),
            None
        );
        // The game's own level target, out of a steep fall, stays level.
        assert_eq!(
            kept_from_diving(direction(0.0, -80.0), direction(0.0, 0.0), 0.0),
            None
        );
    }

    #[test]
    fn the_tuning_allows_a_little_dive_below_the_fall() {
        let kept = kept_from_diving(
            direction(0.0, -20.0),
            direction(0.0, -51.0),
            10f32.to_radians(),
        )
        .unwrap();
        assert!((pitch_deg(kept) + 30.0).abs() < 1e-3, "{}", pitch_deg(kept));
        // Within the allowance, the target is left as it is.
        assert_eq!(
            kept_from_diving(
                direction(0.0, -20.0),
                direction(0.0, -25.0),
                10f32.to_radians()
            ),
            None
        );
    }

    #[test]
    fn a_rising_fall_counts_as_level() {
        // Out of a reel still rising, the opening may aim no lower than level.
        let kept = kept_from_diving(direction(0.0, 25.0), direction(0.0, -40.0), 0.0).unwrap();
        assert!(pitch_deg(kept).abs() < 1e-3);
    }

    #[test]
    fn a_target_straight_down_takes_the_falls_heading() {
        let kept = kept_from_diving(direction(90.0, -30.0), Vec3::NEG_Y, 0.0).unwrap();
        assert!((pitch_deg(kept) + 30.0).abs() < 1e-3);
        assert!(kept.z.abs() < 1e-5 && kept.x > 0.0, "{kept}");
        // With no heading in either, nothing is changed.
        assert_eq!(kept_from_diving(Vec3::NEG_Y, Vec3::NEG_Y, 0.0), None);
    }

    #[test]
    fn broken_directions_change_nothing() {
        assert_eq!(
            kept_from_diving(Vec3::splat(f32::NAN), direction(0.0, -50.0), 0.0),
            None
        );
        assert_eq!(
            kept_from_diving(direction(0.0, -10.0), Vec3::ZERO, 0.0),
            None
        );
        assert_eq!(
            kept_from_diving(direction(0.0, -10.0), direction(0.0, -50.0), f32::NAN),
            None
        );
    }
}
