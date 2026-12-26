//! The reel's endings the lock holds off while it holds the line: the reel task's arrival
//! ([`NStateTask_ReelIn::FinishReel`]) and the hook's stuck check
//! ([`GrapplingHook::CheckReelCollisions`]). The lock's own endings (a release, a yank, a landing,
//! a break) take their place.
//!
//! The arrival's upside-down ending ([`GrapplingHook::StartReelUpsideDown`], the ceiling attach)
//! and the arrival onto a helicopter's hang entry (the game's stunt hang under the airframe; a
//! door-side arrival is the game's hijack and runs as the game's) are held off for the local player
//! while the lock's tick runs: the reel keeps running, and the lock's next tick hangs the character
//! below the hook instead (`lock::want_hang`). While the lock's tick does not run (the bindings
//! idle, as under the gamepad scheme), or just after it refused a hang, the arrival is the game's
//! (`lock::hang_takes_over`).
//!
//! While the lock holds, the reel's motion ([`NStateTask_ReelIn::UpdateMotion`]) turns the
//! character toward the line's level part rather than up the line, so a hook overhead hangs Rico
//! upright instead of pitching him to face it. Before the lock, a reel steeper than the tuning's
//! `lock.reel_pitch_max_deg` turns him toward the line pitched by that much at most, so a reel up
//! to a ceiling does not lay him on his back before the hang takes it.
//!
//! The arrival skips that motion: inside about a metre of the hook the reel's arrival test passes
//! on every tick, and without the motion the lock's velocity would never reach the proxy, freezing
//! Rico under ceilings. The arrival detour therefore runs the motion itself with the lock's
//! velocity, using the reel task's own instance from its last motion. That record is kept across
//! the arrival that hands the reel to the hang, which runs before the lock holds, since the reel
//! task runs on into the hang; it is forgotten after any arrival that ends the reel.
//!
//! After a release, the local player's pre-physics pass
//! ([`Character::UpdatePassPrePhysics_Serial`]) is followed by the release's handback, which gives
//! the proxy body the swing's velocity after the proxy's own update and before the physics step
//! ([`crate::grapple::physical::lock::handback`]).
//!
//! [`Character::UpdatePassPrePhysics_Serial`]: jc3gi::character::character::Character::UpdatePassPrePhysics_Serial
//! [`GrapplingHook::StartReelUpsideDown`]: jc3gi::equipment::grappling_hook::GrapplingHook::StartReelUpsideDown
//! [`NStateTask_ReelIn::UpdateMotion`]: jc3gi::equipment::grappling_hook::NStateTask_ReelIn::UpdateMotion
//! [`NStateTask_ReelIn::FinishReel`]: jc3gi::equipment::grappling_hook::NStateTask_ReelIn::FinishReel
//! [`GrapplingHook::CheckReelCollisions`]: jc3gi::equipment::grappling_hook::GrapplingHook::CheckReelCollisions

use std::{
    ffi::c_void,
    sync::atomic::{AtomicBool, Ordering},
};

use body_rig::math::angle::{direction, wrap, yaw_of};
use detours_macro::detour;
use glam::{Mat4, Vec3};
use jc3gi::{
    character::character::Character,
    equipment::grappling_hook::{GrappleTuning, GrapplingHook},
    types::{math::Vector3, shared_ptr::SharedPtr},
};
use jc3vr_body::controllers::{facts, facts::airframe, physics::grapple_hook, telemetry::Stream};
use parking_lot::Mutex;
use re_utilities::hook_library::HookLibrary;

use crate::grapple::{
    held_heading,
    physical::lock::{
        engine, entering_helicopter, handback, hang_takes_over, held_direction, last_velocity,
        want_hang,
    },
    tuning::GRAPPLE,
};

pub(super) fn hook_library() -> HookLibrary {
    HookLibrary::new()
        .with_static_binder(&FINISH_REEL_BINDER)
        .with_static_binder(&CHECK_REEL_COLLISIONS_BINDER)
        .with_static_binder(&START_REEL_UPSIDE_DOWN_BINDER)
        .with_static_binder(&UPDATE_MOTION_BINDER)
        .with_static_binder(&UPDATE_PASS_PRE_PHYSICS_BINDER)
}

#[detour(address = jc3gi::character::character::Character::UpdatePassPrePhysics_Serial_ADDRESS)]
fn update_pass_pre_physics(character: *mut Character, context: *mut c_void) {
    UPDATE_PASS_PRE_PHYSICS
        .get()
        .unwrap()
        .call(character, context);
    // SAFETY: the pass's own character, at the end of its pre-physics pass: after its proxy's
    // update and before the physics step, on the thread that steps the world.
    if let Some(character) = unsafe { character.as_ref() }.filter(|c| c.m_IsLocalCharacter) {
        unsafe { handback::apply(character) };
    }
}

#[detour(address = jc3gi::equipment::grappling_hook::NStateTask_ReelIn::UpdateMotion_ADDRESS)]
fn update_motion(
    character: *mut Character,
    target_dir: *const Vector3,
    wanted_velocity: *const Vector3,
    instance: *mut c_void,
    properties: *mut c_void,
    layer: i32,
    dt: f32,
) {
    // SAFETY: the reel task's own arguments, on the character update that owns them.
    let local = unsafe { character.as_ref() }.is_some_and(|c| c.m_IsLocalCharacter);
    if !local {
        UPDATE_MOTION.get().unwrap().call(
            character,
            target_dir,
            wanted_velocity,
            instance,
            properties,
            layer,
            dt,
        );
        return;
    }
    *LAST_MOTION.lock() = Some(Motion {
        character,
        instance,
        properties,
        layer,
        dt,
    });
    // SAFETY: as above.
    let target = unsafe { target_dir.as_ref() }.map(|d| Vec3::from_array(d.data));
    let turned = unsafe { character.as_ref() }
        .and_then(|c| {
            if facts::lock::holds() {
                held_direction().or_else(|| level_direction(c, target))
            } else {
                target.and_then(|t| {
                    // SAFETY: the local character's hook, on the update that owns the reel.
                    let viewed = unsafe { stunt_area_direction(c, t, instance as usize) };
                    let target = viewed.unwrap_or(t);
                    steep_reel_direction(c, target, instance as usize).or(viewed)
                })
            }
        })
        .map(|d| Vector3 { data: d.to_array() });
    let target_dir = turned.as_ref().map_or(target_dir, std::ptr::from_ref);
    UPDATE_MOTION.get().unwrap().call(
        character,
        target_dir,
        wanted_velocity,
        instance,
        properties,
        layer,
        dt,
    );
}

/// The reel task's arguments to its last motion, for the arrival's own motion while the lock
/// holds.
#[derive(Debug, Copy, Clone)]
struct Motion {
    character: *mut Character,
    instance: *mut c_void,
    properties: *mut c_void,
    layer: i32,
    dt: f32,
}

// SAFETY: the motion only holds the pointers for the arrival of the same reel, which compares the
// character with its own and hands the rest back to the engine on the same character update.
unsafe impl Send for Motion {}

static LAST_MOTION: Mutex<Option<Motion>> = Mutex::new(None);

/// Forget the reel task's last motion: its instance and properties belong to the reel that
/// recorded them, and a later reel's arrival must never run the motion with them. Called whenever
/// the reel or the lock may have ended: the lock's end, the bindings' stand-down, an input tick
/// that finds no reel carrying the character, and a game's own arrival that does not hand the reel
/// to the hang.
pub(super) fn forget_motion() {
    *LAST_MOTION.lock() = None;
    *ARRIVAL_LOGGED.lock() = None;
    *STUNT_AREA_REEL.lock() = None;
}

/// The direction a reel steeper than the tuning's pitch limit turns the character toward: the
/// line's level direction ([`level_direction`]) pitched up or down by the limit, or `None` for a
/// reel within it, which the game's own turn keeps. Notes every steep tick of the reel task's
/// instance at the address `instance` ([`STEEP_REEL`]).
fn steep_reel_direction(character: &Character, target: Vec3, instance: usize) -> Option<Vec3> {
    let max_deg = GRAPPLE.get().lock.reel_pitch_max_deg;
    let level = level_direction(character, Some(target))?;
    let direction = pitch_limited(level, target, max_deg.to_radians())?;
    STEEP_REEL.sample(
        "grapple",
        None,
        "a steep reel keeps Rico near upright",
        || {
            Some(format!(
                "elevation_deg={:.1} max_deg={max_deg:.1} reel={instance:#x}",
                elevation(target).to_degrees()
            ))
        },
    );
    Some(direction)
}

/// The level direction `level` pitched toward `target`'s elevation by at most `max_rad`, or `None`
/// when `target` is within `max_rad` of level or has no direction.
fn pitch_limited(level: Vec3, target: Vec3, max_rad: f32) -> Option<Vec3> {
    let elevation = elevation(target);
    if !elevation.is_finite() || elevation.abs() <= max_rad {
        return None;
    }
    let pitch = elevation.clamp(-max_rad, max_rad);
    Some(level * pitch.cos() + Vec3::Y * pitch.sin())
}

/// How far `direction` rises above level, radians: negative for one that falls, and not a number
/// for one with no length.
fn elevation(direction: Vec3) -> f32 {
    direction
        .try_normalize()
        .map_or(f32::NAN, |d| d.y.clamp(-1.0, 1.0).asin())
}

/// The steep reel's ticks: every tick of the reel is recorded, and the log names where a run began.
static STEEP_REEL: Stream = Stream::new();

/// The direction a reel onto a vehicle's stunt area turns the character toward: the reel's own
/// direction `target` turned level onto the heading the view is held on through the reel
/// ([`held_heading`]), at `target`'s elevation. `None` for a reel onto anything else, or with no
/// held view, which the game's own turn keeps.
///
/// The game turns the character toward the reel's direction, which on a vehicle follows the entry
/// the reel chooses on the stunt area and re-chooses behind a character that overshoots it on a
/// moving vehicle, so the landing would face back along the vehicle and the view's release would
/// hand that turn back to the view. On the held heading the landing faces where the view does, and
/// the release has nothing to hand back. Logs the first such tick of the reel task's instance
/// at the address `instance`.
///
/// # Safety
///
/// The game thread, on the update of the reel that `character` owns.
unsafe fn stunt_area_direction(
    character: &Character,
    target: Vec3,
    instance: usize,
) -> Option<Vec3> {
    let held = held_heading()?;
    let hook = unsafe { grapple_hook::of(character) }?;
    if !unsafe { engine::reeling_to_stunt_area(hook) } {
        return None;
    }
    let direction = toward_heading(held, target)?;
    let mut logged = STUNT_AREA_REEL.lock();
    if *logged != Some(instance) {
        *logged = Some(instance);
        tracing::info!(
            target: "grapple",
            turn_deg = yaw_of(target)
                .map_or(f32::NAN, |reel| wrap(held - reel).to_degrees()),
            "grapple: a reel onto a vehicle keeps Rico facing the view"
        );
    }
    Some(direction)
}

/// `target` turned level onto the heading `yaw`, at `target`'s elevation, or `None` for a target
/// with no direction.
pub(super) fn toward_heading(yaw: f32, target: Vec3) -> Option<Vec3> {
    let elevation = elevation(target);
    elevation
        .is_finite()
        .then(|| direction(yaw) * elevation.cos() + Vec3::Y * elevation.sin())
}

/// The reel task's instance whose reel onto a stunt area was last logged, by address.
static STUNT_AREA_REEL: Mutex<Option<usize>> = Mutex::new(None);

/// The direction a held line turns the character toward: the level part of `target` (the reel's
/// own direction along the line), or, for a line too near vertical to have one, the character's
/// own level facing. `None` when neither has a direction.
fn level_direction(character: &Character, target: Option<Vec3>) -> Option<Vec3> {
    let level = |v: Vec3| Vec3::new(v.x, 0.0, v.z).try_normalize();
    target
        .filter(|t| {
            t.is_finite() && Vec3::new(t.x, 0.0, t.z).length() > GRAPPLE.get().lock.level_min
        })
        .and_then(level)
        .or_else(|| level(character_forward(character)))
}

pub(super) fn character_forward(character: &Character) -> Vec3 {
    -Mat4::from(character.m_WorldMatrixT1).z_axis.truncate()
}

#[detour(address = jc3gi::equipment::grappling_hook::GrapplingHook::StartReelUpsideDown_ADDRESS)]
fn start_reel_upside_down(hook: *mut GrapplingHook, holder: *const SharedPtr<Character>) {
    // SAFETY: the arrival's own arguments, on the character update that owns them.
    let local = unsafe { holder.as_ref() }
        .and_then(|h| unsafe { h.px.as_ref() })
        .is_some_and(|c| c.m_IsLocalCharacter);
    if local && hang_takes_over() {
        HANDED_TO_HANG.store(true, Ordering::Relaxed);
        want_hang();
        return;
    }
    START_REEL_UPSIDE_DOWN.get().unwrap().call(hook, holder);
}

#[detour(address = jc3gi::equipment::grappling_hook::NStateTask_ReelIn::FinishReel_ADDRESS)]
fn finish_reel(
    character: *mut Character,
    hook: *const SharedPtr<GrapplingHook>,
    tuning: *const GrappleTuning,
    target_position: *const Vector3,
) {
    // SAFETY: the reel task's own arguments, on the character update that owns them.
    let local = unsafe { character.as_mut() }.filter(|c| c.m_IsLocalCharacter);
    let local_arrival = local.is_some();
    if let Some(character) = local {
        if facts::lock::holds() {
            // The arrival skipped the reel's motion this tick; run it with the lock's velocity,
            // so the proxy still moves, or failing the reel task's instance, hand the velocity on.
            let Some(velocity) = last_velocity() else {
                tracing::debug!(target: "grapple", "grapple lock: the reel's arrival has no lock velocity yet");
                return;
            };
            let motion = LAST_MOTION
                .lock()
                .filter(|m| std::ptr::eq(m.character, character));
            let direction = held_direction().or_else(|| level_direction(character, None));
            let path = match (motion, direction) {
                (Some(motion), Some(direction)) => {
                    let wanted = Vector3 {
                        data: velocity.to_array(),
                    };
                    let direction = Vector3 {
                        data: direction.to_array(),
                    };
                    UPDATE_MOTION.get().unwrap().call(
                        character,
                        &raw const direction,
                        &raw const wanted,
                        motion.instance,
                        motion.properties,
                        motion.layer,
                        motion.dt,
                    );
                    ArrivalPath::Motion
                }
                (motion, _) => {
                    unsafe { engine::set_wanted_velocity(character, velocity) };
                    ArrivalPath::HandedOn {
                        recorded: motion.is_some(),
                    }
                }
            };
            log_arrival(path);
            return;
        }
        // A reel onto a helicopter's hang entry arrives into the game's stunt hang under the
        // airframe, which holds the body inverted: hang on the line instead, as below a ceiling.
        // A reel onto its door side is the game's hijack, and arrives as the game's.
        let live_hook = unsafe { hook.as_ref() }.and_then(|h| unsafe { h.px.as_ref() });
        let to_helicopter =
            live_hook.is_some_and(|h| unsafe { engine::reeling_to_helicopter_hang(h) });
        // Y below the airframe points the reel at the door side; should it arrive at the hang
        // anyway, the line takes Rico back rather than the inverted hang.
        if to_helicopter && hang_takes_over() {
            if entering_helicopter() {
                tracing::info!(
                    target: "grapple",
                    "grapple lock: Y below a helicopter arrived at the hang; back on the line"
                );
            }
            // The reel runs on into the hang, which keeps the reel task's motion record.
            want_hang();
            return;
        }
        // The vehicles' skid rail stands Rico on the airframe the door-side arrival lands him beside.
        let door_side =
            live_hook.and_then(|h| unsafe { engine::reeling_to_helicopter_door_side(h) });
        if let Some(body) = door_side {
            airframe::publish(body);
        }
        if entering_helicopter() && door_side.is_some() {
            tracing::info!(
                target: "grapple",
                "grapple lock: Y below a helicopter arrived at the door side"
            );
        }
    }
    HANDED_TO_HANG.store(false, Ordering::Relaxed);
    FINISH_REEL
        .get()
        .unwrap()
        .call(character, hook, tuning, target_position);
    // The game's own arrival ends the reel, unless it handed the reel to the hang
    // ([`start_reel_upside_down`]): then the reel task runs on under the lock, and the hang's
    // arrivals run its motion from the record.
    if local_arrival && !HANDED_TO_HANG.load(Ordering::Relaxed) {
        forget_motion();
    }
}

/// Whether the upside-down attach of the arrival under way was held off for the hang.
static HANDED_TO_HANG: AtomicBool = AtomicBool::new(false);

/// How an arrival under the lock moved the character.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
enum ArrivalPath {
    /// It ran the reel's motion with the lock's velocity.
    Motion,
    /// It handed the lock's velocity on as the wanted velocity, with the reel task's motion
    /// `recorded` or not: the reel's own motion did not flag the proxy's velocity this tick, so
    /// the hand-on may not move the proxy.
    HandedOn { recorded: bool },
}

/// Log how the arrivals under the lock move the character, once per lock and again whenever that
/// changes.
fn log_arrival(path: ArrivalPath) {
    let mut logged = ARRIVAL_LOGGED.lock();
    if *logged == Some(path) {
        return;
    }
    *logged = Some(path);
    match path {
        ArrivalPath::Motion => tracing::info!(
            target: "grapple",
            "grapple lock: the reel's arrivals run the reel's motion with the lock's velocity"
        ),
        ArrivalPath::HandedOn { recorded } => tracing::warn!(
            target: "grapple",
            recorded,
            "grapple lock: the reel's arrivals hand the lock's velocity on without the reel's \
             motion; the proxy may not move"
        ),
    }
}

/// The arrival path last logged under the lock.
static ARRIVAL_LOGGED: Mutex<Option<ArrivalPath>> = Mutex::new(None);

#[detour(address = jc3gi::equipment::grappling_hook::GrapplingHook::CheckReelCollisions_ADDRESS)]
fn check_reel_collisions(hook: *mut GrapplingHook, holder: *const SharedPtr<Character>, dt: f32) {
    // SAFETY: the hook's own arguments, on its post-simulation update.
    let local = unsafe { holder.as_ref() }
        .and_then(|h| unsafe { h.px.as_ref() })
        .is_some_and(|c| c.m_IsLocalCharacter);
    if local && facts::lock::holds() {
        return;
    }
    CHECK_REEL_COLLISIONS.get().unwrap().call(hook, holder, dt);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_steep_reel_pitches_no_further_than_the_limit() {
        let max = 30f32.to_radians();
        let level = Vec3::NEG_Z;
        // A reel nearly straight up leans the facing up by the limit, toward the line's level part.
        let up = Vec3::new(0.0, 10.0, -1.0);
        let turned = pitch_limited(level, up, max).unwrap();
        assert!((elevation(turned) - max).abs() < 1e-5, "{turned}");
        assert!(turned.z < 0.0 && turned.x.abs() < 1e-6);
        assert!((turned.length() - 1.0).abs() < 1e-5);
        // A steep fall leans it down by the limit.
        let down = Vec3::new(0.0, -10.0, -1.0);
        let turned = pitch_limited(level, down, max).unwrap();
        assert!((elevation(turned) + max).abs() < 1e-5, "{turned}");
        // A reel within the limit keeps the game's turn, and one with no direction is left alone.
        assert_eq!(pitch_limited(level, Vec3::new(0.0, 0.3, -1.0), max), None);
        assert_eq!(pitch_limited(level, Vec3::ZERO, max), None);
        // With no limit the facing stays level.
        let turned = pitch_limited(level, up, 0.0).unwrap();
        assert!(turned.abs_diff_eq(level, 1e-6));
    }
}
