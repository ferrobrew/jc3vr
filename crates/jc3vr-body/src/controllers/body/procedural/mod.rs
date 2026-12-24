//! The procedural body: Rico's torso posed by the mod from the player's tracked head and hands on
//! the hips the game's animation keeps. See `docs/mod/body/procedural-body.md`.
//!
//! The pose is written at the HumanIK solve gate: a pre-call detour on
//! [`HumanIK::HasTargets`](jc3gi::animation::ik::HumanIK::HasTargets) for the local player's
//! solver and the `MAIN` pass (`hooks::character::gate`). That call has one caller, inside the
//! pose-finalization pass, after every game writer of IK targets and before the solve, the weapons'
//! attachment refresh, the model-space sync, the hit shapes, the AI's view, and the effects, so all
//! of them see the pose written there (`docs/engine/character/skeleton.md`).
//!
//! The native root and attachment remain authoritative. A standing stunt position is the on-foot
//! animation (the vehicle's interaction node carries the character), so its torso is procedural on
//! the clip's hips; other cases, including the helicopter hang, retain the animated hips. The torso
//! (the spine, neck, head, and clavicles) follows the player wherever the hand-over table gives it
//! to them ([`authority`]).
//!
//! - [`skeleton`]: reading the skeleton, and logging it once per session.
//! - [`rig`]: the bones the body drives, found by name.
//! - [`joints`]: the rig for the skeleton the controller holds, and the bounds-checked joint reads
//!   and writes.
//! - [`solver`]: the torso on the animation's hips, the clavicles, and the arms' keep-out (pure).
//! - [`gate_state`]: what the gate keeps between ticks.
//! - [`head`]: the player's head as the torso reads it, at the neck pivot.
//! - [`state`]: what the character is doing, for the hand-over table, and whether the animation
//!   moves the body.
//! - [`signals`]: the grapple's ledge climb and the hit reactions, which the character does not
//!   keep.
//! - [`targets`]: the fade of the HumanIK targets on the owned bones.
//! - [`wings`]: Rico's arms in the wingsuit, carried over from the player's.
//! - [`hips`]: the clip's hips against Rico's facing, which the yaw follow squares.
//! - [`stance`]: the feet squared under the hips while Rico stands idle.
//! - [`twist`]: the arms' twist bones.
//! - [`tuning`]: the procedural body's tuning file.
//!
//! [`at_solve_gate`] poses the torso, handing it between the player and the animation by the table
//! in [`authority`], and fades the game's own IK targets on the bones it owns. While it has any
//! weight, [`owns_body`] tells the pre-solve IK (the body IK's torso) to stand down.

pub mod authority;
mod gate_state;
pub mod head;
pub mod hips;
pub mod joints;
pub mod rig;
pub mod signals;
pub mod skeleton;
pub mod solver;
pub mod stance;
pub mod state;
pub mod targets;
pub mod tuning;
pub mod twist;
pub(crate) mod wings;

use std::sync::{
    LazyLock,
    atomic::{AtomicU32, Ordering},
};

use body_rig::math::{Side, angle::line_yaw};
use glam::{Mat4, Quat, Vec3};
use jc3gi::{
    animation::ik::{Effector, HumanIK},
    character::character::Character,
};
use jc3vr_core::{hash::StateSet, published::Stamp};
use jc3vr_view::{
    controllers::cockpit::CockpitTransform,
    headpose::{body_relative_rotation, body_rotation},
    vr::VR_CONFIG,
};
use parking_lot::Mutex;

use crate::{
    controllers::{
        body::{
            config::BODY_REMAP_CONFIG,
            firm_ragdoll,
            ik_body::{self, GateInput, gait::publish_chest},
            procedural::{
                authority::{Case, WeightFollower, classify_locked, relaxes_legs},
                gate_state::{STATE, State, relaxed_legs},
                hips::square_pose,
                rig::{Rig, RigBone},
                solver::{
                    SolveInput,
                    anchored::{chest_twist, clear_clavicle_offset, solve_anchored, upright_share},
                    arms::{TorsoKeepOut, arm_bones},
                    clavicles::{self, ClavicleTurn},
                    pose::RigPose,
                },
                stance::{place_feet, square_stance},
                targets::{Fade, Slot, TargetFade},
                tuning::{PROCEDURAL, ProceduralTuning},
                wings::{WingRequest, read_player_arms},
            },
            rig::{grounded, torso::relative_heading, torso_turn},
        },
        body_frame, facts,
        hands::{active_hands_raw, arm_remaps},
        locomotion::anchor::jump_grace_s,
        mode::{AirborneVariant, Mode, current as current_mode},
    },
    hooks::animation::active_state_type_id,
    tuning::FRESHNESS,
};

/// What the procedural body did at its last gate.
#[derive(Debug, Copy, Clone, PartialEq, Default)]
pub struct ProceduralStatus {
    pub at: Option<Stamp>,
    /// The torso's weight of the procedural pose against the animation.
    pub weight: f32,
    /// The hand-over table's case at the last gate.
    pub case: Case,
    /// Why the skeleton could not be rigged, if it could not.
    pub rig_error: Option<rig::RigError>,
    /// How far the solved neck sits from its target, metres.
    pub neck_error_m: f32,
    /// The clavicles' turns toward the hands, left then right.
    pub clavicles: [ClavicleTurn; 2],
    /// The wingsuit's arms' weight against the animation.
    pub wing_weight: f32,
    /// The square stance's weight against the clip's feet.
    pub stance_weight: f32,
    /// How many foot targets the square stance moved or queued at the last gate.
    pub stance_targets: usize,
    /// Which hands the wingsuit's arms placed a target for, left then right.
    pub wing_hands: [bool; 2],
    /// Which hands the wingsuit's arms queued a target for, left then right.
    pub wing_queued: [bool; 2],
}

impl ProceduralStatus {
    /// Whether the local player's gate ran recently: the body is being solved now, not left as it
    /// was when the gate last ran.
    pub fn fresh(&self, now: Stamp) -> bool {
        FRESHNESS.get().body.gate_ms.window().holds(self.at, now)
    }
}

/// What the controllers' arm targets are queued against while the procedural body poses the
/// torso: published by the gate for the hand IK it runs next.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(crate) struct ArmContext {
    /// The torso the wrist and elbow targets are kept out of.
    pub keep_out: TorsoKeepOut,
    /// The elbow hints' reach, already scaled by the procedural pose's weight.
    pub(crate) elbow_reach: Option<f32>,
    /// The written chest's turn about +Y from Rico's facing, radians: the elbow hints turn with it.
    pub chest_yaw: f32,
}

/// The arm context of this tick's gate, `None` when the procedural body did not pose the torso.
pub(crate) fn arm_context() -> Option<ArmContext> {
    STATE.lock().arms
}

/// This tick's torso keep-out, carried into world space by `to_world` (the character's own world
/// transform): `None` when the procedural body did not pose the torso this tick. A caller that
/// keeps its own carried target out of the player's body, such as the physical hands' held-object
/// keep-out, queries this instead of rebuilding the torso's shape, so the two keep-outs never drift
/// apart.
pub fn torso_keep_out(to_world: Mat4) -> Option<TorsoKeepOut> {
    arm_context().map(|arms| arms.keep_out.to_world(to_world))
}

/// The last gate's status, copied out after the gate let go of its state, so a reader never waits
/// on a gate in progress. A leaf lock, so any thread may read it.
pub fn published_status() -> ProceduralStatus {
    *PUBLISHED.lock()
}

/// Whether the procedural body poses the torso at all: the wrist targets wait for the gate while
/// it does, so they are queued on the torso it writes.
pub fn owns_body() -> bool {
    torso_weight() > 0.0
}

/// The torso's weight of the procedural pose at the last gate, `0..=1`. The pre-solve IK that
/// would pose the same bones (the body IK's torso) is queued while it is below one, and the gate
/// fades the reach and pull of those targets by what is left of it ([`neutralize_owned_targets`]),
/// so the hand-over is as gradual as the blend.
pub(crate) fn torso_weight() -> f32 {
    f32::from_bits(TORSO_WEIGHT.load(Ordering::Relaxed))
}

/// Whether the body's rule state `state` (its name hash) is one of Rico's standing idles: the
/// states the square stance squares the feet in and the IK body owns the standing body in.
pub(crate) fn is_standing_idle(state: u32) -> bool {
    STANCE_IDLES.contains(state)
}

/// Hand the body back after a pass whose solve gate did not run (the HumanIK switched off for the
/// character, or its reduced level of detail): nothing wrote the procedural pose, so the pre-solve
/// IK must not stand down for it, and the blend starts over when the gate runs again.
pub(crate) fn gate_skipped() {
    publish_torso_weight(0.0);
    ik_body::not_written();
    let mut state = STATE.lock();
    state.blend.reset();
    state.stance.reset();
    state.legs = WeightFollower::new();
    state.leg_weight = 0.0;
    state.leg_fade.forget();
    publish_leg_weight(0.0);
    state.wing_queue = None;
    state.last_wings = None;
    state.status.wing_hands = [false; 2];
    state.status.wing_queued = [false; 2];
    wings::clear();
    state.status.weight = 0.0;
    state.status.stance_weight = 0.0;
    state.status.stance_targets = 0;
}

/// Run the pose authority for the local player, at the `MAIN` pass's solve gate. `dt` is the
/// pass's step, which paces the blend and the followers, so the body keeps the simulation's time
/// rather than the wall clock's. Returns whether it wrote a procedural pose, which the weapons
/// must be placed on.
///
/// # Safety
///
/// `character` must be the live local character, inside its pose-finalization pass, on the thread
/// running it.
pub(crate) unsafe fn at_solve_gate(character: &mut Character, dt: f32) -> bool {
    // SAFETY: forwarded from the caller.
    let wrote = unsafe { run_gate(character, dt) };
    if !wrote {
        ik_body::not_written();
        publish_leg_weight(0.0);
        let mut state = STATE.lock();
        state.legs = WeightFollower::new();
        state.leg_weight = 0.0;
        state.leg_fade.forget();
        publish_torso_weight(0.0);
    }
    let wing_queue = {
        let mut state = STATE.lock();
        state.wing_queue.take()
    };
    // Queued with the gate's state let go: the hand IK takes the configuration lock.
    // SAFETY: the live local character, at its solve gate on the thread running the pass, as
    // this function's contract requires.
    let wing_queued = unsafe { wings::queue(character, wing_queue) };
    let status = {
        let mut state = STATE.lock();
        state.status.wing_queued = wing_queued;
        state.status
    };
    *PUBLISHED.lock() = status;
    wrote
}

/// The gate itself; [`at_solve_gate`] publishes its status after it. Returns whether it wrote a
/// procedural pose; every path that does not leaves the torso's published weight at zero.
///
/// # Safety
///
/// As [`at_solve_gate`].
unsafe fn run_gate(character: &mut Character, dt: f32) -> bool {
    let config = PROCEDURAL.get();
    let ik_config = BODY_REMAP_CONFIG.query(|c| c.ik);
    let scale = VR_CONFIG.lock().world_scale;
    let now = Stamp::now();
    // Read before the gate's own state too: it takes the configuration and the controller frame.
    let mode = current_mode().mode;
    let player_arms = matches!(
        mode,
        Mode::Airborne(AirborneVariant::Wingsuit | AirborneVariant::Parachute)
    )
    .then(read_player_arms)
    .flatten();
    let visual_heading = (mode == Mode::Airborne(AirborneVariant::Parachute))
        .then(|| player_arms.as_ref().map(|arms| arms.torso))
        .flatten();
    let locked = facts::lock::holds();
    let arm_shoulders = active_hands_raw().map_or([None; 2], |active| {
        let cockpit = CockpitTransform::current(active.head.position, active.world_scale);
        let to_model = Mat4::from(character.m_WorldMatrixT1).inverse();
        arm_remaps(
            &active.config,
            active.head,
            active.torso,
            active.world_scale,
        )
        .map(|remap| {
            remap
                .map(|remap| {
                    to_model.transform_point3(cockpit.point_to_world(remap.character_shoulder))
                })
                .filter(|point| point.is_finite())
        })
    });
    let visual_hips = {
        let world = Mat4::from(character.m_WorldMatrixT1);
        let (_, rotation, _) = world.to_scale_rotation_translation();
        grounded::body_yaw()
            .and_then(|yaw| relative_heading(Quat::from_rotation_y(yaw), body_rotation(), rotation))
    };
    let mut state = STATE.lock();
    let dt = if dt.is_finite() {
        dt.clamp(0.0, config.blend.max_step_s)
    } else {
        0.0
    };
    state.wing_queue = None;
    state.status.wing_hands = [false; 2];
    state.status.wing_weight = 0.0;
    state.status.at = Some(now);
    state.arms = None;
    // SAFETY: the character is live and on its own thread (this function's contract), so the
    // controller pointer it holds is either null, which the `else` handles, or valid for the gate.
    let Some(controller) = (unsafe { character.m_AnimatedModel.m_AnimationController.as_mut() })
    else {
        return false;
    };
    // SAFETY: `controller` is the live controller of the gate's character, on its thread.
    let Some(live) = (unsafe { state.rig_for(controller) }) else {
        return false;
    };
    let rig = &live.rig;
    // SAFETY: `live` was checked against this `controller` just above, on the same thread, in the
    // same tick.
    let animated = unsafe { live.read(controller) };
    let locomotion = body_frame::locomotion();
    // SAFETY: the live local character, inside its pose-finalization pass on the thread running it.
    let read = unsafe {
        state
            .tracker
            .read(character, &locomotion, now, dt, jump_grace_s())
    };
    let case = classify_locked(&read, locked);
    state.hips.track(case, &animated, dt);
    // The square stance is for the standing idle only: a landing's or a get-up's clip that has
    // stopped the root still turns the hips and places the feet itself, and squared under it the
    // feet slid across a slope at their old height.
    // SAFETY: the live local character, at the pose gate on the game thread.
    let active_state = unsafe { active_state_type_id(character) };
    let idle = active_state.is_some_and(is_standing_idle);
    // The idle list is closed: a standing state it misses loses the square stance silently, so the
    // first time each one is seen with Rico standing still on foot it is logged.
    if let Some(state) = active_state
        && !idle
        && case == Case::OnFoot
        && locomotion.fresh(now)
        && locomotion.standing_still()
    {
        let mut seen = UNLISTED_STANDING.lock();
        if !seen.contains(&state) && seen.len() < MAX_UNLISTED_LOGGED {
            seen.push(state);
            tracing::info!(
                target: "controllers",
                state = format_args!("{state:#010x}"),
                "procedural body: standing still on foot in a state the stance's idle list misses"
            );
        }
    }
    // On a vehicle's roof the stick gait runs in the vehicle's frame, so a moving roof carries the
    // feet it plants. A moving body he stands on otherwise, the gait finds with its ground probes.
    let roof = (case == Case::StuntStanding)
        // SAFETY: the live local character at its pose gate, on the thread running it.
        .then(|| unsafe { character.GetVehiclePtr().as_ref() })
        .flatten()
        .map(|vehicle| ik_body::gait::Support {
            on: ik_body::gait::StandsOn::Roof(std::ptr::from_ref(vehicle) as usize),
            transform: Mat4::from(vehicle.m_WorldMatrixT1),
        });
    let stance_authorized = case == Case::OnFoot && idle && locomotion.fresh(now);
    let stance_weight = if stance_authorized {
        state
            .stance
            .step(locomotion.standing_still(), dt, config.stance.blend_s)
    } else {
        state.stance.reset();
        0.0
    };
    state.status.stance_weight = stance_weight;
    let animated = match visual_hips {
        Some(heading) => square_pose(&animated, heading, stance_weight),
        None => animated,
    };
    let weight = state.blend.step(case, dt, config);
    let target = state.blend.target();
    let world = Mat4::from(character.m_WorldMatrixT1);
    // The IK body seeds the FK pelvis into the posture before the torso is solved on it, and the
    // square stance yields the feet to its planted contacts by their weight.
    let ik = ik_body::prepare(&GateInput {
        animated: &animated,
        rig,
        case,
        idle_state: idle,
        settle_state: active_state.is_some_and(ik_body::is_settle_state),
        strafe_state: active_state.is_some_and(ik_body::is_strafe_state),
        locomotion,
        model_neck: head::read(&world, scale).head,
        world,
        torso_target: target,
        config: ik_config,
        roof,
        dt,
        now,
    });
    // SAFETY: the live local character at its solve gate, on the thread running the pass.
    unsafe { ik_body::footfalls::play(character, ik.feet, ik_config.footfalls, dt) };
    let stance_weight = stance_weight * (1.0 - ik.feet_weight);
    state.status.stance_weight = stance_weight;
    state.status.stance_targets = match visual_hips.or_else(|| state.hips.yaw()) {
        Some(heading) if stance_weight > 0.0 => {
            let feet = square_stance(&animated, heading);
            // SAFETY: the live local character's solver, before the `MAIN` solve in this pass;
            // `rig` is the rig of its skeleton and `animated` the pose read this tick.
            unsafe { place_feet(&mut character.m_HIK, rig, &animated, &feet, stance_weight) }
        }
        _ => 0,
    };
    let animated = ik.pose.unwrap_or(animated);
    state.log_case(case, target, weight, active_state);
    state.status.case = case;
    state.status.weight = weight;
    if state.leg_weight <= 0.0 {
        state.leg_swing.step(world.w_axis.truncate(), false, dt);
    }
    let wings = WingRequest {
        case,
        player: player_arms.as_ref(),
        rig,
        animated: &animated,
        world: &world,
        dt,
    };
    state.wing_queue = state.step_wings(&wings, config);
    state.leg_weight = if relaxes_legs(case, &read) {
        // The firm ragdoll's physics owns the legs on the line.
        state.legs.step(
            if case == Case::GrappleLock && !firm_ragdoll::owns_legs() {
                1.0
            } else {
                0.0
            },
            dt,
            config.blend.in_s,
            config.blend.out_s,
        )
    } else {
        state.legs = WeightFollower::new();
        0.0
    };
    let leg_weight = state.leg_weight;
    fade_targets(
        &mut character.m_HIK,
        LEG_EFFECTORS
            .into_iter()
            .map(|e| (e as usize, leg_weight, Fade::All)),
        &mut state.leg_fade,
    );
    let leg_down = state
        .leg_swing
        .step(world.w_axis.truncate(), leg_weight > 0.0, dt);
    if weight <= 0.0 && leg_weight <= 0.0 {
        state.clavicles.reset();
        state.on_hips_logged = None;
        state.status.clavicles = [ClavicleTurn::ZERO; 2];
        state.fade.forget();
        return false;
    }
    let gate = TorsoGate {
        character,
        animated: &animated,
        case,
        weight,
        scale,
        dt,
        visual_heading,
        arm_shoulders,
        chest_limit: ik.chest_limit,
    };
    let mut pose = if weight > 0.0 {
        // SAFETY: this function's own contract, forwarded.
        let Some(pose) = (unsafe { pose_torso(&mut state, rig, &gate, config) }) else {
            return false;
        };
        pose
    } else {
        animated
    };
    let (_, world_rotation, _) = world.to_scale_rotation_translation();
    let legs = relaxed_legs(
        &animated,
        &rig.reference,
        leg_weight,
        world_rotation.inverse() * leg_down,
    );
    for bone in RigBone::ALL {
        if bone != RigBone::Pelvis && bone.descends_from(RigBone::Pelvis) {
            pose.bones[bone.index()] = legs.bones[bone.index()];
        }
    }
    // SAFETY: `controller` is the one `live` was checked against and read from this tick, still on
    // the pass's thread.
    unsafe { live.write(controller, &pose) };
    publish_leg_weight(leg_weight);
    finish_write(&mut state, character, &pose, weight, config);
    // SAFETY: the live local character's solver, at its pose gate before the solve, with the
    // pose just written.
    unsafe { ik_body::queue(&mut character.m_HIK, rig, &pose) };
    true
}

/// What the gate poses the torso from.
struct TorsoGate<'a> {
    character: &'a Character,
    animated: &'a RigPose,
    case: Case,
    /// The torso's weight against the animation.
    weight: f32,
    /// The VR world scale.
    scale: f32,
    dt: f32,
    visual_heading: Option<Quat>,
    arm_shoulders: [Option<Vec3>; 2],
    /// The furthest the chest twists from the hips while the stick gait turns them, radians.
    chest_limit: Option<f32>,
}

/// The standing states outside [`STANCE_IDLES`] already logged.
static UNLISTED_STANDING: Mutex<Vec<u32>> = Mutex::new(Vec::new());

/// The most unlisted standing states logged in a session.
const MAX_UNLISTED_LOGGED: usize = 64;

/// The standing idle states of Rico's base graph, the only states the square stance squares the
/// feet in.
static STANCE_IDLES: LazyLock<StateSet> = LazyLock::new(|| {
    StateSet::new([
        "S_IDLE",
        "S_IDLE_AIM_FOCUS",
        "S_IDLE_PRECISION",
        "S_IDLE_TRANS_TO_AIM",
        "S_IDLE_TRANS_TO_NO_AIM",
        "S_IDLE_TRANS_TO_NO_AIM_SLOW",
        "S_IDLE_GRENADE_FIRE_0",
        "S_IDLE_GRENADE_FIRE_120L",
        "S_IDLE_GRENADE_FIRE_120R",
        "S_IDLE_GRPL_FIRE_0",
        "S_IDLE_GRPL_FIRE_120L",
        "S_IDLE_GRPL_FIRE_120R",
        "S_IDLE_GRPL_TETHER_FIRE_0",
        "S_IDLE_GRPL_TETHER_FIRE_120L",
        "S_IDLE_GRPL_TETHER_FIRE_120R",
    ])
});

/// The pose to write: the torso follows the player's head on the clip's hips, including in a
/// standing stunt position, whose animation is the on-foot one. `None` without tracking.
///
/// # Safety
///
/// As [`at_solve_gate`].
unsafe fn pose_torso(
    state: &mut State,
    rig: &Rig,
    gate: &TorsoGate<'_>,
    config: &ProceduralTuning,
) -> Option<RigPose> {
    let mut input = solve_input(gate.character, gate.animated, gate.scale)?;
    input.chest_limit = gate.chest_limit;
    // The stick gait turns the hips toward the travel; without a torso estimate the chest turns
    // back toward Rico's facing, which the view pins.
    if input.chest_limit.is_some() && input.torso_yaw.is_none() {
        input.torso_yaw = Some(0.0);
    }
    if gate.case == Case::Parachute {
        let (_, character_rotation, _) =
            Mat4::from(gate.character.m_WorldMatrixT1).to_scale_rotation_translation();
        input.torso_yaw = gate
            .visual_heading
            .and_then(|heading| relative_heading(heading, body_rotation(), character_rotation));
    }
    // On the ground the gait clips lean the whole torso 20 to 27 degrees forward; taken out before
    // the swing, the chest stays square over the pelvis rather than tipped back toward the eyes.
    // Eased in and out, so a jump's takeoff and landing do not move the torso in one tick.
    let grounded = matches!(gate.case, Case::OnFoot | Case::StuntStanding);
    input.delean = config.torso.delean
        * state.delean.step(
            if grounded { 1.0 } else { 0.0 },
            gate.dt,
            config.torso.delean_blend_s,
            config.torso.delean_blend_s,
        );
    // The chest twists back from hips the gait turned only so far: what is left of the way to the
    // player's torso is taken back out of the pouches on it.
    if gate.chest_limit.is_some() {
        publish_chest(-chest_twist(&input, &config.torso).short);
    }
    let mut solved = solve_anchored(&input, config);
    if matches!(
        gate.case,
        Case::OnFoot | Case::StuntStanding | Case::Jump | Case::Parachute | Case::Flight
    ) {
        for side in Side::BOTH {
            if let Some(target) = gate.arm_shoulders[side.index()] {
                // The chest clearance ran before this, so the clavicle's own move toward the
                // camera is held to it as well.
                let clavicle = arm_bones(side).0;
                let joint = clavicles::shoulder_joint(&solved, rig, side);
                let offset = clear_clavicle_offset(
                    [solved.position(clavicle), joint],
                    target - joint,
                    &input,
                    config,
                );
                solved.translate(clavicle, offset);
            }
        }
    }
    // SAFETY: this function's own contract, forwarded.
    let turns = unsafe { state.turn_clavicles(gate.character, rig, &solved, gate.dt, config) };
    for side in Side::BOTH {
        clavicles::apply(&mut solved, rig, side, turns[side.index()]);
    }
    let pose = gate.animated.blend_torso(&solved, gate.weight);
    let neck_target = input.head
        + input.head_rotation
            * (input.animated.position(RigBone::Neck) - input.animated.position(RigBone::Head));
    let neck_error_m = solved.position(RigBone::Neck).distance(neck_target);
    if state.on_hips_logged != Some(gate.case) {
        state.on_hips_logged = Some(gate.case);
        tracing::info!(
            target: "body",
            case = gate.case.label(),
            torso = gate.weight,
            neck_error_m,
            "procedural body: the torso follows the tracked head",
        );
    }
    state.status.neck_error_m = neck_error_m;
    Some(pose)
}

/// The steps after a procedural pose is written: publish the torso's weight and the arm context
/// the hand IK queues the wrist targets against, and fade the owned bones' IK targets.
fn finish_write(
    state: &mut State,
    character: &mut Character,
    pose: &RigPose,
    weight: f32,
    config: &ProceduralTuning,
) {
    publish_torso_weight(weight);
    // The elbow hints point down and back from the chest, which only holds for a chest near
    // upright.
    let upright = (pose.position(RigBone::Neck) - pose.position(RigBone::Spine))
        .try_normalize()
        .is_some_and(|axis| upright_share(axis) > config.elbow_hint.upright);
    state.arms = (weight > 0.0).then(|| ArmContext {
        keep_out: TorsoKeepOut::around(
            pose,
            config.keep_out.chest_radius_m,
            config.keep_out.abdomen_radius_m,
            config.keep_out.hand_margin_m,
        ),
        elbow_reach: upright.then_some(config.elbow_hint.reach * weight),
        chest_yaw: line_yaw(
            pose.position(RigBone::LeftShoulder),
            pose.position(RigBone::RightShoulder),
        )
        .unwrap_or(0.0),
    });
    neutralize_owned_targets(&mut character.m_HIK, weight, &mut state.fade);
}

/// The effectors of the torso's bones. The hips are the animation's.
const TORSO_EFFECTORS: [Effector; 4] = [
    Effector::WAIST,
    Effector::CHEST_END,
    Effector::LEFT_SHOULDER,
    Effector::RIGHT_SHOULDER,
];

const LEG_EFFECTORS: [Effector; 6] = [
    Effector::LEFT_ANKLE,
    Effector::RIGHT_ANKLE,
    Effector::LEFT_KNEE,
    Effector::RIGHT_KNEE,
    Effector::LEFT_FOOT,
    Effector::RIGHT_FOOT,
];

static LEG_WEIGHT: AtomicU32 = AtomicU32::new(0);

pub(super) fn leg_weight() -> f32 {
    f32::from_bits(LEG_WEIGHT.load(Ordering::Relaxed))
}

fn publish_leg_weight(weight: f32) {
    LEG_WEIGHT.store(weight.to_bits(), Ordering::Relaxed);
}

/// The torso's weight [`torso_weight`] returns, as its bits.
static TORSO_WEIGHT: AtomicU32 = AtomicU32::new(0);

fn publish_torso_weight(weight: f32) {
    let weight = if weight.is_finite() {
        weight.clamp(0.0, 1.0)
    } else {
        0.0
    };
    TORSO_WEIGHT.store(weight.to_bits(), Ordering::Relaxed);
}

/// The status [`published_status`] returns. Taken only after the gate releases [`STATE`], and
/// nothing is locked under it.
static PUBLISHED: Mutex<ProceduralStatus> = Mutex::new(INITIAL_STATUS);

/// The status before the first gate.
const INITIAL_STATUS: ProceduralStatus = ProceduralStatus {
    at: None,
    weight: 0.0,
    case: Case::NotInHeadset,
    rig_error: None,
    neck_error_m: 0.0,
    clavicles: [ClavicleTurn::ZERO; 2],
    wing_weight: 0.0,
    stance_weight: 0.0,
    stance_targets: 0,
    wing_hands: [false; 2],
    wing_queued: [false; 2],
};

/// The solve's inputs from the headpose and the torso, in model space, at the VR world scale
/// `scale`.
fn solve_input(character: &Character, animated: &RigPose, scale: f32) -> Option<SolveInput> {
    let world = Mat4::from(character.m_WorldMatrixT1);
    let (_, rotation, _) = world.to_scale_rotation_translation();
    let head::ModelHead { head, eye } = head::read(&world, scale);
    let head_rotation = body_relative_rotation();
    (head.is_finite() && eye.is_finite()).then(|| SolveInput {
        animated: *animated,
        head,
        eye,
        head_rotation,
        torso_yaw: torso_turn(rotation),
        delean: 0.0,
        chest_limit: None,
    })
}

/// Fade the game's (and the mod's) IK targets on the torso's bones by its weight, so the solve
/// after the gate leaves them where the pose put them: in proportion to the weight, whatever was
/// queued this tick ([`TargetFade`]). The head's target keeps its reach, so it still closes the gap
/// to the player's head, but loses its pull by the torso's weight, so it cannot drag the
/// procedural spine after it.
fn neutralize_owned_targets(hik: &mut HumanIK, weight: f32, fade: &mut TargetFade) {
    let torso = TORSO_EFFECTORS.map(|e| (e as usize, weight, Fade::All));
    let head = [(Effector::HEAD as usize, weight, Fade::Pull)];
    let hips = [(Effector::HIPS as usize, 0.0, Fade::All)];
    fade_targets(hik, torso.into_iter().chain(head).chain(hips), fade);
}

fn fade_targets(
    hik: &mut HumanIK,
    targets: impl IntoIterator<Item = (usize, f32, Fade)>,
    fade: &mut TargetFade,
) {
    for (i, weight, kind) in targets {
        let slot = Slot {
            target_reach_t: hik.m_TargetReachT[i],
            target_reach_r: hik.m_TargetReachR[i],
            target_pull: hik.m_TargetPull[i],
            reach_t: hik.m_ReachT[i],
            reach_r: hik.m_ReachR[i],
            pull: hik.m_Pull[i],
        };
        let faded = fade.fade(i, slot, 1.0 - weight, kind);
        hik.m_TargetReachT[i] = faded.target_reach_t;
        hik.m_TargetReachR[i] = faded.target_reach_r;
        hik.m_TargetPull[i] = faded.target_pull;
        hik.m_ReachT[i] = faded.reach_t;
        hik.m_ReachR[i] = faded.reach_r;
        hik.m_Pull[i] = faded.pull;
    }
}
