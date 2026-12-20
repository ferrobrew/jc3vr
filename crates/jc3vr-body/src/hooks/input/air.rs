//! A grapple reel's speed carried into the fall and the wingsuit after it.
//!
//! The falls and the wingsuit move the character through the air physics
//! ([`NAirMovement_UpdateAirPhysics`]), which drags the velocity against itself by its settings'
//! `m_DragX`, `m_DragY`, and `m_DragZ`, and draws the speed toward its settings' `m_MaxVelocity`
//! (and the horizontal speed toward `m_MaxVelocityXZ`) at `m_ClampVelocitySpeed`. A reel out of
//! the air ends in a fall whose cap is far below a reel's speed and whose drag takes about half of
//! it in half a second, and the wingsuit opens from what is left. A velocity written before the
//! update is capped and dragged again in it, and one written after is overwritten by the next
//! tick's.
//!
//! So when a reel or the grapple lock lets the local player go in the air, the cap itself is
//! raised to the release's speed and eased back to the game's over the input tuning's
//! `air.carry_s`, and the drag eases in from none to the game's over the same time: the fall and
//! the suit keep the reel's speed and lose it smoothly. Gravity and lift stay the game's.
//!
//! A plain fall's air physics also runs the fall's own steering ([`UpdateFallSteering`]), which
//! cuts the horizontal speed to its top speed in one update while the move stick is held, and then
//! takes the fall's upward deceleration ([`CharacterJumpSettings::m_FallingUpwardsDecel`]) from a
//! rising speed on top of gravity. While a carry runs, [`steer_carried_fall`] replaces the
//! steering's result: the stick turns the carried velocity toward its direction and adds or sheds
//! a little speed by the input tuning's `air.steer`, with nothing cutting it, and the vertical
//! speed handed back is raised by what the upward deceleration takes next, so a rising release
//! keeps its climb. The jump's ascent, which calls the same steering outside the air physics, keeps
//! the game's.
//!
//! [`NAirMovement_UpdateAirPhysics`]: jc3gi::input::parachute::NAirMovement_UpdateAirPhysics
//! [`UpdateFallSteering`]: jc3gi::input::locomotion::UpdateFallSteering

use std::{cell::Cell, ffi::c_void};

use body_rig::math::smooth::smoothstep;
use detours_macro::detour;
use glam::{Mat4, Vec2, Vec3};
use jc3gi::{
    camera::game_camera_manager::GameCameraManager,
    character::character::Character,
    game::ResourceCacheGetPointer,
    input::{
        input_action_map::{Action, LocalPlayerActionMap},
        locomotion::{CharacterAirSteerSettings, CharacterJumpSettings, CustomMovementSettings},
        parachute::CharacterAirMovementSettings,
    },
    state::StateBitFlag,
    types::math::{Matrix4, Vector2, Vector3},
};
use jc3vr_core::published::{Counter, Stamp};
use parking_lot::Mutex;
use re_utilities::hook_library::HookLibrary;

use crate::hooks::input::{
    locomotion::head_decoupled,
    tuning::{AirSteerTuning, INPUT_HOOKS},
};

pub fn hook_library() -> HookLibrary {
    HookLibrary::new().with_static_binder(&UPDATE_AIR_PHYSICS_BINDER)
}

/// Carry `speed_mps`, the speed a reel or the grapple lock let the local player go at, into the
/// air physics' cap for the next input tuning's `air.carry_s`. A speed that is not a positive
/// number carries nothing.
pub fn carry_speed(speed_mps: f32) {
    if speed_mps.is_finite() && speed_mps > 0.0 {
        let replaced = CARRY.lock().replace(Carry {
            speed_mps,
            since: Stamp::now(),
            logged: false,
            steering: Steering::default(),
        });
        if let Some(replaced) = replaced {
            replaced.end(INPUT_HOOKS.get().air.carry_s);
        }
        tracing::info!(
            target: "controllers",
            speed_mps,
            "air: carrying a reel's speed into the air physics' cap"
        );
    }
}

/// How many air physics updates ran with a raised cap, for the debug UI.
pub fn carried_updates() -> u64 {
    CARRIED_UPDATES.get()
}

/// Replace the fall steering's result while a carry runs in the air physics update on this thread.
/// The move stick bends the carried horizontal velocity ([`bend`], the input tuning's
/// `air.steer`) and is never cut to the steering's top speed, and a rising vertical speed is raised
/// by what the air physics' upward deceleration takes from it after the steering. Outside a
/// carried air physics update (the jump's ascent, other characters, no carry), the game's result
/// stands.
///
/// # Safety
///
/// The pointers are `UpdateFallSteering`'s own arguments, live for its call, and this runs on the
/// thread that called it, after the original.
pub unsafe fn steer_carried_fall(
    dt: f32,
    processed_velocity: *const Vector3,
    out_velocity_norm: *mut Vector3,
    out_speed: *mut f32,
) {
    let Some(mut fall) = CARRIED_FALL.get() else {
        return;
    };
    // SAFETY: the steering's live input, per the caller.
    let Some(processed) = (unsafe { processed_velocity.as_ref() }) else {
        return;
    };
    let velocity = Vec3::from_array(processed.data);
    if out_velocity_norm.is_null() || out_speed.is_null() || !velocity.is_finite() {
        return;
    }
    let tuning = INPUT_HOOKS.get();
    let stick = world_stick()
        .filter(|stick| stick.length() >= tuning.locomotion.input_deadzone)
        .unwrap_or(Vec2::ZERO);
    let step = carried_step(
        velocity,
        stick,
        dt,
        fall.upward_decel_mps2,
        &tuning.air.steer,
    );
    let (direction, speed) = split(step.velocity);
    // SAFETY: the steering's live outputs, per the caller.
    unsafe {
        (*out_velocity_norm).data = direction.to_array();
        *out_speed = speed;
    }
    fall.steered = true;
    CARRIED_FALL.set(Some(fall));
    record_steering(&fall, velocity, stick, step);
}

#[detour(address = jc3gi::input::parachute::NAirMovement_UpdateAirPhysics_ADDRESS)]
fn update_air_physics(
    character: *mut Character,
    dt: f32,
    input: *const Vector2,
    settings: *const CharacterAirMovementSettings,
) {
    // SAFETY: the movement task passes its live character and settings for the call.
    let local =
        unsafe { character.as_ref() }.is_some_and(|c| c.m_IsLocalCharacter && head_decoupled(c));
    let carried = local.then(carried).flatten();
    let raised =
        carried.and_then(|carried| unsafe { settings.as_ref() }.map(|s| carried.apply(*s)));
    let settings_in = match raised.as_ref() {
        Some(copy) => {
            CARRIED_UPDATES.bump();
            std::ptr::from_ref(copy)
        }
        None => settings,
    };
    // The fall steering this update calls reads the carried fall from here.
    // SAFETY: as above.
    let fall = carried
        .and(unsafe { character.as_ref() })
        .map(|character| unsafe { CarriedFall::of(character) });
    CARRIED_FALL.set(fall);
    UPDATE_AIR_PHYSICS
        .get()
        .unwrap()
        .call(character, dt, input, settings_in);
    if let Some(fall) = CARRIED_FALL.take()
        && !fall.steered
    {
        // SAFETY: as above.
        unsafe { note_unsteered_rise(character, &fall) };
    }
}

/// What the carry asks of the air physics now, `None` once it has run out over the input tuning's
/// `air.carry_s`. Logs the game's own cap and drag on the carry's first update.
fn carried() -> Option<Carried> {
    let carry_s = INPUT_HOOKS.get().air.carry_s;
    let mut carry = CARRY.lock();
    let current = carry.as_mut()?;
    let elapsed = current.since.elapsed().as_secs_f32();
    if elapsed >= carry_s {
        let ended = carry.take();
        drop(carry);
        if let Some(ended) = ended {
            ended.end(carry_s);
        }
        return None;
    }
    let eased = smoothstep(elapsed / carry_s);
    let log = !std::mem::replace(&mut current.logged, true);
    Some(Carried {
        cap_mps: current.speed_mps * (1.0 - eased),
        drag_share: eased,
        log,
    })
}

/// What the carry asks of one air physics update.
#[derive(Debug, Copy, Clone, PartialEq)]
struct Carried {
    /// The cap, easing from the carried speed to nothing (the game's own cap).
    cap_mps: f32,
    /// The share of the game's drag that acts, easing from none to all.
    drag_share: f32,
    /// Whether to log the game's own settings: the carry's first update.
    log: bool,
}

impl Carried {
    /// `settings` with the cap raised to the carried one where it is higher, and the drag scaled
    /// by the share that acts. The drag of each axis is interpolated between its three elements by
    /// the stick, so scaling the elements scales it at any stick.
    fn apply(self, mut settings: CharacterAirMovementSettings) -> CharacterAirMovementSettings {
        if self.log {
            tracing::info!(
                target: "controllers",
                max_mps = settings.m_MaxVelocity,
                max_xz_mps = settings.m_MaxVelocityXZ,
                clamp_per_s = settings.m_ClampVelocitySpeed,
                drag_x = ?settings.m_DragX,
                drag_y = ?settings.m_DragY,
                drag_z = ?settings.m_DragZ,
                gravity_mps2 = settings.m_Gravity,
                carried_mps = self.cap_mps,
                "air: the carry takes over the air physics' cap and drag"
            );
        }
        if self.cap_mps > settings.m_MaxVelocity {
            settings.m_MaxVelocityXZ = settings.m_MaxVelocityXZ.max(self.cap_mps);
            settings.m_MaxVelocity = self.cap_mps;
        }
        let share = self.drag_share.clamp(0.0, 1.0);
        for drag in [
            &mut settings.m_DragX,
            &mut settings.m_DragY,
            &mut settings.m_DragZ,
        ] {
            drag.iter_mut().for_each(|element| *element *= share);
        }
        settings
    }
}

/// A carried speed, when it began, whether its first update has been logged, and what its fall
/// steering did.
#[derive(Debug, Copy, Clone, PartialEq)]
struct Carry {
    speed_mps: f32,
    since: Stamp,
    logged: bool,
    steering: Steering,
}

impl Carry {
    /// Log the end of the carry's fall steering, if it steered: the carry ran out over `carry_s`,
    /// or a new carry replaced it. The line can come late, at the next air update or release
    /// after the carry ran out, so it says when the steering last ran.
    fn end(&self, carry_s: f32) {
        let steering = &self.steering;
        if steering.updates == 0 {
            return;
        }
        let since_release_s = self.since.elapsed().as_secs_f32();
        let why = if since_release_s >= carry_s {
            "the carry ran out"
        } else {
            "a new carry replaced it"
        };
        tracing::info!(
            target: "controllers",
            why,
            updates = steering.updates,
            held_updates = steering.held_updates,
            from_mps = steering.from_mps,
            to_mps = steering.to_mps,
            climb_kept_mps = steering.climb_kept_mps,
            last_steered_s = steering.last_s,
            since_release_s,
            "air: the carry's fall steering ends"
        );
    }
}

/// What a carry's fall steering did, for its logs.
#[derive(Debug, Copy, Clone, PartialEq, Default)]
struct Steering {
    /// The fall steering updates the carry replaced.
    updates: u32,
    /// Of those, the ones with the move stick held.
    held_updates: u32,
    /// The horizontal speed handed to the first replaced update, and out of the last.
    from_mps: f32,
    to_mps: f32,
    /// The vertical speed kept from the fall's upward deceleration, summed over the updates.
    climb_kept_mps: f32,
    /// When the last replaced update ran, seconds after the release.
    last_s: f32,
    /// Whether the carried fall was seen rising outside the steering, where the upward
    /// deceleration applies.
    unsteered_rise_noted: bool,
}

static CARRY: Mutex<Option<Carry>> = Mutex::new(None);

static CARRIED_UPDATES: Counter = Counter::new();

thread_local! {
    /// The carried fall whose air physics update runs on this thread, for the fall steering it
    /// calls. Set only for the duration of a carried update.
    static CARRIED_FALL: Cell<Option<CarriedFall>> = const { Cell::new(None) };
}

/// A carried air physics update, as the fall steering inside it sees it.
#[derive(Copy, Clone)]
struct CarriedFall {
    /// The game's air steering, for the logs; `None` when the custom movement settings did not
    /// resolve.
    steer: Option<CharacterAirSteerSettings>,
    /// The fall's upward deceleration, metres per second per second; zero when the settings did not
    /// resolve.
    upward_decel_mps2: f32,
    /// Whether the fall steering ran in this update.
    steered: bool,
}

impl CarriedFall {
    /// The carried fall of `character`'s air physics update, read from the settings the air physics
    /// reads its steering and upward deceleration from.
    ///
    /// # Safety
    ///
    /// `character` is live, on the thread updating it.
    unsafe fn of(character: &Character) -> Self {
        // SAFETY: per the caller.
        let jump: Option<CharacterJumpSettings> =
            unsafe { custom_movement_settings(character) }.map(|settings| settings.m_JumpSettings);
        Self {
            steer: jump.map(|jump| jump.m_AirSteerSettings),
            upward_decel_mps2: jump.map_or(0.0, |jump| jump.m_FallingUpwardsDecel),
            steered: false,
        }
    }
}

/// The character's custom movement settings, resolved through its handle as the air physics
/// resolves them at its start. `None` without a handle or a loaded resource.
///
/// # Safety
///
/// `character` is live, on the thread updating it.
unsafe fn custom_movement_settings(character: &Character) -> Option<&CustomMovementSettings> {
    let handle = character.m_CustomMovementSettings;
    if handle.is_null() {
        return None;
    }
    let mut resource: *mut c_void = std::ptr::null_mut();
    // SAFETY: the character's live handle; the lookup only reads its cache's record, and it always
    // succeeds.
    unsafe { ResourceCacheGetPointer(handle, &raw mut resource) };
    // SAFETY: the record holds the loaded settings, which live as long as the handle.
    unsafe { resource.cast::<CustomMovementSettings>().as_ref() }
}

/// The move stick on the world's ground plane, (x, z), as the fall steering reads it: the move
/// actions' values mapped onto a circle and turned by the camera input matrix, whose negated third
/// row, flattened, is forward. `None` without the action map or the camera, or with the camera
/// looking straight up or down.
fn world_stick() -> Option<Vec2> {
    // SAFETY: the singletons, read as the game's own steering reads them, on the thread running it.
    unsafe {
        let map = LocalPlayerActionMap::get()?;
        let mut value = |action: Action| {
            map.GetActionEffector(action)
                .as_ref()
                .map_or(0.0, |effector| effector.m_Value)
        };
        let right = value(Action::MOVE_RIGHT) - value(Action::MOVE_LEFT);
        let forward = value(Action::MOVE_FORWARD) - value(Action::MOVE_BACKWARD);
        let camera = GameCameraManager::get()?;
        let mut matrix = Matrix4::default();
        camera.GetInputMatrix(&mut matrix);
        let ahead = -Mat4::from(matrix).z_axis.truncate();
        let ahead = Vec2::new(ahead.x, ahead.z).try_normalize()?;
        Some(stick_in_world(stick_on_circle(right, forward), ahead))
    }
}

/// The square stick, (right, forward), mapped onto a circle as the fall steering maps it: each
/// axis is scaled by how far the other leaves the middle, so a full diagonal push has a magnitude
/// of one.
fn stick_on_circle(right: f32, forward: f32) -> Vec2 {
    Vec2::new(
        right * (1.0 - forward * forward / 2.0).max(0.0).sqrt(),
        forward * (1.0 - right * right / 2.0).max(0.0).sqrt(),
    )
}

/// `stick`, (right, forward), on the world's ground plane, (x, z), for a view whose forward on
/// the ground plane is the unit vector `ahead`. Right is forward turned a quarter so that the right
/// of a forward along negative z is positive x, as the fall steering turns it.
fn stick_in_world(stick: Vec2, ahead: Vec2) -> Vec2 {
    let right = Vec2::new(-ahead.y, ahead.x);
    ahead * stick.y + right * stick.x
}

/// One carried fall steering update: the horizontal velocity bent by the stick, and the vertical
/// speed raised by what the air physics' upward deceleration takes after it.
fn carried_step(
    velocity: Vec3,
    stick: Vec2,
    dt: f32,
    upward_decel_mps2: f32,
    tuning: &AirSteerTuning,
) -> Step {
    let bent = bend(Vec2::new(velocity.x, velocity.z), stick, dt, tuning);
    let climb_kept_mps = climb_kept(velocity.y, dt, upward_decel_mps2);
    Step {
        velocity: Vec3::new(bent.x, velocity.y + climb_kept_mps, bent.y),
        climb_kept_mps,
    }
}

/// What one carried fall steering update hands back.
#[derive(Debug, Copy, Clone, PartialEq)]
struct Step {
    /// The velocity handed back to the air physics.
    velocity: Vec3,
    /// What was added to the vertical speed against the upward deceleration.
    climb_kept_mps: f32,
}

/// How the stick bends a carried fall's horizontal velocity, (x, z), over `dt`. `stick` is the
/// push on the ground plane, its length the push's magnitude (zero at rest, which keeps the
/// velocity). The part of the push across the velocity turns it toward the stick's direction at
/// `tuning.turn_deg_s` for a full sideways push, never past it; the part along it adds speed at
/// `accel_mps2` forward or sheds it at `decel_mps2` back, never below zero. Nothing cuts the speed
/// to a top speed. A velocity with no horizontal speed starts along the stick, so a push held back
/// past a stop starts the fall backward at `accel_mps2`.
fn bend(velocity: Vec2, stick: Vec2, dt: f32, tuning: &AirSteerTuning) -> Vec2 {
    let push = stick.length();
    let valid = push > 0.0 && push.is_finite() && dt > 0.0 && velocity.is_finite();
    if !valid {
        return velocity;
    }
    let toward = stick / push;
    let push = push.min(1.0);
    let speed = velocity.length();
    let heading = if speed > f32::EPSILON {
        velocity / speed
    } else {
        toward
    };
    let along = heading.dot(toward);
    let across = heading.perp_dot(toward);
    let apart = across.atan2(along).abs();
    let turn = (tuning.turn_deg_s.to_radians() * push * across * dt).clamp(-apart, apart);
    let rate = if along >= 0.0 {
        tuning.accel_mps2
    } else {
        tuning.decel_mps2
    };
    let speed = (speed + rate * along * push * dt).max(0.0);
    Vec2::from_angle(turn).rotate(heading) * speed
}

/// What to add to a vertical speed handed back to the air physics so that its upward deceleration,
/// which takes `upward_decel_mps2 * dt` from a rising speed after the steering, leaves the climb as
/// it was. Nothing for a speed that does not rise.
fn climb_kept(vertical: f32, dt: f32, upward_decel_mps2: f32) -> f32 {
    let taken = upward_decel_mps2 * dt;
    if vertical > 0.0 && taken > 0.0 && taken.is_finite() {
        taken
    } else {
        0.0
    }
}

/// A velocity as the fall steering hands it back: its direction and its speed. A zero velocity goes
/// back as itself with no speed, as the game's does.
fn split(velocity: Vec3) -> (Vec3, f32) {
    let speed = velocity.length();
    if speed > 0.0 {
        (velocity / speed, speed)
    } else {
        (velocity, 0.0)
    }
}

/// Count a replaced fall steering update into the carry, logging its first update and its first
/// with the stick held.
fn record_steering(fall: &CarriedFall, before: Vec3, stick: Vec2, step: Step) {
    let speed_mps = Vec2::new(before.x, before.z).length();
    let held = stick != Vec2::ZERO;
    let (first, first_held) = {
        let mut carry = CARRY.lock();
        let Some(carry) = carry.as_mut() else {
            return;
        };
        let last_s = carry.since.elapsed().as_secs_f32();
        let steering = &mut carry.steering;
        let first = steering.updates == 0;
        let first_held = held && steering.held_updates == 0;
        if first {
            steering.from_mps = speed_mps;
        }
        steering.updates += 1;
        steering.held_updates += u32::from(held);
        steering.to_mps = Vec2::new(step.velocity.x, step.velocity.z).length();
        steering.climb_kept_mps += step.climb_kept_mps;
        steering.last_s = last_s;
        (first, first_held)
    };
    let steer = fall.steer;
    if first {
        tracing::info!(
            target: "controllers",
            speed_mps,
            rising_mps = before.y.max(0.0),
            held,
            game_max_mps = ?steer.map(|s| s.m_MaxSpeed),
            game_accel_mps2 = ?steer.map(|s| s.m_MaxAcceleration),
            game_decel_mps2 = ?steer.map(|s| s.m_MaxDeceleration),
            game_no_input_mps2 = ?steer.map(|s| s.m_NoInputAcceleration),
            upward_decel_mps2 = fall.upward_decel_mps2,
            "air: the carry takes over the fall's steering and upward deceleration"
        );
    }
    if first_held {
        tracing::info!(
            target: "controllers",
            speed_mps,
            push = stick.length(),
            stick_from_velocity_deg = degrees_between(Vec2::new(before.x, before.z), stick),
            game_max_mps = ?steer.map(|s| s.m_MaxSpeed),
            "air: the stick bends the carried fall"
        );
    }
}

/// The signed angle from `from` to `to`, degrees, positive the way [`bend`] turns toward a stick
/// whose push across the velocity is positive. Zero for a zero vector.
fn degrees_between(from: Vec2, to: Vec2) -> f32 {
    from.perp_dot(to).atan2(from.dot(to)).to_degrees()
}

/// Note, once a carry, a carried air update that ran no fall steering while the character fell or
/// free-fell rising: the air physics' upward deceleration took from the climb there (the fall's
/// clip in its velocity ramp, or the free fall, which never steers).
///
/// # Safety
///
/// `character` is the air physics' live character, on the thread updating it.
unsafe fn note_unsteered_rise(character: *mut Character, fall: &CarriedFall) {
    if fall.upward_decel_mps2 <= 0.0 {
        return;
    }
    // SAFETY: per the caller.
    let Some(character) = (unsafe { character.as_ref() }) else {
        return;
    };
    let rising_mps = character.m_MeasuredWorldVelocity.data[1];
    if rising_mps.is_nan() || rising_mps <= 0.0 {
        return;
    }
    // SAFETY: as above.
    let Some(words) = (unsafe { character.m_ControlParameters.as_ref() })
        .map(|control| control.m_UserVM.m_CurrentStateBitFlags0)
    else {
        return;
    };
    let has = |flag: StateBitFlag| {
        words
            .checked_shr(flag as u32)
            .is_some_and(|word| word & 1 != 0)
    };
    let state = if has(StateBitFlag::SB_IS_FALLING) {
        "falling"
    } else if has(StateBitFlag::SB_IS_FREE_FALLING) {
        "free falling"
    } else {
        return;
    };
    {
        let mut carry = CARRY.lock();
        let Some(carry) = carry.as_mut() else {
            return;
        };
        if std::mem::replace(&mut carry.steering.unsteered_rise_noted, true) {
            return;
        }
    }
    tracing::info!(
        target: "controllers",
        state,
        rising_mps,
        upward_decel_mps2 = fall.upward_decel_mps2,
        "air: the carried fall rose outside the fall steering, so the upward deceleration applied"
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings() -> CharacterAirMovementSettings {
        // SAFETY: a plain block of numbers, for which all zeroes is a value.
        let mut settings: CharacterAirMovementSettings = unsafe { std::mem::zeroed() };
        settings.m_MaxVelocity = 20.0;
        settings.m_MaxVelocityXZ = 15.0;
        settings.m_DragX = [1.0, 2.0, 3.0];
        settings.m_DragY = [0.5, 0.5, 0.5];
        settings.m_DragZ = [2.0, 2.0, 4.0];
        settings
    }

    #[test]
    fn the_carry_raises_the_cap_and_lets_the_drag_ease_in() {
        let carried = Carried {
            cap_mps: 30.0,
            drag_share: 0.25,
            log: false,
        };
        let out = carried.apply(settings());
        assert_eq!((out.m_MaxVelocity, out.m_MaxVelocityXZ), (30.0, 30.0));
        assert_eq!(out.m_DragX, [0.25, 0.5, 0.75]);
        assert_eq!(out.m_DragZ, [0.5, 0.5, 1.0]);
        // A cap below the game's leaves the game's, while the drag still eases in.
        let late = Carried {
            cap_mps: 5.0,
            drag_share: 0.5,
            ..carried
        };
        let out = late.apply(settings());
        assert_eq!((out.m_MaxVelocity, out.m_MaxVelocityXZ), (20.0, 15.0));
        assert_eq!(out.m_DragY, [0.25, 0.25, 0.25]);
    }

    const DT: f32 = 1.0 / 60.0;

    fn steer() -> AirSteerTuning {
        AirSteerTuning {
            turn_deg_s: 45.0,
            accel_mps2: 2.0,
            decel_mps2: 6.0,
        }
    }

    /// `velocity` bent by a held `stick` for `seconds`.
    fn held(mut velocity: Vec2, stick: Vec2, seconds: f32) -> Vec2 {
        for _ in 0..(seconds / DT).round() as u32 {
            velocity = bend(velocity, stick, DT, &steer());
        }
        velocity
    }

    fn close(a: f32, b: f32, within: f32) -> bool {
        (a - b).abs() <= within
    }

    #[test]
    fn the_stick_at_rest_keeps_the_carried_velocity() {
        let velocity = Vec2::new(27.6, -13.6);
        assert_eq!(bend(velocity, Vec2::ZERO, DT, &steer()), velocity);
        assert_eq!(held(velocity, Vec2::ZERO, 1.5), velocity);
    }

    #[test]
    fn a_forward_push_adds_a_little_speed_and_never_cuts_it() {
        let velocity = Vec2::new(31.0, 0.0);
        let out = held(velocity, Vec2::X, 1.0);
        // The game's fall steering would cut this to its top speed in one update; the carry adds
        // the push's speed along the path instead.
        assert!(close(out.length(), 33.0, 0.01), "{out}");
        assert!(close(out.y, 0.0, 1e-4), "{out}");
    }

    #[test]
    fn a_sideways_push_turns_the_path_toward_the_stick_and_keeps_its_speed() {
        let velocity = Vec2::new(30.0, 0.0);
        let one = bend(velocity, Vec2::Y, DT, &steer());
        let turned = degrees_between(Vec2::X, one);
        assert!(close(turned, 45.0 * DT, 1e-3), "{turned}");
        assert!(close(one.length(), 30.0, 1e-3), "{one}");
        // Held, the path eases onto the stick's direction without passing it, and the speed only
        // grows as the stick comes to point along it.
        let mut path = velocity;
        let mut previous = 90.0;
        for _ in 0..(10.0 / DT) as u32 {
            path = bend(path, Vec2::Y, DT, &steer());
            let apart = degrees_between(path, Vec2::Y);
            assert!(
                (0.0..=previous).contains(&apart),
                "{apart} after {previous}"
            );
            assert!(path.length() >= 30.0 - 1e-3, "{path}");
            previous = apart;
        }
        assert!(previous < 15.0, "{previous}");
    }

    #[test]
    fn a_push_to_the_other_side_turns_the_other_way() {
        let left = bend(Vec2::new(30.0, 0.0), Vec2::NEG_Y, DT, &steer());
        assert!(left.y < 0.0, "{left}");
    }

    #[test]
    fn a_partial_push_turns_and_adds_in_proportion() {
        let velocity = Vec2::new(30.0, 0.0);
        let full = degrees_between(Vec2::X, bend(velocity, Vec2::Y, DT, &steer()));
        let half = degrees_between(Vec2::X, bend(velocity, Vec2::Y * 0.5, DT, &steer()));
        assert!(close(half, full / 2.0, 1e-5), "{half} {full}");
        let added = held(velocity, Vec2::X * 0.5, 1.0).length() - 30.0;
        assert!(close(added, 1.0, 0.01), "{added}");
    }

    #[test]
    fn a_back_push_sheds_speed_without_turning() {
        let velocity = Vec2::new(30.0, 0.0);
        let out = held(velocity, Vec2::NEG_X, 1.0);
        assert!(close(out.x, 24.0, 0.01), "{out}");
        assert!(close(out.y, 0.0, 1e-4), "{out}");
        // Held past the stop, which takes five seconds at the shed rate, it starts the fall
        // backward at the forward rate, never through a negative speed.
        let out = held(velocity, Vec2::NEG_X, 6.0);
        assert!(close(out.x, -2.0, 0.05), "{out}");
        assert!(close(out.y, 0.0, 1e-4), "{out}");
    }

    #[test]
    fn a_fall_with_no_horizontal_speed_starts_along_the_stick() {
        let out = bend(Vec2::ZERO, Vec2::new(0.6, 0.8), 0.5, &steer());
        assert!(close(out.x, 0.6, 1e-5) && close(out.y, 0.8, 1e-5), "{out}");
    }

    #[test]
    fn a_step_with_no_time_or_a_broken_velocity_changes_nothing() {
        let velocity = Vec2::new(10.0, 5.0);
        assert_eq!(bend(velocity, Vec2::Y, 0.0, &steer()), velocity);
        assert_eq!(bend(velocity, Vec2::Y, f32::NAN, &steer()), velocity);
        let broken = Vec2::new(f32::NAN, 1.0);
        assert!(bend(broken, Vec2::Y, DT, &steer()).x.is_nan());
    }

    #[test]
    fn the_stick_maps_onto_the_circle_and_the_view_as_the_game_maps_it() {
        assert_eq!(stick_on_circle(1.0, 0.0), Vec2::X);
        assert_eq!(stick_on_circle(0.0, -1.0), Vec2::NEG_Y);
        assert!(close(stick_on_circle(1.0, 1.0).length(), 1.0, 1e-6));
        // A view along negative z: forward is negative z and right positive x.
        let ahead = Vec2::NEG_Y;
        assert_eq!(stick_in_world(Vec2::Y, ahead), Vec2::NEG_Y);
        assert_eq!(stick_in_world(Vec2::X, ahead), Vec2::X);
        // A view along positive x: right is positive z.
        assert_eq!(stick_in_world(Vec2::X, Vec2::X), Vec2::Y);
        let diagonal = stick_in_world(Vec2::new(0.6, 0.8), Vec2::X);
        assert!(close(diagonal.length(), 1.0, 1e-6), "{diagonal}");
    }

    #[test]
    fn a_rising_fall_keeps_its_climb_through_the_upward_deceleration() {
        let decel = 9.0;
        let step = carried_step(Vec3::new(20.0, 5.0, 0.0), Vec2::ZERO, DT, decel, &steer());
        assert!(close(step.climb_kept_mps, decel * DT, 1e-6));
        // The air physics then takes its deceleration from the rising speed, leaving the climb.
        let after = step.velocity.y - decel * DT;
        assert!(close(after, 5.0, 1e-5), "{after}");
        assert_eq!(step.velocity.x, 20.0);
        // A falling speed loses nothing to it, so nothing is added.
        assert_eq!(climb_kept(-3.0, DT, decel), 0.0);
        assert_eq!(climb_kept(0.0, DT, decel), 0.0);
        assert_eq!(climb_kept(5.0, DT, 0.0), 0.0);
        assert_eq!(climb_kept(5.0, DT, f32::INFINITY), 0.0);
    }

    #[test]
    fn the_steered_velocity_goes_back_as_a_direction_and_a_speed() {
        let (direction, speed) = split(Vec3::new(3.0, 0.0, 4.0));
        assert_eq!((direction, speed), (Vec3::new(0.6, 0.0, 0.8), 5.0));
        assert_eq!(split(Vec3::ZERO), (Vec3::ZERO, 0.0));
    }
}
