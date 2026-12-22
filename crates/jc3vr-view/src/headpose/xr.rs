//! The VR headpose source: the OpenXR HMD pose, composed into the same world frame the [`sim`]
//! produces.
//!
//! [`sim`]: crate::headpose::sim
//!
//! When an OpenXR session is running, this source replaces the sim as the headpose publisher (the
//! sim continues to own flatscreen). The VR runtime (`crate::vr`) locates the per-eye views each
//! frame, re-bases them into the cockpit frame against the recenter baseline, and reduces them to a
//! single **cockpit pose**: the head's position delta and orientation relative to the baseline. This module composes that cockpit pose into world space exactly as the sim
//! composes its body-relative offset:
//!
//! - **orientation** = body-frame rotation × cockpit orientation, so the body's pitch and roll (a
//!   banking wingsuit) carry the head with them.
//! - **position** = the animated head-bone anchor + body rotation × (cockpit position × world
//!   scale), so the HMD's room-scale translation rides the body frame. The camera hook
//!   (`camera_position`) adds the rest-pose head-to-eyes offset in the body frame downstream. It
//!   does not swing that offset with the head orientation: the tracked translation already
//!   contains the player's real neck pivot.
//!
//! The pose is published as a tick-spaced pair ([`crate::headpose::set_pose_pair`], via
//! [`publish_pair`]): the sim-driven part (the body frame and the animated head-bone anchor)
//! advances at the engine's sim tick rate, so its previous-tick and current-tick values feed the
//! engine's `dtf` lerp and smooth the sub-tick frames. Without the pair the camera steps at the tick
//! rate in vehicles and while parachuting, where the anchor moves about a metre per tick. The HMD
//! cockpit delta is sampled fresh at the
//! predicted display time every rendered frame and is identical on both sides of the pair, so it
//! passes through with zero added latency (any residual delta would only lag the head behind the
//! HMD).
//!
//! Body yaw: the HMD owns the head, so the look effectors (mouse and right stick) do not steer
//! it and are repurposed to turn the body ([`advance_body_yaw`]). The turned heading is handed to
//! the locomotion hook as the body's face-dir target ([`body_yaw_target`]), so the character's whole
//! frame — body and, composed onto it, the head — rotates with the input, and the native
//! turn-toward-movement never fights it (backpedaling does not tank-turn the body).
//!
//! On foot the body may also turn under the view toward the player's torso
//! ([`crate::headpose::follow`]): the view frame is then the body frame turned back by the body's
//! heading relative to the view ([`follow_turn`]), so only the turn input turns the view.

use std::{
    sync::{
        LazyLock,
        atomic::{AtomicU32, Ordering},
    },
    time::{Duration, Instant},
};

use body_rig::math::angle::{direction, heading, wrap};
use glam::{Quat, Vec3};
use jc3vr_input::frame::Pose;
use parking_lot::Mutex;

use crate::{
    controllers::cockpit::CockpitTransform,
    headpose::{
        HeadPose, anchor_pair,
        config::{HeadPoseConfig, VrTurnMode},
        follow::{BodyFollow, FollowMode, FollowTick, Outcome},
        participants::{body_frame_filter, head_participants, tilt_holds},
        recovery::RecoveryTurn,
        swing::{SwingWatch, turn_between},
    },
    recorder::diagnostic::Stream,
    tuning::{FollowTuning, VIEW},
};

/// Compose a world-space head pose from a cockpit-frame center pose and the body frame. Pure and
/// unit-testable: the caller supplies the cockpit pose (from the located views, re-based against the
/// recenter baseline), the body rotation, the animated head-bone anchor, and the world scale.
pub fn compose(
    cockpit_position: Vec3,
    cockpit_orientation: Quat,
    body_rotation: Quat,
    anchor: Vec3,
    world_scale: f32,
) -> HeadPose {
    let world =
        CockpitTransform::from_origin(anchor, body_rotation, world_scale).pose_to_world(Pose {
            position: cockpit_position,
            orientation: cockpit_orientation,
        });
    HeadPose {
        position: world.position,
        orientation: world.orientation,
    }
}

/// Publish a composed VR pose pair (previous-tick, current-tick). Marks the VR source active and
/// writes the pair so the engine's `dtf` lerp interpolates the sim-driven camera motion (the body
/// frame and the animated head anchor, which advance at the tick rate) between ticks, while the HMD
/// cockpit delta — identical on both sides — passes through with zero added latency (see the module
/// docs).
pub(crate) fn publish_pair(prev: HeadPose, cur: HeadPose) {
    note_large_turn(prev, cur);
    crate::headpose::set_source(crate::headpose::Source::Vr);
    crate::headpose::set_pose_pair(prev, cur);
}

/// Log a pair whose two sides face far apart: the engine blends between them over the next
/// frames, so the view swings through the difference. The two sides share the headset's pose, so
/// the difference is the body frame's turn between ticks, which is a few degrees in play; a large
/// one names what the follow was doing and how the body stood.
fn note_large_turn(prev: HeadPose, cur: HeadPose) {
    note_swing(cur);
    let turn = turn_between(prev.orientation, cur.orientation);
    let limit = VIEW.get().follow.large_turn_log_deg.to_radians();
    if turn.abs() < limit {
        return;
    }
    let (mode, thrown, tipped) = {
        let s = BODY_YAW.lock();
        (s.follow.mode(), s.thrown, s.tipped)
    };
    LARGE_TURN.sample(
        "headpose",
        None,
        "the view's tick poses differ by a large turn",
        || {
            Some(format!(
                "turn_deg={:.1} follow={} thrown={thrown} tipped={tipped} body_tilt_deg={:.1}",
                turn.to_degrees(),
                mode.label(),
                body_tilt(body_rotation_raw()).to_degrees()
            ))
        },
    );
}

/// The large turns the pair publisher sees, which come on every tick while a throw or a tumble
/// lasts: the recording holds each, and the log names where a run began.
static LARGE_TURN: Stream = Stream::new();

/// Log a sustained swing of the view without the player's head: the frame the cockpit pose
/// composes onto (the view less the head's own turn) turning past the tuning's `swing_log_deg`
/// within `swing_log_window_s`, which no single tick's turn need reach. The frame's pitch is not a
/// turn, however far a ridden tumble takes it, and neither is a turn folded into the cockpit
/// baseline ([`bank`]).
fn note_swing(cur: HeadPose) {
    let Some(cockpit) = cockpit_pose() else {
        return;
    };
    let rotation = cur.orientation * cockpit.orientation.inverse();
    crate::headpose::roll::note(rotation, || {
        let s = BODY_YAW.lock();
        format!(
            "follow={} thrown={} tipped={} body_tilt_deg={:.1}",
            s.follow.mode().label(),
            s.thrown,
            s.tipped,
            body_tilt(body_rotation_raw()).to_degrees()
        )
    });
    let tuning = &VIEW.get().follow;
    let now = SWING_EPOCH.elapsed().as_secs_f64();
    let Some(turn) = SWING.lock().sample(
        now,
        rotation,
        tuning.swing_log_window_s,
        tuning.swing_log_deg.to_radians(),
    ) else {
        return;
    };
    let (mode, thrown, tipped, recovering) = {
        let s = BODY_YAW.lock();
        (s.follow.mode(), s.thrown, s.tipped, s.recovery.is_some())
    };
    tracing::info!(
        target: "headpose",
        turn_deg = turn.to_degrees(),
        window_s = tuning.swing_log_window_s,
        follow = mode.label(),
        thrown,
        tipped,
        recovering,
        body_tilt_deg = body_tilt(body_rotation_raw()).to_degrees(),
        "headpose: the view swung without the head"
    );
}

static SWING: Mutex<SwingWatch> = Mutex::new(SwingWatch::new());
static SWING_EPOCH: LazyLock<Instant> = LazyLock::new(Instant::now);

/// The HMD's head pose in the cockpit frame: its position delta and orientation relative to the
/// recenter baseline, before the body-frame composition [`compose`] applies. This is the raw
/// tracking delta the camera hook composes onto the engine's own camera when the game owns the
/// camera (loading screens, teleports), so head-tracking persists through the transition without
/// pinning the camera to the player's body (issue #27).
#[derive(Copy, Clone)]
pub struct CockpitPose {
    /// The head position relative to the recenter baseline, in the cockpit frame (metres, pre
    /// world-scale).
    pub position: Vec3,
    /// The head orientation relative to the recenter baseline.
    pub orientation: Quat,
}

/// The latest cockpit-frame HMD pose (see [`CockpitPose`]), published each rendered VR frame by
/// [`crate::vr::begin_render_frame`]. `None` until the first VR frame renders.
static COCKPIT_POSE: Mutex<Option<CockpitPose>> = Mutex::new(None);

/// Publish the cockpit-frame HMD pose for the frame in flight (see [`CockpitPose`]). Called by the VR
/// frame loop alongside [`publish_pair`].
pub(crate) fn set_cockpit_pose(position: Vec3, orientation: Quat) {
    *COCKPIT_POSE.lock() = Some(CockpitPose {
        position,
        orientation,
    });
}

/// The latest cockpit-frame HMD pose (see [`CockpitPose`]), or `None` until the first VR frame has
/// rendered. Read by the camera hook to compose the tracking delta onto the engine camera outside
/// gameplay.
pub fn cockpit_pose() -> Option<CockpitPose> {
    *COCKPIT_POSE.lock()
}

/// Advance the VR body-yaw accumulator from this input tick's look delta, and expose the resulting
/// heading through [`body_yaw_target`]. Driven on the input tick (the game's input cadence) by
/// [`crate::headpose::sim::on_input_tick`] under the VR source, since the HMD owns the head and the look
/// effectors are free to turn the body.
///
/// The accumulator is a world yaw. It is seeded from the character's current facing on the first
/// on-foot tick after a gap, so landing on foot never snaps the body, and cleared while off foot so
/// the next landing re-seeds. `look_x` follows the same sign convention as the flatscreen head yaw:
/// a rightward look turns the heading clockwise (a negative rotation about +Y).
///
/// `swimming` is passed separately from `on_foot`, foremost to keep the accumulator alive: the swim
/// family never runs the on-foot orientation evaluator, so without it the accumulator would clear
/// the moment the player entered water and the right stick would stop steering the body. The lead
/// clamp below applies identically in both, since in water the body also turns because of the
/// target (the body crate's swim input hook steers toward it).
///
/// `follow` lets the body turn under the view toward the player's torso ([`BodyFollow`]); its
/// offset also seeds the accumulator, so that the view does not jump when the body was turned
/// under it before.
pub(crate) fn advance_body_yaw(tick: YawTick, config: &HeadPoseConfig, follow: &FollowSettings) {
    let YawTick {
        look_x,
        delta_based,
        on_foot,
        swimming,
        vehicle_transition,
        vehicle_left,
        body_thrown,
        take_off_heading,
        swim_turn,
        facing,
        dt,
    } = tick;
    // Asked before the lock: the gate reads the mode detector's state.
    let tumbling = tilt_holds() && !swimming;
    let filtered = (body_frame_filter().engaged)();
    let body_raw = body_rotation_raw();
    let body = heading(body_raw);
    let mount_hold = active_mount_hold(body, Instant::now());
    let mut s = BODY_YAW.lock();
    let tilt = body_tilt(body_raw);
    let tipped = tipped_hold(tilt, s.tipped, tumbling, &VIEW.get().follow);
    if s.thrown != body_thrown {
        s.thrown = body_thrown;
        tracing::info!(
            target: "headpose",
            thrown = body_thrown,
            body_deg = body.to_degrees(),
            view_deg = wrap(body - s.follow.offset(body, true)).to_degrees(),
            "headpose: the view's heading {} the thrown body",
            if body_thrown { "holds through" } else { "is released from" }
        );
    }
    if s.tipped != tipped {
        s.tipped = tipped;
        tracing::info!(
            target: "headpose",
            tipped,
            tilt_deg = tilt.to_degrees(),
            body_deg = body.to_degrees(),
            view_deg = wrap(body - s.follow.offset(body, true)).to_degrees(),
            "headpose: the view's heading {} the tipped body",
            if tipped { "holds through" } else { "is released from" }
        );
    }
    let hold = body_thrown || tipped || mount_hold.is_some();
    let recovering = s.recovery_tick(
        RecoveryFacts {
            off_foot: !on_foot && !swimming,
            thrown_hold: body_thrown || tipped,
            vehicle_transition,
            filtered,
            body,
            dt,
        },
        &VIEW.get().follow,
    );
    // Off foot only: back on foot, the follow's own exit handling re-seeds the body's offset.
    if vehicle_left && !on_foot && !swimming && s.follow.end_steps() {
        tracing::info!(
            target: "headpose",
            body_deg = body.to_degrees(),
            view_deg = wrap(body - s.follow.offset(body, true)).to_degrees(),
            "headpose: the view's steps ended where they were: the character left the vehicle"
        );
    }
    if !on_foot && !swimming {
        let heading = s.yaw.unwrap_or(body);
        // Through a recovery the steps aim the view's own heading at the body's, so the cockpit's
        // forward ends on the flight's rather than on wherever the player looked meanwhile.
        let facing = if s.recovery_steps { None } else { facing };
        let outcome = s.follow.tick(FollowTick {
            follow: false,
            heading,
            body,
            torso: None,
            deadband: 0.0,
            step: vehicle_transition || recovering,
            hold,
            hold_heading: mount_hold,
            facing,
            dt,
        });
        s.note_steps(outcome, body);
        s.yaw = None;
        s.snap_armed = true;
        // Any pending filter retarget is left unconsumed: it is aimed at the next on-foot tick.
        return;
    }

    // The body frame filter may want the body turned toward a specific heading (the grapple's held
    // view heading at a landing); it overrides the accumulator and the raw-facing seed below.
    if let Some(yaw) = (body_frame_filter().take_body_yaw_retarget)() {
        s.yaw = Some(yaw);
    }

    let turn = &config.vr_turn;
    let tuning = VIEW.get();
    // Swimming tracks the accumulator one-for-one, where on foot the game's executor rate smooths
    // it, so the same input turns faster. Snap keeps its step: a scaled snap is a different size.
    let rate_scale = if swimming {
        tuning.turn.swim_turn_scale
    } else {
        1.0
    };
    // Seeded at the view's heading: the body's, less however far it was turned under the view.
    let mut yaw = s
        .yaw
        .unwrap_or_else(|| wrap(body - s.follow.offset(body, true)));

    match turn.mode {
        VrTurnMode::Smooth => {
            if delta_based {
                // Mouse: `look_x` is a finished per-tick displacement, so add it directly at the mouse
                // scale with no deadzone (a slow mouse move is a small real delta, not stick drift).
                // Running it through the stick rate (sensitivity * smooth_scale) oversteers and the
                // deadzone drops slow motion -- the reported overshoot and stop-start.
                yaw = wrap(yaw - (look_x * tuning.turn.mouse_turn_scale * rate_scale).to_radians());
            } else if look_x.abs() >= turn.deadzone {
                // Stick: an absolute axis integrated as a per-tick rate.
                let delta = (look_x
                    * tuning.flatscreen_look.mouse_sensitivity
                    * turn.smooth_scale
                    * rate_scale)
                    .to_radians();
                yaw = wrap(yaw - delta);
            }
        }
        VrTurnMode::Snap => {
            if s.snap_armed && look_x.abs() >= turn.snap_threshold {
                let step = look_x.signum() * turn.snap_angle_deg.to_radians();
                yaw = wrap(yaw - step);
                s.snap_armed = false;
                note_rig_turn();
            }
            // Re-arm the snap step once the flick relaxes, with hysteresis so one flick is one step.
            if look_x.abs() < turn.snap_threshold * 0.5 {
                s.snap_armed = true;
            }
        }
    }

    if swimming && swim_turn.is_finite() {
        yaw = wrap(yaw - swim_turn);
    }

    let following = follow.enabled && on_foot && !swimming;
    // A take-off from the ground turns the body to the head's heading in place of the torso's.
    let take_off = take_off_heading.filter(|h| h.is_finite());
    let outcome = s.follow.tick(FollowTick {
        follow: following,
        heading: yaw,
        body,
        torso: take_off.or(follow.torso),
        deadband: if take_off.is_some() {
            0.0
        } else {
            follow.deadband_deg.max(0.0).to_radians()
        },
        step: false,
        hold,
        hold_heading: mount_hold,
        facing,
        dt,
    });
    s.note_steps(outcome, body);

    // Clamp how far the target may lead the body, re-anchoring it each tick: the body chases at a
    // rate limit, so a big input jump otherwise keeps it turning after the input stops, and past a
    // 180° lead the shortest-arc catch-up reverses. While the body follows the torso the view no
    // longer rides the body, so a lagging body leaves the view alone and there is nothing to clamp.
    if !s.follow.following() {
        let offset = s.follow.target();
        let max_lead = tuning.turn.max_body_lead_deg.to_radians();
        let lead = wrap(yaw + offset - body).clamp(-max_lead, max_lead);
        yaw = wrap(body - offset + lead);
    }

    s.yaw = Some(yaw);
}

/// How far the body's up axis is from world up, radians.
fn body_tilt(rotation: Quat) -> f32 {
    let tilt = (rotation * Vec3::Y).y.clamp(-1.0, 1.0).acos();
    if tilt.is_finite() { tilt } else { 0.0 }
}

/// Whether the view holds its heading through a body tipped `tilt` from upright, as it did last
/// tick (`was`), where a tipped body is a tumble (`applies`): it holds from the tuning's tipped
/// angle until the body is back within the release angle.
fn tipped_hold(tilt: f32, was: bool, applies: bool, tuning: &FollowTuning) -> bool {
    let limit = if was {
        tuning.tipped_release_deg
    } else {
        tuning.tipped_hold_deg
    };
    applies && tilt > limit.to_radians()
}

/// One input tick's facts for [`advance_body_yaw`].
#[derive(Debug, Copy, Clone, PartialEq)]
pub(crate) struct YawTick {
    /// The tick's look input.
    pub look_x: f32,
    /// Whether `look_x` is a finished per-tick displacement (the mouse) rather than an axis.
    pub delta_based: bool,
    pub on_foot: bool,
    pub swimming: bool,
    /// Whether a vehicle's entry or exit animation turns the body, so the view steps toward it
    /// ([`BodyFollow`]).
    pub vehicle_transition: bool,
    /// Whether the character has left its vehicle partway through an exit, so the steps end where
    /// they are ([`BodyFollow::end_steps`]).
    pub vehicle_left: bool,
    /// Whether a ragdoll, its get-up, or a death throws the body about, so the view holds its
    /// heading rather than riding the body ([`BodyFollow`]).
    pub body_thrown: bool,
    /// The heading relative to the view that the body follows in place of the torso's while the
    /// boost wingsuit takes off from the ground, from its owner
    /// ([`HeadParticipants`](crate::headpose::HeadParticipants)). It acts only while the body
    /// follows.
    pub take_off_heading: Option<f32>,
    /// The arm strokes' turn of the swimming body since the last input tick, radians to the
    /// right, from its owner, added to the heading the turn input owns. Out of the water it is
    /// dropped.
    pub(crate) swim_turn: f32,
    /// The player's facing in the cockpit frame, the head's heading, when the headset has been
    /// located: the steps through a vehicle's entry or exit turn the view until it puts this on the
    /// body's heading.
    pub facing: Option<f32>,
    /// The tick's length, seconds.
    pub dt: f32,
}

/// How the body follows the player's torso on this input tick, for [`advance_body_yaw`].
#[derive(Debug, Copy, Clone, PartialEq)]
pub struct FollowSettings {
    /// Whether the body follows the torso on foot.
    pub enabled: bool,
    /// The torso's heading in the cockpit frame, radians, when estimated.
    pub torso: Option<f32>,
    /// How far the torso may turn from the body before the body turns, degrees.
    pub deadband_deg: f32,
}

impl FollowSettings {
    /// No following: the body turns with the turn input alone.
    pub const OFF: FollowSettings = FollowSettings {
        enabled: false,
        torso: None,
        deadband_deg: 0.0,
    };
}

/// The body's heading relative to the view, radians about the body's up axis, at the current tick
/// (`current`) or the previous one: zero unless the body turned under the view
/// ([`BodyFollow`]).
///
/// The body's heading is that of the root the pose pair's anchors captured for that side, the root
/// the view frame is built from, so the turn undoes exactly what the frame brings: the view's
/// heading is the held one however far the root jumped between the two sides, as a get-up's pose
/// matching turns it. Before any anchors are published it is the character's matrix's.
pub fn follow_offset(current: bool) -> f32 {
    let body = side_heading(current);
    BODY_YAW.lock().follow.offset(body, current)
}

/// The heading of the body frame on a side of the pose pair: the root of the anchors published for
/// that side, or the character's matrix at that tick without any.
fn side_heading(current: bool) -> f32 {
    match anchor_pair() {
        Some(pair) => {
            let geometry = if current {
                pair[1]
            } else {
                pair[0].previous_endpoint(pair[0], pair[1])
            };
            let (_, root, _) = geometry.root.to_scale_rotation_translation();
            heading(root)
        }
        None if current => heading(body_rotation_raw()),
        None => heading(body_rotation_from(|character| {
            glam::Mat4::from(character.m_WorldMatrixT0)
        })),
    }
}

/// The turn from the body frame to the view frame at the current tick (`current`) or the previous
/// one: `view = body × follow_turn`.
pub fn follow_turn(current: bool) -> Quat {
    Quat::from_rotation_y(-follow_offset(current))
}

/// Whether the body is following the torso, and the body's target heading relative to the view,
/// for the debug UI.
pub fn follow_status() -> (bool, f32) {
    let s = BODY_YAW.lock();
    (s.follow.following(), s.follow.target())
}

/// The frozen turn of the body under the view, radians, when the body has stopped following and
/// the turn is still to be folded into the cockpit baseline ([`bank`]). Held back while the body
/// frame filter is engaged or the swim levelling drops the body's tilt: both compose with the
/// turned body frame, so folding the turn out of it then would turn the view.
///
/// The end of the steps through a vehicle's entry or exit is always banked, even when nothing is
/// left to fold in, so that the seat lock's re-base has the head's heading at the settle.
pub(crate) fn pending_bank() -> Option<PendingBank> {
    if (body_frame_filter().engaged)() || head_participants().is_some_and(|p| (p.swimming)()) {
        return None;
    }
    let s = BODY_YAW.lock();
    if s.follow.following() {
        return None;
    }
    let yaw = s.follow.frozen();
    (yaw.abs() > BANK_MIN_RAD || s.settle.is_some()).then_some(PendingBank {
        yaw,
        settle: s.settle,
    })
}

/// A bank waiting for the next frame's top ([`pending_bank`]).
#[derive(Debug, Copy, Clone, PartialEq)]
pub(crate) struct PendingBank {
    /// The turn to fold into the baseline: below the minimum only for the end of the steps.
    pub yaw: f32,
    /// How the steps ended, when this bank is their end.
    pub settle: Option<SettleNote>,
}

impl PendingBank {
    /// Whether there is a turn to fold into the baseline, rather than only a settle to record.
    pub fn folds(&self) -> bool {
        self.yaw.abs() > BANK_MIN_RAD
    }
}

/// Whether the view is stepping toward the body through a vehicle's entry or exit
/// ([`BodyFollow`]): the steps own the view's yaw until they settle.
pub fn stepping() -> bool {
    BODY_YAW.lock().follow.is_stepping()
}

/// Take `yaw` of the frozen turn out of the composition, for the cockpit baseline that turned by
/// it in the same frame. The turn accumulator keeps the body's target where it was.
pub fn bank(yaw: f32) {
    let mut s = BODY_YAW.lock();
    s.follow.bank(yaw);
    s.yaw = s.yaw.map(|heading| wrap(heading + yaw));
    s.settle = None;
    drop(s);
    SWING.lock().fold(yaw);
}

/// The follow state for the readouts and the recording: how the view relates to the body, and the
/// body's heading relative to the view, radians.
pub fn follow_state() -> (FollowMode, f32) {
    let body = side_heading(true);
    let s = BODY_YAW.lock();
    (s.follow.mode(), s.follow.offset(body, true))
}

/// Whether the view's heading was held through a thrown body and through a tipped body on the last
/// tick, for the readouts and the recording.
pub fn follow_flags() -> (bool, bool) {
    let s = BODY_YAW.lock();
    (s.thrown, s.tipped)
}

/// The world heading the view faces now, radians, or `None` when the body's heading is not finite.
pub fn view_heading() -> Option<f32> {
    let body = heading(body_rotation_raw());
    let s = BODY_YAW.lock();
    let heading = wrap(body - s.follow.offset(body, true));
    heading.is_finite().then_some(heading)
}

/// Hold the view's world heading `heading` through a body turn the game makes under it, for the
/// follow tuning's `mount_hold_s` at most, so that the turn does not reach the camera: the stunt
/// entry that turns the body onto a vehicle and the stunting task's turn back. The hold ends when
/// the body has turned back within the release band or its time runs out.
pub fn hold_view_heading(heading: f32) {
    if !heading.is_finite() {
        return;
    }
    let hold_s = VIEW.get().follow.mount_hold_s;
    if !hold_s.is_finite() || hold_s <= 0.0 {
        return;
    }
    let heading = wrap(heading);
    let until = Instant::now() + Duration::from_secs_f32(hold_s);
    *HEADING_HOLD.lock() = Some(HeadingHold {
        heading,
        until,
        saw_turn: false,
    });
    tracing::info!(
        target: "headpose",
        heading_deg = heading.to_degrees(),
        hold_s,
        "headpose: holding the view's heading through the stunt entry"
    );
}

/// A frozen turn smaller than this is left in the composition rather than folded into the
/// baseline, radians.
const BANK_MIN_RAD: f32 = 1.0e-4;

/// The heading a stunt entry holds the view at while the game turns the body under it.
#[derive(Debug, Copy, Clone, PartialEq)]
struct HeadingHold {
    /// The view's world heading to keep, radians.
    heading: f32,
    /// When the hold ends regardless of the body's heading.
    until: Instant,
    /// Whether the body has turned away from the held heading since the hold began.
    saw_turn: bool,
}

/// The heading a stunt entry's hold keeps this tick, if any, releasing the hold once the body has
/// turned back to the held heading or the hold's time is up.
fn active_mount_hold(body: f32, now: Instant) -> Option<f32> {
    let mut slot = HEADING_HOLD.lock();
    let tuning = &VIEW.get().follow;
    let release = tuning.mount_hold_release_rad.max(0.0);
    let (heading, arrived, expired) = {
        let hold = slot.as_mut()?;
        let off = wrap(body - hold.heading);
        if off.abs() > release {
            hold.saw_turn = true;
        }
        (
            hold.heading,
            hold.saw_turn && off.abs() <= release,
            now >= hold.until,
        )
    };
    if arrived || expired {
        *slot = None;
        drop(slot);
        tracing::info!(
            target: "headpose",
            heading_deg = heading.to_degrees(),
            body_deg = body.to_degrees(),
            reason = if arrived {
                "the body returned to it"
            } else {
                "its time ran out"
            },
            "headpose: released the stunt entry's heading hold"
        );
        return None;
    }
    Some(heading)
}

/// The stunt entry's heading hold, if one is active ([`hold_view_heading`]).
static HEADING_HOLD: Mutex<Option<HeadingHold>> = Mutex::new(None);

/// Clear the body's turn under the view, for a recenter: the recenter makes the head's forward the
/// body's, so the view takes the body's heading from here, and the turn accumulator with it.
pub fn on_recenter() {
    let body = heading(body_rotation_raw());
    let mut s = BODY_YAW.lock();
    if s.follow.following() || s.follow.frozen() != 0.0 {
        s.yaw = s.yaw.map(|_| body);
    }
    s.follow.clear(body);
}

/// The desired body forward on the ground plane from the VR body-yaw accumulator, or `None` before
/// the accumulator has seeded (off foot, or the first on-foot tick has not run yet). Read by the
/// locomotion hook via [`crate::headpose::body_yaw_target`], exactly as the flatscreen latch target is.
///
/// The accumulator is the view's heading; the body is steered to it plus its target heading
/// relative to the view, which is zero unless the body follows the torso ([`BodyFollow`]).
pub fn body_yaw_target() -> Option<Vec3> {
    let s = BODY_YAW.lock();
    s.yaw.map(|yaw| direction(wrap(yaw + s.follow.target())))
}

/// How many times the mod has turned the body frame the cockpit composes onto in one tick, since
/// it loaded, wrapping: a snap turn's step, or a hard step of the view toward the body through a
/// vehicle's entry or exit ([`BodyFollow`]). It changes under the same lock as the heading it
/// turns, so a reader that sees the new count knows [`body_rotation`] jumped by a turn the player
/// did not make with their body.
pub fn rig_turn_count() -> u32 {
    RIG_TURNS.load(Ordering::Relaxed)
}

/// Count one turn of the body frame in one tick, for [`rig_turn_count`].
fn note_rig_turn() {
    RIG_TURNS.fetch_add(1, Ordering::Relaxed);
}

/// The turns counted for [`rig_turn_count`].
static RIG_TURNS: AtomicU32 = AtomicU32::new(0);

/// The VR body-yaw accumulator state (see [`advance_body_yaw`]).
static BODY_YAW: Mutex<VrBodyYaw> = Mutex::new(VrBodyYaw {
    yaw: None,
    snap_armed: true,
    follow: BodyFollow::new(),
    thrown: false,
    tipped: false,
    settle: None,
    thrown_held: false,
    recovery: None,
    recovery_steps: false,
});

struct VrBodyYaw {
    /// The accumulated world yaw (radians), or `None` while off foot / unseeded.
    yaw: Option<f32>,
    /// Whether a snap-turn step is armed (edge detection for [`VrTurnMode::Snap`]).
    snap_armed: bool,
    /// The body's turn under the view.
    follow: BodyFollow,
    /// Whether the last tick's body was thrown about, for the hold's log.
    thrown: bool,
    /// Whether the view held its heading through a tipped body on the last tick.
    tipped: bool,
    /// How the steps last ended, until the bank that records it ([`pending_bank`]).
    settle: Option<SettleNote>,
    /// Whether the view held its heading through a thrown or tipped body on the last tick.
    thrown_held: bool,
    /// The body's turn after a thrown body's hold ended off foot, while it lasts.
    recovery: Option<RecoveryTurn>,
    /// Whether the steps in progress began at such a recovery rather than at a vehicle's entry or
    /// exit: their end records no settle for the seat lock.
    recovery_steps: bool,
}

/// One tick's facts for [`VrBodyYaw::recovery_tick`].
#[derive(Debug, Copy, Clone, PartialEq)]
struct RecoveryFacts {
    /// Off foot and out of the water, where the view rides the body.
    off_foot: bool,
    /// Whether the view holds its heading through a thrown or tipped body this tick.
    thrown_hold: bool,
    /// Whether a vehicle's entry or exit animation turns the body: its own steps take over.
    vehicle_transition: bool,
    /// Whether the body frame filter holds the view, as through a grapple's reel: the filter
    /// cancels the body's turn itself.
    filtered: bool,
    /// The body's heading.
    body: f32,
    /// The tick's length, seconds.
    dt: f32,
}

impl VrBodyYaw {
    /// Fold in one tick of the body's recovery from a thrown body's hold, and return whether the
    /// view keeps stepping toward the body this tick rather than riding its turn. A hold that ends
    /// off foot (a ragdoll recovering into the wingsuit) hands the body to the game's recovery,
    /// which turns it to its flight's heading by up to half a turn; the view holds its heading
    /// through that turn and steps toward the body as at a vehicle's entry.
    fn recovery_tick(&mut self, facts: RecoveryFacts, tuning: &FollowTuning) -> bool {
        let released = std::mem::replace(&mut self.thrown_held, facts.thrown_hold)
            && !facts.thrown_hold
            && facts.off_foot
            && self.follow.is_stepping();
        if released && !facts.vehicle_transition && !facts.filtered {
            self.recovery = Some(RecoveryTurn::begin(facts.body));
            self.recovery_steps = true;
            tracing::info!(
                target: "headpose",
                body_deg = facts.body.to_degrees(),
                view_deg = wrap(facts.body - self.follow.offset(facts.body, true)).to_degrees(),
                "headpose: the view steps toward the body through its recovery from the hold"
            );
        }
        if !facts.off_foot || facts.thrown_hold || facts.vehicle_transition {
            self.recovery = None;
            self.recovery_steps &= facts.off_foot && !facts.vehicle_transition;
        }
        let Some(turn) = self.recovery.as_mut() else {
            return false;
        };
        if turn.step(facts.body, facts.dt, tuning) {
            return true;
        }
        tracing::info!(
            target: "headpose",
            seconds = turn.elapsed_s(),
            body_deg = facts.body.to_degrees(),
            "headpose: the body's turn after the hold is over"
        );
        self.recovery = None;
        false
    }

    /// Count and log what a tick did to the view's steps.
    fn note_steps(&mut self, outcome: Outcome, body: f32) {
        let recovery = self.recovery_steps;
        self.recovery_steps &= self.follow.is_stepping();
        if let Some(step) = outcome.step {
            note_rig_turn();
            tracing::info!(
                target: "headpose",
                step = step.index,
                target_deg = step.target.to_degrees(),
                applied_deg = step.applied.to_degrees(),
                remaining_deg = step.remaining.to_degrees(),
                facing_deg = step.facing.map(f32::to_degrees),
                body_deg = body.to_degrees(),
                "headpose: the view stepped toward {}",
                if recovery {
                    "the recovering body's heading"
                } else {
                    "the vehicle's forward"
                }
            );
        }
        if let Some(settled) = outcome.settled {
            if recovery {
                tracing::info!(
                    target: "headpose",
                    frozen_deg = settled.frozen.to_degrees(),
                    steps = settled.steps,
                    seconds = settled.seconds,
                    body_deg = body.to_degrees(),
                    "headpose: the view's steps after the recovery settled"
                );
                return;
            }
            self.settle = Some(SettleNote {
                steps: settled.steps,
                seconds: settled.seconds,
            });
            tracing::info!(
                target: "headpose",
                frozen_deg = settled.frozen.to_degrees(),
                steps = settled.steps,
                seconds = settled.seconds,
                body_deg = body.to_degrees(),
                "headpose: the view's steps settled"
            );
        }
    }
}

/// How the view's steps ended, for the bank that records it.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(crate) struct SettleNote {
    /// How many steps were taken.
    pub steps: u32,
    /// How long they ran, seconds.
    pub seconds: f32,
}

/// The local player character's world rotation, the body frame the cockpit pose composes onto.
/// Identity when there is no local character (loading screens), so the head still tracks in a
/// neutral upright frame. Filtered by the body frame filter: while the grapple reels in, for
/// example, the rotation the reel adds is cancelled from the composed view (issue #36), and the
/// HMD keeps full rotational authority. Consumers that steer the actual character rather than the
/// view must use [`body_rotation_raw`] instead.
///
/// The body's turn under the view ([`follow_turn`]) is taken out first, so the view keeps its
/// heading while the body follows the torso.
pub fn body_rotation() -> Quat {
    level_while_swimming((body_frame_filter().filter_rotation)(
        body_rotation_followed(),
    ))
}

/// The synthetic head frame before the body frame filter and swim levelling: the captured root
/// composed once with the filtered, bind-relative head rotation and the turn under the view.
/// The body frame filter advances against this same frame.
pub(crate) fn body_rotation_followed() -> Quat {
    let frame = anchor_pair().map_or_else(body_rotation_raw, |pair| pair[1].view_frame());
    frame * follow_turn(true)
}

/// The local player character's world rotation as the engine holds it, unfiltered. The body-yaw
/// accumulator seeds and clamps against this: it steers the real character, whose heading the
/// body frame filter's view frame does not track while it holds.
pub fn body_rotation_raw() -> Quat {
    body_rotation_from(|character| glam::Mat4::from(character.m_WorldMatrixT1))
}

/// The local player character's world rotation as of the previous sim tick (`m_WorldMatrixT0`), the
/// T0 twin of [`body_rotation`]. Used to compose the previous-tick side of the VR pose pair so the
/// engine's sub-frame interpolation smooths body rotation (vehicles, parachuting) rather than
/// stepping it at the tick rate.
pub fn body_rotation_prev() -> Quat {
    let frame = anchor_pair().map_or_else(
        || body_rotation_from(|character| glam::Mat4::from(character.m_WorldMatrixT0)),
        |pair| pair[0].previous_endpoint(pair[0], pair[1]).view_frame(),
    );
    level_while_swimming((body_frame_filter().filter_rotation)(
        frame * follow_turn(false),
    ))
}

/// Drop the body's pitch and roll from the view frame while swimming, leaving its yaw, so the camera
/// moves with the head alone and the body's dive pitch only steers the swim. The body frame
/// otherwise carries both into the view, and in water the dive control pitches the body toward
/// where the player is looking, so the two add and the view moves further than the head did. This
/// costs the surface bob. Deliberately scoped to swimming: a banking wingsuit wants its pitch and
/// roll in the view.
fn level_while_swimming(rotation: Quat) -> Quat {
    if !head_participants().is_some_and(|p| (p.swimming)()) {
        return rotation;
    }
    Quat::from_rotation_y(heading(rotation))
}

/// Extract the local player's world rotation from the world matrix `world_of` selects. Identity when
/// there is no local character (loading screens), so the head still tracks in a neutral upright
/// frame.
fn body_rotation_from(
    world_of: impl Fn(&jc3gi::character::character::Character) -> glam::Mat4,
) -> Quat {
    unsafe {
        let character = jc3gi::character::character::Character::GetLocalPlayerCharacter();
        match character.as_ref() {
            Some(character) => {
                let (_, rotation, _) = world_of(character).to_scale_rotation_translation();
                rotation
            }
            None => Quat::IDENTITY,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn follow_tuning() -> FollowTuning {
        VIEW.get().follow
    }

    #[test]
    fn a_body_tipped_past_the_limit_holds_and_is_released_lower() {
        let tuning = follow_tuning();
        let deg = |d: f32| d.to_radians();
        let hold = tuning.tipped_hold_deg;
        let release = tuning.tipped_release_deg;
        assert!(!tipped_hold(deg(hold - 1.0), false, true, &tuning));
        assert!(tipped_hold(deg(hold + 1.0), false, true, &tuning));
        // Once holding, it stays held down to the release angle.
        assert!(tipped_hold(deg(hold - 1.0), true, true, &tuning));
        assert!(tipped_hold(deg(release + 1.0), true, true, &tuning));
        assert!(!tipped_hold(deg(release - 1.0), true, true, &tuning));
        // Where a tipped body is flying, seated, or on the grapple, it never holds.
        assert!(!tipped_hold(deg(120.0), true, false, &tuning));
    }

    /// A body yaw state as the input tick keeps it, before any tick.
    fn body_yaw() -> VrBodyYaw {
        VrBodyYaw {
            yaw: None,
            snap_armed: true,
            follow: BodyFollow::new(),
            thrown: false,
            tipped: false,
            settle: None,
            thrown_held: false,
            recovery: None,
            recovery_steps: false,
        }
    }

    /// One off-foot input tick, as [`advance_body_yaw`] runs it: the view's heading after it.
    fn off_foot_tick(s: &mut VrBodyYaw, thrown: bool, body: f32, dt: f32) -> f32 {
        let recovering = s.recovery_tick(
            RecoveryFacts {
                off_foot: true,
                thrown_hold: thrown,
                vehicle_transition: false,
                filtered: false,
                body,
                dt,
            },
            &follow_tuning(),
        );
        let outcome = s.follow.tick(FollowTick {
            follow: false,
            heading: body,
            body,
            torso: None,
            deadband: 0.0,
            step: recovering,
            hold: thrown,
            hold_heading: None,
            facing: (!s.recovery_steps).then_some(0.4),
            dt,
        });
        s.note_steps(outcome, body);
        wrap(body - s.follow.offset(body, true))
    }

    #[test]
    fn a_recovery_into_the_suit_steps_the_view_rather_than_swinging_it() {
        let tuning = follow_tuning();
        let deg = |d: f32| d.to_radians();
        let dt = 1.0 / 75.0;
        let mut s = body_yaw();
        // The ragdoll tumbles with the view held at -120 degrees.
        let held = deg(-120.0);
        s.follow.tick(FollowTick {
            follow: true,
            heading: held,
            body: held,
            torso: None,
            deadband: 0.0,
            step: false,
            hold: false,
            hold_heading: None,
            facing: None,
            dt,
        });
        let mut body = deg(-53.0);
        for _ in 0..30 {
            let view = off_foot_tick(&mut s, true, body, dt);
            assert!(wrap(view - held).abs() < 1e-4);
        }
        // The suit recovers: the body turns 165 degrees in under half a second, and the view
        // holds its heading through the turn.
        for tick in 0..33 {
            if tick % 3 == 0 {
                body = wrap(body + deg(15.0));
            }
            let view = off_foot_tick(&mut s, false, body, dt);
            assert!(wrap(view - held).abs() < 1e-4, "tick {tick}");
        }
        assert!(s.recovery_steps);
        // Then it steps toward the body's heading, never by more than a step a tick, until the
        // view faces the body, and the end records no settle for a seat lock.
        let mut last = wrap(body - s.follow.offset(body, true));
        let mut steps = 0;
        for _ in 0..(10.0 / dt) as usize {
            let view = off_foot_tick(&mut s, false, body, dt);
            let turned = wrap(view - last).abs();
            assert!(turned <= tuning.step_rad + 1e-4, "{}", turned.to_degrees());
            if turned > 1e-4 {
                steps += 1;
            }
            last = view;
        }
        assert!(steps >= 3, "{steps}");
        assert!(!s.follow.is_stepping());
        assert!(!s.recovery_steps);
        assert!(s.settle.is_none());
        assert!(wrap(last - body).abs() <= tuning.step_settled_rad + 1e-4);
    }

    #[test]
    fn the_tilt_is_the_angle_of_the_up_axis_from_world_up() {
        assert!(body_tilt(Quat::from_rotation_y(1.2)).abs() < 1e-6);
        let lying = Quat::from_rotation_x(std::f32::consts::FRAC_PI_2);
        assert!((body_tilt(lying) - std::f32::consts::FRAC_PI_2).abs() < 1e-5);
        let inverted = Quat::from_rotation_z(std::f32::consts::PI);
        assert!((body_tilt(inverted) - std::f32::consts::PI).abs() < 1e-5);
        assert_eq!(body_tilt(Quat::from_xyzw(f32::NAN, 0.0, 0.0, 1.0)), 0.0);
    }

    /// With an upright body, identity cockpit orientation, and unit scale, the world pose is the
    /// anchor plus the cockpit translation, oriented by the body.
    #[test]
    fn upright_body_passes_cockpit_through() {
        let anchor = Vec3::new(10.0, 2.0, -5.0);
        let cockpit_pos = Vec3::new(0.1, 0.0, -0.2);
        let pose = compose(cockpit_pos, Quat::IDENTITY, Quat::IDENTITY, anchor, 1.0);
        assert!((pose.position - (anchor + cockpit_pos)).length() < 1e-6);
        assert!((pose.orientation.dot(Quat::IDENTITY).abs() - 1.0).abs() < 1e-6);
    }

    /// The body rotation carries both the cockpit translation and orientation: a 90° body yaw
    /// rotates the cockpit's forward lean into the body's new facing.
    #[test]
    fn body_rotation_carries_cockpit() {
        let anchor = Vec3::ZERO;
        let cockpit_pos = Vec3::new(0.0, 0.0, -1.0);
        let body = Quat::from_rotation_y(std::f32::consts::FRAC_PI_2);
        let pose = compose(cockpit_pos, Quat::IDENTITY, body, anchor, 1.0);
        // +Y yaw of 90° maps forward -Z to -X.
        assert!((pose.position - Vec3::new(-1.0, 0.0, 0.0)).length() < 1e-5);
    }

    /// World scale scales only the translation, not the orientation.
    #[test]
    fn world_scale_scales_translation() {
        let pose = compose(
            Vec3::new(0.0, 0.0, -0.5),
            Quat::IDENTITY,
            Quat::IDENTITY,
            Vec3::ZERO,
            2.0,
        );
        assert!((pose.position - Vec3::new(0.0, 0.0, -1.0)).length() < 1e-6);
    }
}
