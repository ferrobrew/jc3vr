//! The on-foot locomotion task detours: the task counters, the jump's aim-facing suppression, the
//! idle fidget hold, the fall steering, the orientation, displacement, start, and speed overrides
//! that pin the body to the camera or the headpose's heading, and the eased speed of the walk on a
//! vehicle's roof. The speed target's detour ([`crate::hooks::input::target_speeds`]) rides in this
//! library.
//!
//! The on-foot locomotion tasks choose between run/steer (the body rotates toward the movement
//! direction) and aim-relative strafe (the body faces the aim reference, the directional keys
//! strafe) by reading [`Character::m_AimFlags`] -- the same flags that drive the weapon raise, the
//! reticle, and auto-aim -- so the overrides here act on the orientation and displacement
//! evaluators rather than on the flags.

use std::{cell::Cell, ffi::c_void};

use detours_macro::detour;
use jc3gi::{
    blackboard::{ObjectBlackboard, PersistenceType},
    camera::game_camera_manager::GameCameraManager,
    character::character::{AimState, Character},
    input::{
        input_action_map::{Action, LocalPlayerActionMap},
        locomotion::{CharacterMovementSettings, get_NCharacter_ActMoveNoAim},
    },
    state::StateContext,
    types::math::{Matrix4, Vector3},
};
use jc3vr_view::headpose::{HeadMode, LatchState};
use parking_lot::Mutex;
use re_utilities::hook_library::HookLibrary;

use crate::{
    controllers::{
        acts::{ActId, Guard, Owner, flush, submit},
        body_frame,
    },
    hooks::input::{
        backward_cap, target_speeds,
        tuning::{INPUT_HOOKS, RoofTuning},
    },
};

pub fn hook_library() -> HookLibrary {
    HookLibrary::new()
        .with_static_binder(&INPUT_LOCO_MOVE_TASK_UPDATE_BINDER)
        .with_static_binder(&INPUT_LOCO_AIM_RELATIVE_TASK_UPDATE_BINDER)
        .with_static_binder(&MOVEMENT_JUMP_TASK_UPDATE_BINDER)
        .with_static_binder(&INPUT_LOCO_IDLE_TASK_UPDATE_BINDER)
        .with_static_binder(&UPDATE_FALL_STEERING_BINDER)
        .with_static_binder(&EVALUATE_CHARACTER_ORIENTATION_BINDER)
        .with_static_binder(&EVALUATE_CHARACTER_ORIENTATION_MS_BINDER)
        .with_static_binder(&EVALUATE_CHARACTER_DISPLACEMENT_BINDER)
        .with_static_binder(&SETUP_TARGET_DIR_BINDER)
        .with_static_binder(&QUEUE_STARTS_BINDER)
        .with_static_binder(&EVALUATE_CHARACTER_SPEED_BINDER)
        .with_static_binder(&GET_AIM_MOVE_ANGLE_BINDER)
        .with_static_binder(&MOVEMENT_STUNTING_TASK_UPDATE_BINDER)
        .with_static_binder(&target_speeds::SETUP_TARGET_SPEEDS_BINDER)
}

/// A speed eased toward a target at an acceleration and a deceleration, as the physics proxy eases
/// Rico's movement on the ground. Pure.
#[derive(Debug, Copy, Clone, PartialEq, Default)]
pub(crate) struct SpeedRamp {
    speed: f32,
}

impl SpeedRamp {
    /// Move toward `target` over `dt` seconds by no more than `tuning.accel_mps2` up or
    /// `tuning.decel_mps2` down, and return the speed. A target or time step that is not finite
    /// counts as zero.
    pub(crate) fn step(&mut self, target: f32, dt: f32, tuning: &RoofTuning) -> f32 {
        let target = if target.is_finite() {
            target.max(0.0)
        } else {
            0.0
        };
        let dt = if dt.is_finite() { dt.max(0.0) } else { 0.0 };
        self.speed = if target >= self.speed {
            (self.speed + tuning.accel_mps2 * dt).min(target)
        } else {
            (self.speed - tuning.decel_mps2 * dt).max(target)
        };
        self.speed
    }

    /// Stand still: the next step starts from a stand.
    pub(crate) fn stop(&mut self) {
        self.speed = 0.0;
    }
}

jc3vr_core::counters! {
    /// The locomotion hooks' counts for the debug UI, so the hooks' liveness and the overrides'
    /// activity are visible in-game.
    pub struct LocomotionCounters => LocomotionCounts {
        /// How often the move task ran.
        move_tasks,
        /// How often the aim-relative task ran.
        aim_relative_tasks,
        /// How often the orientation executor was forced into face-dir tracking.
        face_camera,
        /// How often the slide task ran.
        slides,
        /// How often a start was skipped.
        skipped_starts,
        /// How often the instant speed was floored.
        instant_speed_floors,
        /// How often the walk on a vehicle's roof had its speed eased.
        roof_ramps,
    }
}

pub static LOCOMOTION_COUNTS: LocomotionCounters = LocomotionCounters::new();

#[detour(
    address = jc3gi::input::locomotion::NStateTask_InputLocoMoveTask::Update_ADDRESS
)]
fn input_loco_move_task_update(ctx: *mut StateContext, p1: *mut c_void, p2: *mut c_void) {
    LOCOMOTION_COUNTS.move_tasks.bump();
    INPUT_LOCO_MOVE_TASK_UPDATE.get().unwrap().call(ctx, p1, p2);
}

#[detour(
    address = jc3gi::input::locomotion::NStateTask_InputLocoAimRelativeTask::Update_ADDRESS
)]
fn input_loco_aim_relative_task_update(ctx: *mut StateContext, p1: *mut c_void, p2: *mut c_void) {
    LOCOMOTION_COUNTS.aim_relative_tasks.bump();
    INPUT_LOCO_AIM_RELATIVE_TASK_UPDATE
        .get()
        .unwrap()
        .call(ctx, p1, p2);
}

/// The airborne (jump) actuator. Its aim-target-facing branch turns the body toward the weapon-aim
/// target while [`AimState::m_AimingWeapon`] is set, and in VR that target follows the HMD gaze, so a
/// head turn yaws the body mid-jump with no stick input. While the head is decoupled (the VR source),
/// clear the aim bit around the update for the local player so the jump takes its non-aiming fallback
/// (current forward plus the stick-gated steer). Restored immediately; the character updates on its own worker thread, so the
/// temporary clear is invisible to the aim system. Passes straight through off the VR source or for
/// a non-local character.
#[detour(
    address = jc3gi::input::locomotion::NStateTask_MovementJumpTask::Update_ADDRESS
)]
fn movement_jump_task_update(ctx: *mut StateContext, p1: *mut c_void, p2: *mut c_void) {
    let character = unsafe { character_from_context(ctx) }
        .filter(|c| c.m_IsLocalCharacter && head_decoupled(c));
    // Clear the weapon-aim bit around the update so its aim-target-facing branch takes the
    // non-aiming fallback. This covers only the aim-target facing path; the stick-gated air-steer
    // is handled separately in `update_fall_steering`.
    match character {
        Some(character) => {
            let saved = character.m_AimFlags;
            let mut cleared = saved;
            cleared.remove(AimState::m_AimingWeapon);
            character.m_AimFlags = cleared;
            MOVEMENT_JUMP_TASK_UPDATE.get().unwrap().call(ctx, p1, p2);
            character.m_AimFlags = saved;
        }
        None => MOVEMENT_JUMP_TASK_UPDATE.get().unwrap().call(ctx, p1, p2),
    }
}

/// The value the idle-fidget countdown ([`Character::m_IdleFidgetTimer`]) is held at while
/// suppression is on: large enough that the task's per-frame decrement never brings it below zero
/// within a frame.
const IDLE_FIDGET_TIMER_HOLD: f32 = 3600.0;

/// Suppress the periodic idle fidget for the local player. The idle task queues `ACT_TO_IDLE_ONE_OFF`
/// -- and returns early, *before* its walk/start-act queuing -- once
/// [`Character::m_IdleFidgetTimer`] drops below zero. Swallowing the act alone leaves the countdown
/// negative forever, so the
/// task keeps hitting that early return and stops queuing movement animations while idle. Instead,
/// force the countdown positive before the update runs: the one-off branch is never taken, so Rico
/// neither fidgets nor loses his walk animations, while NPCs keep their fidgets. The fidget reads as
/// the body drifting on its own under a head the HMD drives (issue #33). Passes straight through for
/// a non-local character.
#[detour(address = jc3gi::input::locomotion::NStateTask_InputLocoIdleTask::Update_ADDRESS)]
fn input_loco_idle_task_update(ctx: *mut StateContext, p1: *mut c_void, p2: *mut c_void) {
    if let Some(character) = unsafe { character_from_context(ctx) }
        && character.m_IsLocalCharacter
    {
        character.m_IdleFidgetTimer = IDLE_FIDGET_TIMER_HOLD;
    }
    INPUT_LOCO_IDLE_TASK_UPDATE.get().unwrap().call(ctx, p1, p2);
}

/// Hold the local player's body facing straight while airborne under VR. `UpdateFallSteering`
/// overwrites `out_facing` with a camera-relative steer direction under meaningful stick input, and
/// in VR the camera follows the HMD, so pushing to move while turning the head yaws the body
/// mid-jump. After the original runs, restore `out_facing` to the character's current world-forward
/// (`-m_WorldMatrixT1` third basis row -- the same value the function uses as its no-steer default)
/// for the local player while the head is decoupled, leaving the steered velocity
/// (`out_velocity_norm` / `out_speed`) untouched so the stick still moves the body without turning
/// it. While a grapple release's speed is carried through the fall's air physics, the carried
/// fall's steering replaces the steered velocity first
/// ([`crate::hooks::input::air::steer_carried_fall`]). Governs the whole airborne arc: the jump
/// ascent calls this directly, the fall via `NAirMovement::UpdateAirPhysics`. NPCs and the
/// flatscreen / non-decoupled player pass through.
#[detour(address = jc3gi::input::locomotion::UpdateFallSteering_ADDRESS)]
fn update_fall_steering(
    character: *mut Character,
    dt: f32,
    tuning: *const c_void,
    processed_velocity: *const Vector3,
    out_facing: *mut Vector3,
    out_velocity_norm: *mut Vector3,
    out_speed: *mut f32,
) -> *mut Vector3 {
    let result = UPDATE_FALL_STEERING.get().unwrap().call(
        character,
        dt,
        tuning,
        processed_velocity,
        out_facing,
        out_velocity_norm,
        out_speed,
    );
    // SAFETY: the steering's own arguments, live for its call, on the thread that made it.
    unsafe {
        crate::hooks::input::air::steer_carried_fall(
            dt,
            processed_velocity,
            out_velocity_norm,
            out_speed,
        )
    };
    let hold_straight =
        unsafe { character.as_ref() }.is_some_and(|c| c.m_IsLocalCharacter && head_decoupled(c));
    if hold_straight && !out_facing.is_null() {
        let forward = -glam::Mat4::from(unsafe { (*character).m_WorldMatrixT1 })
            .z_axis
            .truncate();
        unsafe {
            (*out_facing).data = [forward.x, forward.y, forward.z];
        }
    }
    result
}

/// Recover the [`Character`] from a state-task context's [`StateContext::m_User`], the way the
/// character tasks do. The game's `IsType` test against `Character::TYPE_ID` is not replicated: the
/// hooked tasks only run on character state machines.
///
/// # Safety
///
/// `ctx` must be a live state-task context of a character's state machine.
pub unsafe fn character_from_context(ctx: *mut StateContext) -> Option<&'static mut Character> {
    unsafe {
        let game_object = (*ctx).m_User;
        if game_object.is_null() {
            return None;
        }
        (game_object.byte_sub(Character::GAME_OBJECT_BASE_OFFSET as usize) as *mut Character)
            .as_mut()
    }
}

#[detour(
    address = jc3gi::input::locomotion::NStateTask_LocoUtil::EvaluateCharacterOrientation_ADDRESS
)]
fn evaluate_character_orientation(
    out: *mut Matrix4,
    character: *mut Character,
    track_face_dir: bool,
    snap_to_face_dir: bool,
    wait_for_blend: bool,
    max_step_deg: f32,
    dt: f32,
) -> *mut Matrix4 {
    let (track_face_dir, max_step_deg) = force_face_camera(character, track_face_dir, max_step_deg);
    EVALUATE_CHARACTER_ORIENTATION.get().unwrap().call(
        out,
        character,
        track_face_dir,
        snap_to_face_dir,
        wait_for_blend,
        max_step_deg,
        dt,
    )
}

#[detour(
    address = jc3gi::input::locomotion::NStateTask_LocoUtil::EvaluateCharacterOrientationMS_ADDRESS
)]
fn evaluate_character_orientation_ms(
    out: *mut Matrix4,
    character: *mut Character,
    track_face_dir: bool,
    snap_to_face_dir: bool,
    max_step_deg: f32,
    dt: f32,
) -> *mut Matrix4 {
    let (track_face_dir, max_step_deg) = force_face_camera(character, track_face_dir, max_step_deg);
    EVALUATE_CHARACTER_ORIENTATION_MS.get().unwrap().call(
        out,
        character,
        track_face_dir,
        snap_to_face_dir,
        max_step_deg,
        dt,
    )
}

/// The heading half of FPS movement: for the local player, write the camera's ground-plane forward
/// to the target-face-dir blackboard value and force the orientation executor's tracking mode with
/// the input tuning's `locomotion.turn_step_deg`. Everything else (NPCs, toggle off, no camera)
/// passes through untouched. The step is positive because the executor divides by it.
///
/// The pin applies whatever the input direction, idle or moving, so turning the camera turns the
/// body and the slide strafe moves the body along lateral and backward input.
///
/// The headpose sim layers on top: its latch target takes priority over the camera pin (the body
/// follows the head once past the latch threshold), and while the head is decoupled on foot (idle,
/// not really aiming), the executor is forced *out* of face-dir tracking entirely — the
/// aim-relative family otherwise tracks the game's own face dir, which derives from the aim
/// reference (the head), turning the body with the head regardless of the pin.
fn force_face_camera(
    character: *mut Character,
    track_face_dir: bool,
    max_step_deg: f32,
) -> (bool, f32) {
    let passthrough = (track_face_dir, max_step_deg);
    let Some(character) = (unsafe { character.as_mut() }).filter(|c| c.m_IsLocalCharacter) else {
        return passthrough;
    };
    // The liveness and snapshot run before any config gating: the headpose sim's mode detection
    // and the Game tab readout must see every on-foot frame.
    body_frame::mark_on_foot_evaluated();
    capture_snapshot(character);

    let blackboard = character_blackboard(character);

    // Steer the body toward the headpose's requested heading, if any: the flatscreen sim's
    // head-follow latch target, or the VR source's look-driven body yaw. This reuses the pin's turn
    // step as the turn rate, and the requested heading takes priority over strafe, so the native
    // turn-toward-movement never fights it (which is what let backpedaling tank-turn the body in
    // VR).
    if let Some(face_dir) = jc3vr_view::headpose::body_yaw_target() {
        unsafe {
            let value = Vector3 {
                data: [face_dir.x, face_dir.y, face_dir.z],
            };
            (*blackboard).SetVector3(
                ObjectBlackboard::TARGET_FACE_DIR_ID,
                &value,
                PersistenceType::PERSISTENCE_LOCAL_FRAME,
                std::ptr::null(),
            );
        }
        LOCOMOTION_COUNTS.face_camera.bump();
        return (true, INPUT_HOOKS.get().locomotion.turn_step_deg);
    }

    // While the head is decoupled, force the executor *out* of face-dir tracking rather than
    // passing through: in the aim-relative family the game itself passes track_face_dir with its
    // own blackboard face dir, which derives from the aim reference — the head — so a passthrough
    // still yaws the body with the head continuously. The act-level suppression in
    // [`get_aim_move_angle`] stops the turn *acts*; this stops the executor's continuous yaw.
    // Applies like the latch.
    if head_decoupled(character) {
        return (false, max_step_deg);
    }

    let Some(face_dir) = camera_ground_forward() else {
        return passthrough;
    };

    // With the headpose active, idle reaches here only when really aiming (the decoupled-idle case
    // returned above), and the camera forward is the head forward, which is exactly the
    // aim-tracking behavior.
    unsafe {
        let value = Vector3 {
            data: [face_dir.x, face_dir.y, face_dir.z],
        };
        (*blackboard).SetVector3(
            ObjectBlackboard::TARGET_FACE_DIR_ID,
            &value,
            PersistenceType::PERSISTENCE_LOCAL_FRAME,
            std::ptr::null(),
        );
    }
    LOCOMOTION_COUNTS.face_camera.bump();
    (true, INPUT_HOOKS.get().locomotion.turn_step_deg)
}

/// Whether the body must not chase the head this frame — so both the orientation executor's face-dir
/// tracking and the aim-relative turn acts are suppressed. On foot with the headpose active.
///
/// Under the **VR source** this is *always* true on foot: the HMD owns the head and the stick owns
/// the body, so the body must never turn toward the head — moving, aiming, or idle. The
/// body-relative pose composition (`body × cockpit`) makes any body-follow of the head a runaway
/// feedback loop; idle it spins in place, and walking it spins in circles. (The sim's latch state is
/// not even updated while VR publishes, so the flatscreen conditions below cannot be consulted.)
///
/// Under the **flatscreen sim** it is the decoupled-idle-not-aiming state: the latch owns body
/// turning past its threshold, and while idle within the cone the head moves freely, so the body is
/// held only in that specific window.
pub fn head_decoupled(character: &Character) -> bool {
    if !jc3vr_view::headpose::is_active() {
        return false;
    }
    // Under the VR source the HMD owns the head and the stick owns the body in *every* mode -- on
    // foot, airborne (a jump), hanging from a tether under a helicopter, or in a vehicle -- so the
    // body must never turn toward the head. Gating this on `OnFoot` (as the flatscreen branch below
    // must, since there the head *is* the mouse-look that should turn the body) would let the
    // native aim-turn drag the body around whenever the mode detector falls out of `OnFoot`: the
    // yaw kick on jumping and the head-driven body spin while dangling from a helicopter both land
    // in `Other`.
    if jc3vr_view::headpose::source() == jc3vr_view::headpose::Source::Vr {
        return true;
    }
    if jc3vr_view::headpose::head_mode() != HeadMode::OnFoot {
        return false;
    }
    jc3vr_view::headpose::latch_state() == LatchState::Decoupled
        && !character
            .m_AimFlags
            .intersects(AimState::m_AimingWeapon | AimState::m_AimingGrapple)
        && !move_input_magnitude()
            .is_some_and(|magnitude| magnitude >= INPUT_HOOKS.get().locomotion.input_deadzone)
}

fn character_blackboard(character: &mut Character) -> *mut ObjectBlackboard {
    &raw mut character.m_Blackboard
}

/// The current move direction on the ground plane, or `None` while idle (no meaningful input) or
/// when the blackboard value is absent -- both of which the pin treats as "apply".
fn read_move_dir(blackboard: *mut ObjectBlackboard) -> Option<glam::Vec3> {
    let mut value = Vector3::default();
    unsafe {
        if !(*blackboard).GetVector3(ObjectBlackboard::MOVE_DIR_ID, &mut value) {
            return None;
        }
    }
    let flat = glam::Vec3::new(value.data[0], 0.0, value.data[2]);
    let threshold = INPUT_HOOKS.get().locomotion.move_dir_idle_threshold;
    (flat.length_squared() > threshold * threshold).then(|| flat.normalize())
}

/// The camera's forward on the ground plane, from the same input matrix the game uses to make the
/// move direction camera-relative (its negated third row is camera-forward; see
/// `NStateTask_InputLocoSetTargetDirTask::SetupTargetDir`). `None` when the camera manager is
/// absent or the camera looks straight up or down.
fn camera_ground_forward() -> Option<glam::Vec3> {
    unsafe {
        let camera_manager = GameCameraManager::get()?;
        let mut matrix = Matrix4::default();
        camera_manager.GetInputMatrix(&mut matrix);
        let forward = -glam::Mat4::from(matrix).z_axis.truncate();
        let flat = glam::Vec3::new(forward.x, 0.0, forward.z);
        (flat.length_squared() > 1e-4).then(|| flat.normalize())
    }
}

/// The local player's current move direction for the slide override: the *real* input direction
/// captured by the [`setup_target_dir`] detour before it spoofs the blackboard. `None` when the
/// slide is inactive (toggle off, no input, really aiming, or not on foot this frame).
fn slide_move_dir(character: *mut Character) -> Option<glam::Vec3> {
    if !(unsafe { character.as_ref() }).is_some_and(|c| c.m_IsLocalCharacter) {
        return None;
    }
    *REAL_MOVE_DIR.lock()
}

/// The real (pre-spoof) camera-relative move direction for the local player this frame, captured
/// by [`setup_target_dir`]; `None` whenever the slide is inactive.
static REAL_MOVE_DIR: Mutex<Option<glam::Vec3>> = Mutex::new(None);

/// The magnitude of the current movement input, read from the local player's action-map effectors
/// (the same slots `SetupTargetDir` reads). The move-dir blackboard cannot supply this --
/// `SetupTargetDir` re-writes the previous direction below the deadzone, so the blackboard
/// direction is always a unit vector and carries no held/released information.
fn move_input_magnitude() -> Option<f32> {
    move_stick().map(|stick| stick.length())
}

/// The move stick as the local player's action map holds it, `(right, forward)`.
pub(crate) fn move_stick() -> Option<glam::Vec2> {
    unsafe {
        let map = LocalPlayerActionMap::get()?;
        let mut value = |action: Action| {
            map.GetActionEffector(action)
                .as_ref()
                .map_or(0.0, |effector| effector.m_Value)
        };
        let x = value(Action::MOVE_RIGHT) - value(Action::MOVE_LEFT);
        let y = value(Action::MOVE_FORWARD) - value(Action::MOVE_BACKWARD);
        Some(glam::Vec2::new(x, y))
    }
}

/// The source-level fix for the animation war a downstream slide would fight: while sliding,
/// overwrite the freshly written blackboard move direction with camera-forward, so every consumer
/// in the input-task layer -- act selection, starts, stops, plant-and-turns, rotate-on-spot --
/// natively behaves as if the player were moving forward: calm forward locomotion, no turn acts to
/// cancel, no start resistance. The *real* input direction is captured first and consumed only by
/// the displacement override, which is where the actual movement direction is decided. Skipped
/// while really aiming, so the native aim-strafe (which needs the true direction for its
/// directional legs) is untouched.
#[detour(
    address = jc3gi::input::locomotion::NStateTask_InputLocoSetTargetDirTask::SetupTargetDir_ADDRESS
)]
fn setup_target_dir(character: *mut Character, target_dir: *mut c_void, props: *mut c_void) -> f64 {
    let result = SETUP_TARGET_DIR
        .get()
        .unwrap()
        .call(character, target_dir, props);

    // `SetupTargetDir`'s `this` is the character (see the pyxis def); it only runs for the local
    // player's on-foot input states.
    let eligible = (unsafe { character.as_ref() }).is_some_and(|c| {
        c.m_IsLocalCharacter
            && !c
                .m_AimFlags
                .intersects(AimState::m_AimingWeapon | AimState::m_AimingGrapple)
    }) && move_input_magnitude()
        .is_some_and(|magnitude| magnitude >= INPUT_HOOKS.get().locomotion.input_deadzone);

    let mut real_dir = None;
    if eligible && let Some(character) = unsafe { character.as_mut() } {
        let blackboard = character_blackboard(character);
        real_dir = read_move_dir(blackboard);
        if let Some(spoof) = camera_ground_forward() {
            let value = Vector3 {
                data: [spoof.x, 0.0, spoof.z],
            };
            unsafe {
                (*blackboard).SetVector3(
                    ObjectBlackboard::MOVE_DIR_ID,
                    &value,
                    PersistenceType::PERSISTENCE_LOCAL_FRAME,
                    std::ptr::null(),
                );
            }
        }
    }
    *REAL_MOVE_DIR.lock() = real_dir;

    result
}

/// While sliding, replace the directional run-start (wind-up) acts with the plain forward move
/// act, so the legs pop straight into the run cycle. The start clips' lean reads poorly from a
/// first-person viewpoint, and their ramping root velocity is the on-foot acceleration (see
/// [`evaluate_character_speed`]). Guarded by the game's own act pre-flight
/// (`AnimatedModel::TryAct`) in the act arbiter's flush (`controllers::acts`), exactly as the
/// game's dispatchers guard their queues: when the animation state machine will not accept the move
/// act from the current state, the native starts run instead.
#[detour(address = jc3gi::input::locomotion::NStateTask_LocoUtil::QueueStarts_ADDRESS)]
fn queue_starts(
    character: *mut Character,
    settings: *const CharacterMovementSettings,
    speed: f32,
) -> bool {
    if slide_move_dir(character).is_some()
        && let Some(character) = unsafe { character.as_mut() }
    {
        let act = unsafe { *get_NCharacter_ActMoveNoAim() } as ActId;
        submit(Owner::SlideStart, act, Guard::PreFlight);
        // SAFETY: the task's character, on the thread running its state machines.
        if unsafe { flush(character) }.queued(Owner::SlideStart) {
            LOCOMOTION_COUNTS.skipped_starts.bump();
            return true;
        }
    }
    QUEUE_STARTS.get().unwrap().call(character, settings, speed)
}

/// While the headpose decouples the head from the body on foot (idle, unlatched, and not really
/// aiming), report the aim-move angle as zero. The aim-relative act dispatchers otherwise measure
/// the angle to the player's aim target — which follows the head through the `GetCameraMatrix`
/// override — and queue rotate-on-spot acts that turn the body toward the head long before the
/// latch engages. Zero reads as "already aligned", so no turn acts are queued and the body stays
/// put. When latched, really aiming, or moving, the original runs: the angle then points at the
/// head, and the game's own turn machinery performs the latch catch-up natively.
#[detour(address = jc3gi::input::locomotion::NStateTask_LocoUtil::GetAimMoveAngle_ADDRESS)]
fn get_aim_move_angle(character: *mut Character, move_dir: *const Vector3) -> f32 {
    if (unsafe { character.as_ref() }).is_some_and(|c| c.m_IsLocalCharacter && head_decoupled(c)) {
        return 0.0;
    }
    GET_AIM_MOVE_ANGLE.get().unwrap().call(character, move_dir)
}

/// While sliding, floor the movement speed to the blackboard target speed. The native speed
/// envelope is the magnitude of the animation's root velocity, so the start clips ramp the
/// character up from zero across the wind-up; flooring to the target makes the motion uniform
/// from the first frame. The slide engagement drops as soon as the input is released, so stops
/// keep the native decaying envelope.
///
/// On a vehicle's roof the speed is also eased ([`roof_speed`]): there the stunting task moves Rico
/// by the speed itself, which the physics proxy does not ease as it does on the ground.
#[detour(
    address = jc3gi::input::locomotion::NStateTask_LocoUtil::EvaluateCharacterSpeed_ADDRESS
)]
fn evaluate_character_speed(character: *mut Character, use_blackboard_override: bool) -> f32 {
    let speed = EVALUATE_CHARACTER_SPEED
        .get()
        .unwrap()
        .call(character, use_blackboard_override);
    let speed = floor_to_target(character, speed);
    if let Some((roof, dt)) = ROOF_TICK.with(Cell::get)
        && roof == character as usize
    {
        return roof_speed(character, speed, dt);
    }
    if (unsafe { character.as_ref() }).is_some_and(|c| c.m_IsLocalCharacter) {
        ROOF_RAMP.lock().stop();
    }
    speed
}

/// `speed` floored to the blackboard's target speed while sliding.
fn floor_to_target(character: *mut Character, speed: f32) -> f32 {
    if slide_move_dir(character).is_none() {
        return speed;
    }
    let Some(character) = (unsafe { character.as_mut() }) else {
        return speed;
    };
    let Some(target) = read_float(character_blackboard(character), ObjectBlackboard::SPEED_ID)
    else {
        return speed;
    };
    if target > speed {
        LOCOMOTION_COUNTS.instant_speed_floors.bump();
        target
    } else {
        speed
    }
}

/// The local player's speed on a vehicle's roof, eased toward `speed` while the stick is pushed and
/// toward a stand once it is released, at the input tuning's `roof` rates, over the task's time
/// step `dt`. On the ground the physics proxy eases Rico's velocity toward the speed the movement
/// task asks for, so his starts ramp up and his stops run down; on a roof the stunting task moves
/// him by the speed itself, and the game's own speed is either its roof walk or nothing, so
/// without the ramp he starts and stops dead, and keeps walking at full speed until the stop clip
/// begins.
///
/// The stunting task stands Rico still whenever the speed target reads zero, whatever this returns
/// ([`NStateTask_MovementStuntingTask::Update`](jc3gi::input::locomotion::NStateTask_MovementStuntingTask::Update)),
/// so the ramp stops with it.
///
/// The roof's clips are the on-foot ones, so the speed is held to the backward cap as on the
/// ground ([`backward_cap::capped_on_roof`]) before it is eased.
fn roof_speed(character: *mut Character, speed: f32, dt: f32) -> f32 {
    let Some(character) = (unsafe { character.as_mut() }) else {
        return speed;
    };
    let tuning = INPUT_HOOKS.get();
    let mut ramp = ROOF_RAMP.lock();
    if read_float(character_blackboard(character), ObjectBlackboard::SPEED_ID) == Some(0.0) {
        ramp.stop();
        return speed;
    }
    let moving = move_input_magnitude()
        .is_some_and(|magnitude| magnitude >= tuning.locomotion.input_deadzone);
    LOCOMOTION_COUNTS.roof_ramps.bump();
    let speed = if moving {
        // SAFETY: the stunting task's local character, on the thread running it.
        unsafe { backward_cap::capped_on_roof(character, speed) }
    } else {
        0.0
    };
    ramp.step(speed, dt, &tuning.roof)
}

/// The local player's eased speed on a vehicle's roof, stopped whenever his speed is evaluated
/// anywhere else.
static ROOF_RAMP: Mutex<SpeedRamp> = Mutex::new(SpeedRamp { speed: 0.0 });

thread_local! {
    /// The local player and the time step of the stunting task running on this thread, while it
    /// runs ([`movement_stunting_task_update`]).
    static ROOF_TICK: Cell<Option<(usize, f32)>> = const { Cell::new(None) };
}

/// The stunting task, which moves a character over a vehicle's stunt area. While it runs for the
/// local player, the speed it evaluates is eased ([`roof_speed`]).
#[detour(
    address = jc3gi::input::locomotion::NStateTask_MovementStuntingTask::Update_ADDRESS
)]
fn movement_stunting_task_update(ctx: *mut StateContext, p1: *mut c_void, p2: *mut c_void) {
    let local = unsafe { character_from_context(ctx) }
        .filter(|c| c.m_IsLocalCharacter)
        .map(|c| std::ptr::from_mut(c) as usize);
    let dt = unsafe { ctx.as_ref() }.map_or(0.0, |ctx| ctx.m_Dt);
    let previous = ROOF_TICK.with(|tick| tick.replace(local.map(|c| (c, dt))));
    MOVEMENT_STUNTING_TASK_UPDATE
        .get()
        .unwrap()
        .call(ctx, p1, p2);
    ROOF_TICK.with(|tick| tick.set(previous));
}

// The parameter list is the game function's ABI, not a designable API, so the parameter-struct
// convention cannot apply -- the game calls this signature.
#[expect(clippy::too_many_arguments)]
#[detour(
    address = jc3gi::input::locomotion::NStateTask_LocoUtil::EvaluateCharacterDisplacement_ADDRESS
)]
fn evaluate_character_displacement(
    character: *mut Character,
    orientation: *const Matrix4,
    p3: bool,
    p4: bool,
    p5: bool,
    p6: f32,
    out_secondary: *mut Vector3,
    out_direction: *mut Vector3,
) {
    EVALUATE_CHARACTER_DISPLACEMENT.get().unwrap().call(
        character,
        orientation,
        p3,
        p4,
        p5,
        p6,
        out_secondary,
        out_direction,
    );

    // Redirect the movement along the input direction: the movement task normalizes this vector
    // and scales it by the native speed, so replacing the direction slides the character where the
    // input points while the legs play whatever the animation state machine chose. The animation
    // root motion's slope-following Y is dropped; the physics step reconciles the ground contact.
    //
    // The direction is consumed in the *character's* frame, not world space (established in-game:
    // a world-space write slid in facing-dependent directions, correct at exactly one body yaw),
    // so bring the world move direction into the frame of the orientation matrix the game passed
    // in.
    if let Some(move_dir) = slide_move_dir(character)
        && let Some(out_direction) = unsafe { out_direction.as_mut() }
        && let Some(character) = unsafe { character.as_mut() }
    {
        // The world vector is needed for the slope path below.
        let world = glam::Vec3::new(move_dir.x, 0.0, move_dir.z);

        let (_, rotation, _) =
            unsafe { glam::Mat4::from(*orientation) }.to_scale_rotation_translation();
        let local = rotation.inverse() * world;
        out_direction.data = [local.x, 0.0, local.z];

        // The movement task discards `out_direction` when the constrained-ground blackboard value
        // is present (slopes): it blends `out_secondary` toward that value and rotates the result
        // into the local frame instead -- and the slope task derives the value from the *spoofed*
        // move dir, so on slopes every input walked camera-forward. Override both carriers with
        // the real world direction: the secondary output (the blend base) and, only when already
        // present, the blackboard value itself (writing it unconditionally would activate the
        // slope path on flat ground).
        let world_value = Vector3 {
            data: [world.x, 0.0, world.z],
        };
        if let Some(out_secondary) = unsafe { out_secondary.as_mut() } {
            *out_secondary = world_value;
        }
        let blackboard = character_blackboard(character);
        let mut existing = Vector3::default();
        unsafe {
            if (*blackboard).GetVector3(ObjectBlackboard::CONSTRAINED_DIR_ID, &mut existing) {
                (*blackboard).SetVector3(
                    ObjectBlackboard::CONSTRAINED_DIR_ID,
                    &world_value,
                    PersistenceType::PERSISTENCE_LOCAL_FRAME,
                    std::ptr::null(),
                );
            }
        }

        LOCOMOTION_COUNTS.slides.bump();
    }
}

fn read_float(blackboard: *mut ObjectBlackboard, id: u32) -> Option<f32> {
    let mut value = 0.0f32;
    unsafe { (*blackboard).GetFloat(id, &mut value) }.then_some(value)
}

/// A diagnostic snapshot of the local player's locomotion state, captured on the game thread (the
/// blackboard accessors return nothing when called from the render/UI thread) and stashed for the
/// Game tab. Every field is independently optional so a single absent value cannot hide the line.
/// The speed value is the input tasks' branch signal (`<= 0` routes into the stop acts) and the
/// prime suspect for backpedal misbehaviour.
#[derive(Clone, Copy, Default)]
pub struct BlackboardSnapshot {
    pub input_magnitude: Option<f32>,
    pub move_dir: Option<glam::Vec3>,
    pub speed: Option<f32>,
    pub aux_float: Option<f32>,
}

/// The last game-thread-captured snapshot, for the UI. `None` until the first capture.
static SNAPSHOT: Mutex<Option<BlackboardSnapshot>> = Mutex::new(None);

pub fn debug_blackboard_snapshot() -> Option<BlackboardSnapshot> {
    *SNAPSHOT.lock()
}

/// Capture the snapshot; called from the orientation-evaluator detour, which runs on the game
/// thread every frame the local player is on foot.
fn capture_snapshot(character: &mut Character) {
    let blackboard = character_blackboard(character);
    let mut move_dir = Vector3::default();
    let move_dir =
        unsafe { (*blackboard).GetVector3(ObjectBlackboard::MOVE_DIR_ID, &mut move_dir) }
            .then(|| glam::Vec3::new(move_dir.data[0], move_dir.data[1], move_dir.data[2]));
    *SNAPSHOT.lock() = Some(BlackboardSnapshot {
        input_magnitude: move_input_magnitude(),
        move_dir,
        speed: read_float(blackboard, ObjectBlackboard::SPEED_ID),
        aux_float: read_float(blackboard, ObjectBlackboard::AUX_FLOAT_ID),
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    const TUNING: RoofTuning = RoofTuning {
        accel_mps2: 10.0,
        decel_mps2: 20.0,
    };
    const DT: f32 = 1.0 / 30.0;

    #[test]
    fn a_roof_walk_ramps_up_to_its_speed_without_passing_it() {
        let mut ramp = SpeedRamp::default();
        let first = ramp.step(2.0, DT, &TUNING);
        assert!((first - TUNING.accel_mps2 * DT).abs() < 1e-6, "{first}");
        let mut speed = first;
        for _ in 0..30 {
            speed = ramp.step(2.0, DT, &TUNING);
            assert!(speed <= 2.0, "{speed}");
        }
        assert_eq!(speed, 2.0);
    }

    #[test]
    fn a_released_stick_runs_the_walk_down_to_a_stand() {
        let mut ramp = SpeedRamp { speed: 2.0 };
        let next = ramp.step(0.0, DT, &TUNING);
        assert!(
            (next - (2.0 - TUNING.decel_mps2 * DT)).abs() < 1e-6,
            "{next}"
        );
        for _ in 0..30 {
            ramp.step(0.0, DT, &TUNING);
        }
        assert_eq!(ramp.step(0.0, DT, &TUNING), 0.0);
        // A slower target slows at the deceleration, not at once.
        let mut ramp = SpeedRamp { speed: 2.0 };
        assert!(ramp.step(1.0, DT, &TUNING) > 1.0);
    }

    #[test]
    fn a_stop_or_a_bad_input_stands_the_ramp_still() {
        let mut ramp = SpeedRamp { speed: 2.0 };
        ramp.stop();
        assert_eq!(ramp.step(0.0, DT, &TUNING), 0.0);
        let mut ramp = SpeedRamp { speed: 1.0 };
        assert!(ramp.step(f32::NAN, DT, &TUNING) < 1.0);
        assert_eq!(ramp.step(2.0, f32::NAN, &TUNING), ramp.speed);
        assert_eq!(ramp.step(-1.0, 10.0, &TUNING), 0.0);
    }
}
