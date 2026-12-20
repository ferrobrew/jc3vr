//! The stable view anchor's engine side: decides when the on-foot view hangs from Rico's root, feeds
//! the neutral capture, and composes the anchors the headpose receives. Called from the pre-solve
//! anchor capture at the entry of the pose-finalization pass (`hooks::character::body_ik`), once
//! per sim tick, with the animated anchors it measured. The pure parts are in
//! [`crate::controllers::locomotion::view`], [`crate::controllers::locomotion::view_follow`],
//! [`crate::controllers::locomotion::ride`], and [`crate::controllers::locomotion::swing`].

use body_rig::math::angle::heading;
use glam::{Mat4, Quat, Vec3};
use jc3gi::character::character::{AimState, Character, SafeBoneIndex};
use jc3vr_core::{hooks::in_gameplay, published::Stamp};
use jc3vr_view::{
    headpose::{Anchors, HeadMode, Source, head_mode, source, view_heading},
    vr::VR_CONFIG,
};
use parking_lot::Mutex;

pub use crate::controllers::locomotion::view_follow::HeldSource;
use crate::{
    controllers::{
        body::procedural::{
            authority::{Case, classify_locked},
            is_standing_idle,
            state::StateTracker,
            torso_weight,
        },
        facts::lock,
        locomotion::{
            config::LOCOMOTION_CONFIG,
            ride::{
                BodyPitch, PitchRide, RideGroup, TorsoJoints, body_pitch, is_canopy_opening,
                is_lying, ride_angle, ride_group,
            },
            status as locomotion_status,
            swing::{
                self, BankPitch, CanopySwing, bank_and_pitch, swings, swung_up, tilt_rotation,
                turn_rate,
            },
            tuning::LOCOMOTION,
            view::{
                Eligibility, Handover, HeightFilter, LockHold, Neutral, NeutralCapture, blend,
                face_clear, face_offset, is_wingsuit_opening, neck_model_anchors, stable_anchors,
            },
            view_follow::{
                CameraHead, Escape, FollowGain, HeadFollower, Recovery, escape_distance,
            },
        },
        mode::{AirborneVariant, Mode, OnFootVariant, current as current_mode},
        scheme,
        telemetry::report,
    },
    hooks::{
        animation::{active_state_type_id, getup::take_recovery},
        character::pose::LivePose,
    },
    tuning::FRESHNESS,
};

/// What the stable anchor did on its last tick, for the debug UI.
#[derive(Debug, Copy, Clone, PartialEq, Default)]
pub struct AnchorStatus {
    /// The weight of the root-fixed anchor against the animated head: one on foot once the neutral
    /// head is measured, zero in a vehicle, a long fall, a ragdoll, or a swim.
    pub weight: f32,
    /// Whether the view should hang from the root this tick.
    pub eligible: bool,
    /// Whether Rico is on foot on the ground, out of a ragdoll and the water, whatever the
    /// settings say.
    pub on_ground: bool,
    /// Whether Rico is off the ground on foot, from the jump's grace on: a jump, a step off a
    /// ledge, or a fall the mode detection has not reported yet. Read only in the headset with the
    /// controllers on.
    pub airborne: bool,
    /// The measured neutral head, neck, and eyes, model space.
    pub neutral: Option<Neutral>,
    /// The seconds of standing still sampled toward the measurement.
    pub capture_progress: f32,
    /// The smoothed root height minus the raw one, metres: what the height smoothing hides.
    pub height_offset: f32,
    /// The head the held view hangs from, when it is held at all.
    pub held: Option<HeldSource>,
    /// Whether the held view is following Rico's animated head rather than the root.
    pub escaped: bool,
    /// How far the animated head is from the neutral head over the root, as the escape measures
    /// it, metres.
    pub escape_distance_m: f32,
    /// Who rides Rico's pitch in the case, when the view rides it.
    pub ride: Option<RideGroup>,
    /// The pitch the view rides, degrees, positive down.
    pub ride_deg: f32,
    /// Rico's animated pitch, degrees, positive face down, when it was measured.
    pub body_pitch_deg: Option<f32>,
    /// The share of Rico's pitch the view takes in the ride's group, from 0 to 1, by the body's
    /// pitch: less than the tumble's once he lies in a crash's ragdoll.
    pub ride_share: f32,
    /// How far the held head stands along the root's own up rather than the world's, from 0 to 1:
    /// the canopy's swing.
    pub swing: f32,
    /// The root's tilt from upright, degrees.
    pub root_tilt_deg: f32,
    /// How much of the root's tilt the view's frame takes, from 0 to 1: the canopy's tilt.
    pub tilt: f32,
    /// The bank the view's frame takes with the canopy, degrees, positive banking right.
    pub view_bank_deg: f32,
    /// The pitch the view's frame takes with the canopy, degrees, positive pitching down.
    pub view_pitch_deg: f32,
}

/// The last tick's status.
pub fn status() -> AnchorStatus {
    STATE.lock().status
}

/// Forget the measured neutral head so that the next stretch of standing still measures it again.
pub fn remeasure() {
    let mut state = STATE.lock();
    state.neutral = None;
    state.capture.interrupt();
}

/// The animated torso's joints the view's pitch ride reads ([`TorsoJoints`]), from `pose`, the
/// local character's pose at the entry of its pose-finalization pass, before the procedural torso
/// poses it. `None` where the skeleton lacks one.
///
/// # Safety
///
/// `character` must be the live local character that owns `pose`, on the thread running the pass.
pub(crate) unsafe fn torso_joints(
    character: &Character,
    pose: &LivePose<'_>,
) -> Option<TorsoJoints> {
    let joint = |bone: SafeBoneIndex| {
        // SAFETY: the caller's.
        let index = pose.safe_index(unsafe { character.GetSafeIndex(bone) })?;
        let joint = pose.read(index)?;
        Some(Vec3::from_array(joint.m_Translation.data)).filter(|point| point.is_finite())
    };
    Some(TorsoJoints {
        hips: joint(SafeBoneIndex::HIPS)?,
        left_leg: joint(SafeBoneIndex::LEFT_UP_LEG)?,
        right_leg: joint(SafeBoneIndex::RIGHT_UP_LEG)?,
    })
}

/// Turn the animated anchors into the ones the view hangs from. `model` is this tick's animated
/// head, neck, and eye midpoint in model space, which feeds the neutral measurement, and `torso`
/// the animated torso's joints ([`torso_joints`]), which the pitch ride measures. `dt` is the
/// pass's step.
///
/// # Safety
///
/// `character` must be the live local character, at the entry of its pose-finalization pass.
pub(crate) unsafe fn stabilize(
    character: &Character,
    animated: Anchors,
    model: Neutral,
    torso: Option<TorsoJoints>,
    dt: f32,
) -> Stabilized {
    let tuning = &LOCOMOTION.get().anchor;
    let controllers_enabled = scheme::enabled();
    let world_scale = VR_CONFIG.lock().world_scale;
    let now = Stamp::now();
    let locomotion = locomotion_status();
    let grounded = locomotion.fresh(now);
    let detection = current_mode();
    let traversing = detection.traversal.is_some();
    let on_ground = if controllers_enabled {
        detection.mode == Mode::OnFoot(OnFootVariant::Ground) && !traversing
    } else {
        head_mode() == HeadMode::OnFoot
    };
    let falling = controllers_enabled
        && detection.mode == Mode::Airborne(AirborneVariant::Falling)
        && !traversing;
    // In the headset the procedural body's hand-over table says who moves the body, read with the
    // anchor's own history; the movement task's stamp it reads is written only then. Elsewhere the
    // mode alone decides. The table's lock case comes from the grapple's own fact, as the
    // procedural body reads it, held over the release's few ticks of traversal.
    let (mut tracker, mut lock_hold) = {
        let state = STATE.lock();
        (state.tracker, state.lock_hold)
    };
    let mut airborne = false;
    let case = (controllers_enabled && source() == Source::Vr).then(|| {
        let step = if dt.is_finite() { dt.max(0.0) } else { 0.0 };
        // SAFETY: the pass's entry, on the thread running it.
        let mut read =
            unsafe { tracker.read(character, &locomotion, now, step, tuning.jump_grace_s) };
        // A few ticks' jitter in the task's stamp does not hand the view over and back.
        read.movement_task = locomotion.at.is_some_and(|at| {
            now.saturating_duration_since(at).as_secs_f32()
                <= FRESHNESS.get().locomotion.movement_task_grace_s
        });
        airborne = read.jump || read.flight;
        let locked = lock_hold.step(lock::holds(), step, tuning.lock_release_hold_s);
        classify_locked(&read, locked)
    });
    let ragdoll = character.m_CurrentMotionState == Character::MOTION_STATE_RAGDOLL
        || character.m_CurrentMotionState == Character::MOTION_STATE_SWIMMING;
    let aiming = character
        .m_AimFlags
        .intersects(AimState::m_AimingWeapon | AimState::m_AimingGrapple);
    let world_t0 = Mat4::from(character.m_WorldMatrixT0);
    let world_t1 = Mat4::from(character.m_WorldMatrixT1);
    // Read before the anchor's own lock: the view's heading and the switches take theirs.
    let (ride_enabled, swing_enabled, tilt_enabled) = LOCOMOTION_CONFIG.query(|config| {
        (
            config.ride.enabled,
            config.ride.canopy_swing,
            config.ride.canopy_tilt,
        )
    });
    let view_yaw = view_heading();

    let mut state = STATE.lock();
    state.tracker = tracker;
    state.lock_hold = lock_hold;
    if on_ground && grounded {
        state.grounded_at = Some(now);
    }
    let in_grace = state
        .grounded_at
        .is_some_and(|at| now.saturating_duration_since(at).as_secs_f32() <= tuning.jump_grace_s);
    // SAFETY: the pass's entry, on the thread running it.
    let rule_state = unsafe { active_state_type_id(character) };
    // Through the wingsuit's opening the view is held upright on the followed head, as through a
    // ragdoll: the clip lays Rico prone and the game pitches the root toward the flight, and the
    // view's frame would turn with the root. The canopy's opening out of the suit is held there
    // too: its root keeps the suit's bank while the clip swings Rico into the harness, and a head
    // held straight above that root stands a metre to the side of his.
    let opening = rule_state.is_some_and(|state| match case {
        Some(Case::Wingsuit) => is_wingsuit_opening(state),
        Some(Case::Parachute) => is_canopy_opening(state),
        _ => false,
    });
    let eligible = Eligibility {
        enabled: in_gameplay(),
        ragdoll,
        on_ground,
        falling_in_grace: falling && in_grace,
        case,
    }
    .root_fixed()
        || (opening && in_gameplay());
    let follows = case.is_some_and(Case::view_follows_head) || opening;
    // Under the canopy the held head swings with Rico's body, along the root's own up. The swing
    // eases only while the view hangs from that head, on this tick and the last; where the view
    // follows the animated head (an opening, a ragdoll) or is not held, it changes at once, so the
    // follower and the handover start from wherever the view is.
    let root_up = world_t1.y_axis.truncate();
    let under_canopy = source() == Source::Vr && swing_enabled && swings(case, opening);
    let swing_eases = state.held == Some(HeldSource::Root) && !follows;
    let swing_tuning = &LOCOMOTION.get().canopy_swing;
    let swing_weight = state.swing.step(
        under_canopy,
        swing_eases,
        dt,
        swing_tuning.share,
        swing_tuning.ease_s,
    );
    let measuring = Measuring {
        unmeasured: state.neutral.is_none(),
        eligible,
        on_ground,
        grounded,
        aiming,
        still: locomotion.standing_still(),
        standing_idle: rule_state.is_some_and(is_standing_idle),
    }
    .holds();
    if measuring {
        if let Some(neutral) = state.capture.push(model, dt, tuning.capture_s) {
            log_neutral(&neutral, rule_state);
            state.neutral = Some(neutral);
        }
    } else {
        state.capture.interrupt();
    }

    // The smoothing holds only while the proxy stands on the ground this tick: the movement
    // task's stamp outlives a takeoff by a few ticks, and following a jump's rise for those would
    // hold the view down and then let it go at once.
    // SAFETY: the pass's entry, on the thread running it.
    let supported = on_ground && !unsafe { character.IsInAir() };
    let height = state
        .height
        .step(world_t1.w_axis.y, dt, eligible && supported);
    let measured = state.neutral.is_some();
    // Out of an opening the suit's attitude comes into the view over the slower release.
    if opening {
        state.opening_release = true;
    } else if eligible {
        state.opening_release = false;
    }
    let blend_s = if state.opening_release {
        tuning.opening_release_s
    } else {
        tuning.blend_s
    };
    let weight = state.handover.step(eligible && measured, dt, blend_s);
    if weight <= 0.0 {
        state.opening_release = false;
    }
    // Where a clip carries the head, the eyes are held out in front of its face.
    let posed = case.is_some_and(Case::game_poses_body);
    let head_may_lie = case.is_none_or(Case::head_may_lie);
    let clear = state.face_clear.step(posed, dt, tuning.blend_s);
    let cleared = face_clear(&animated, &model, tuning.face_clearance_m * clear);
    state.status = AnchorStatus {
        weight,
        eligible,
        on_ground: on_ground && grounded && !ragdoll,
        airborne,
        neutral: state.neutral,
        capture_progress: state.capture.progress(),
        height_offset: height.current - world_t1.w_axis.y,
        held: None,
        escaped: false,
        escape_distance_m: 0.0,
        ride: None,
        ride_deg: 0.0,
        body_pitch_deg: None,
        ride_share: 0.0,
        swing: swing_weight,
        root_tilt_deg: swing::tilt(root_up).to_degrees(),
        tilt: 0.0,
        view_bank_deg: 0.0,
        view_pitch_deg: 0.0,
    };
    let stable = weight > 0.0;
    if stable != state.stable {
        state.stable = stable;
        tracing::debug!(
            target: "controllers",
            stable,
            "locomotion: the view anchor hands over",
        );
    }
    let stable_target = state
        .neutral
        .filter(|_| weight > 0.0)
        .map(|neutral| stable_anchors(&neutral, world_t0, world_t1, height, swing_weight));
    let swing_offset = state.neutral.map_or(0.0, |neutral| {
        swing::offset(swung_up(root_up, swing_weight), neutral.head.y)
    });
    state.swing_spell.step(SwingTick {
        active: under_canopy || swing_weight > 0.0,
        swing: swing_weight,
        tilt: swing::tilt(root_up),
        offset_m: swing_offset,
        eased: swing_eases,
        dt,
        case,
    });
    if source() == Source::Vr {
        // A ragdoll, a get-up, a death, and a landing that carries the head well away from the
        // root hang the held view from the followed animated head rather than over the root.
        let away = stable_target.map_or(Vec3::ZERO, |stable| animated.head - stable.head);
        let distance = escape_distance(away);
        // An instant recovery from a ragdoll stands Rico up while his pose still lies on the
        // ground: the view cuts to the root with him, and stays there as the pose rises under it.
        if take_recovery() {
            state.recovery.begin();
        }
        let cut = state.recovery.step(follows, distance);
        if cut {
            state.follower.reset();
            state.escape = Escape::new();
            state.ride.cut();
            state.lying = Handover::new();
        }
        // Where the game's animation or physics pitches the body under the held view, the view
        // rides the body's pitch, and while Rico is thrown about it follows his head tightly.
        let group = case
            .filter(|_| ride_enabled)
            .and_then(|case| ride_group(case, rule_state));
        let (_, root_rotation, _) = world_t1.to_scale_rotation_translation();
        let body = torso.and_then(|torso| {
            body_pitch(
                root_rotation * (model.neck - torso.hips),
                root_rotation * (torso.right_leg - torso.left_leg),
            )
        });
        let view_yaw = view_yaw.unwrap_or(heading(root_rotation));
        let view_right = Quat::from_rotation_y(view_yaw) * Vec3::X;
        let ride_tuning = &LOCOMOTION.get().ride;
        // Once a thrown body lies with its head in its shoulders, the view takes less of its pitch,
        // eased in and out.
        let lying = state.lying.step(
            group == Some(RideGroup::Tumble) && rule_state.is_some_and(is_lying),
            dt,
            ride_tuning.lying_ease_s,
        );
        let target = match group {
            Some(group) => body.map(|body| ride_angle(body, view_right, group, lying, ride_tuning)),
            None => Some(0.0),
        };
        let ride_angle_now = state.ride.step(target, dt, ride_tuning);
        // Under the canopy the view's frame takes the root's tilt as well, its bank and its pitch,
        // by its own share, as the least detachment from the swinging body. A held frame shows
        // every change of the tilt, so its share eases whenever the view is held at all, and
        // changes at once only where the frame is the root's own.
        let tilt_tuning = &LOCOMOTION.get().canopy_tilt;
        let tilts = tilt_enabled && swings(case, opening);
        let tilt_eases = weight > 0.0;
        let tilt_weight =
            state
                .tilt
                .step(tilts, tilt_eases, dt, tilt_tuning.share, tilt_tuning.ease_s);
        let canopy_tilt = tilt_rotation(root_up, tilt_weight);
        let view_tilt = bank_and_pitch(canopy_tilt, view_yaw);
        let tilt_rate = turn_rate(state.last_tilt, canopy_tilt, dt);
        state.tilt_spell.step(TiltTick {
            active: tilts || tilt_weight > 0.0,
            weight: tilt_weight,
            tilt: view_tilt,
            rate: tilt_rate,
            eased: tilt_eases,
            dt,
            case,
        });
        state.last_tilt = canopy_tilt;
        let ride = (canopy_tilt * Quat::from_axis_angle(view_right, -ride_angle_now)).normalize();
        state.spell.step(RideTick {
            group,
            body,
            ride: ride_angle_now,
            lying,
            dt,
            cut,
            case,
        });
        let gain = if group == Some(RideGroup::Tumble) {
            FollowGain::tight()
        } else {
            FollowGain::eased()
        };
        let may_escape = case.is_some_and(Case::view_may_escape) && !state.recovery.holds_root();
        // A handover from a case that held the view on the animated head (a wingsuit, a vehicle)
        // with that head far from the root's starts on it, and the view returns to the root once
        // Rico's head is over it, rather than cutting through the body as the weight comes in.
        // Likewise, a get-up or a death that ends with the head still away from the root (the case
        // reads as on foot again) keeps the view on the head until it comes back over the root,
        // rather than sliding the view back at once.
        let left_follow = state.held == Some(HeldSource::Head) && !follows;
        if stable_target.is_some() && may_escape && (state.held.is_none() || left_follow) {
            state.escape.seed(away);
        }
        let escaped = state.escape.step(weight > 0.0 && may_escape, distance, dt);
        // A case that hands the view back to the animated head while it follows the head (a
        // ragdoll recovering into the wingsuit) blends out from the followed head, which is where
        // the animated head is, rather than from over the root a metre away.
        let leaving_head = !eligible && state.held == Some(HeldSource::Head);
        let held = if follows || escaped || leaving_head {
            HeldSource::Head
        } else {
            HeldSource::Root
        };
        let camera_head = CameraHead::of(stable_target.is_some().then_some(held));
        if state.camera_head != Some(camera_head) {
            state.camera_head = Some(camera_head);
            report("view", None, "the camera's head changes", || {
                Some(format!(
                    "head={} case={} eligible={eligible} measured={measured} \
                     opening={opening} weight={weight:.2} escaped={escaped} \
                     escape_distance_m={distance:.3} torso_weight={:.2} recovery_cut={cut} \
                     ride={} ride_deg={:.1} swing={swing_weight:.2} tilt={tilt_weight:.2}",
                    camera_head.label(),
                    case.map_or("none", Case::label),
                    torso_weight(),
                    group.map_or("none", RideGroup::label),
                    ride_angle_now.to_degrees(),
                ))
            });
        }
        let stable_target = match stable_target {
            Some(stable) => {
                state.held = Some(held);
                let pair = state
                    .follower
                    .step(held, stable.head, animated.head, dt, gain);
                Some(Anchors {
                    head: pair.current,
                    head_prev: pair.previous,
                    neck: pair.current + (stable.neck - stable.head),
                    eye_arm: stable.eye_arm,
                })
            }
            None => {
                state.held = None;
                state.follower.reset();
                None
            }
        };
        state.status.held = state.held;
        state.status.escaped = escaped;
        state.status.escape_distance_m = distance;
        state.status.ride = group;
        state.status.ride_deg = ride_angle_now.to_degrees();
        state.status.body_pitch_deg = body.map(|body| body.pitch.to_degrees());
        state.status.ride_share = group.map_or(0.0, |group| {
            group.share(body.map_or(0.0, |body| body.pitch), lying, ride_tuning)
        });
        state.status.tilt = tilt_weight;
        state.status.view_bank_deg = view_tilt.bank.to_degrees();
        state.status.view_pitch_deg = view_tilt.pitch.to_degrees();
        // The headset's view takes only the camera's anchors: the body's pose and IK keep the
        // animated head, so the head bone stays on the animation while the view does not bob.
        // Under the neck model the eyes hang from the neutral head as the body's head target
        // assumes, so the head bone lands on the camera's neck pivot.
        return Stabilized {
            anatomy: animated,
            camera: stable_target
                .as_ref()
                .map(|stable| blend(&animated, &neck_model_anchors(stable, world_scale), weight)),
            weight,
            ride,
            head_may_lie,
            face_offset: face_offset(&model, tuning.face_clearance_m * clear),
        };
    }
    let Some(stable) = stable_target else {
        return Stabilized {
            anatomy: cleared,
            camera: None,
            weight,
            ride: Quat::IDENTITY,
            head_may_lie,
            face_offset: Vec3::ZERO,
        };
    };
    Stabilized {
        anatomy: blend(&cleared, &stable, weight),
        camera: None,
        weight,
        ride: Quat::IDENTITY,
        head_may_lie,
        face_offset: Vec3::ZERO,
    }
}

/// The anchors the pose publishes: the anatomy's, and the camera's while the headset's view hangs
/// from the root instead of the animated head.
pub(crate) struct Stabilized {
    pub(crate) anatomy: Anchors,
    /// The camera's anchors, `None` where the camera uses [`anatomy`](Self::anatomy).
    pub camera: Option<Anchors>,
    /// The root-held anchor's weight against the animated head, from zero to one.
    pub weight: f32,
    /// The turn the held view rides with Rico's body, a world-space rotation the camera's frame
    /// takes by [`weight`](Self::weight): the body's pitch about the view's level right axis and,
    /// under the canopy, the root's tilt. The identity outside the headset.
    pub(crate) ride: Quat,
    /// Whether the case may carry Rico's head down to the ground ([`Case::head_may_lie`]), where
    /// the view's floor applies. Always outside the headset's cases.
    pub(crate) head_may_lie: bool,
    /// In the headset, the eyes' clearance out in front of the animated face, model space, still to
    /// be added to the eye arm once the arm is expressed in the filtered head frame (the headset's
    /// eye arm is rebuilt in that frame after this returns, so the clearance cannot ride
    /// [`anatomy`](Self::anatomy) as it does elsewhere). Zero outside the headset, where
    /// [`anatomy`](Self::anatomy) already carries it.
    pub(crate) face_offset: Vec3,
}

/// How long after leaving the ground the anchor stays on the root, seconds (the locomotion tuning's
/// `anchor.jump_grace_s`), which the procedural body's hand-over table reads a jump by too.
pub(crate) fn jump_grace_s() -> f32 {
    LOCOMOTION.get().anchor.jump_grace_s
}

struct State {
    neutral: Option<Neutral>,
    capture: NeutralCapture,
    height: HeightFilter,
    handover: Handover,
    /// The weight of the face clearance, in while a clip poses the body.
    face_clear: Handover,
    /// The hand-over table's history for the anchor's own reads, apart from the procedural body's.
    tracker: StateTracker,
    /// The grapple line's lock as the view reads it, held over the release.
    lock_hold: LockHold,
    /// Whether the view is releasing a wingsuit opening's hold, over the slower release.
    opening_release: bool,
    grounded_at: Option<Stamp>,
    /// Whether the root-fixed anchor had any weight last tick, for the handover log.
    stable: bool,
    /// The held view's head, over the root or following the animated head.
    follower: HeadFollower,
    /// Whether a landing or a one-off has carried the head away long enough to follow it.
    escape: Escape,
    /// An instant recovery from a ragdoll the view cuts to the root for.
    recovery: Recovery,
    /// The head the held view hung from last tick, while it was held.
    held: Option<HeldSource>,
    /// The head the camera hung from last tick, for the diagnostic of its changes.
    camera_head: Option<CameraHead>,
    /// The pitch the held view rides with the body.
    ride: PitchRide,
    /// The weight of the ride's share for a body that lies, against the tumble's.
    lying: Handover,
    /// The ride's spell, for its log lines.
    spell: RideSpell,
    /// How far the held head swings with the canopy.
    swing: CanopySwing,
    /// The swing's spell, for its log lines.
    swing_spell: SwingSpell,
    /// How much of the root's tilt the view's frame takes with the canopy.
    tilt: CanopySwing,
    /// The tilt the view's frame took last tick, for its rate.
    last_tilt: Quat,
    /// The tilt's spell, for its log lines.
    tilt_spell: TiltSpell,
    status: AnchorStatus,
}

static STATE: Mutex<State> = Mutex::new(State {
    neutral: None,
    capture: NeutralCapture::new(),
    height: HeightFilter::new(),
    handover: Handover::new(),
    face_clear: Handover::new(),
    tracker: StateTracker::new(),
    lock_hold: LockHold::new(),
    opening_release: false,
    grounded_at: None,
    stable: false,
    follower: HeadFollower::new(),
    escape: Escape::new(),
    recovery: Recovery::Idle,
    held: None,
    camera_head: None,
    ride: PitchRide::new(),
    lying: Handover::new(),
    spell: RideSpell::new(),
    swing: CanopySwing::new(),
    swing_spell: SwingSpell::new(),
    tilt: CanopySwing::new(),
    last_tilt: Quat::IDENTITY,
    tilt_spell: TiltSpell::new(),
    status: AnchorStatus {
        weight: 0.0,
        eligible: false,
        on_ground: false,
        airborne: false,
        neutral: None,
        capture_progress: 0.0,
        height_offset: 0.0,
        held: None,
        escaped: false,
        escape_distance_m: 0.0,
        ride: None,
        ride_deg: 0.0,
        body_pitch_deg: None,
        ride_share: 0.0,
        swing: 0.0,
        root_tilt_deg: 0.0,
        tilt: 0.0,
        view_bank_deg: 0.0,
        view_pitch_deg: 0.0,
    },
});

/// A spell of the view riding the body's pitch in one group, for the log: its start, with the
/// case and the body's pitch, and its end, with its length and the largest pitches it saw.
#[derive(Debug, Copy, Clone, PartialEq)]
struct RideSpell {
    group: Option<RideGroup>,
    seconds: f32,
    /// How long of it the lying share had any weight, seconds.
    lying_s: f32,
    /// The largest pitch the view rode, radians, by magnitude.
    peak_ride: f32,
    /// The largest body pitch it measured, radians, by magnitude.
    peak_body: f32,
}

/// One tick of the ride, for its spell.
#[derive(Debug, Copy, Clone, PartialEq)]
struct RideTick {
    group: Option<RideGroup>,
    /// The body's pitch, when it was measured.
    body: Option<BodyPitch>,
    /// The view's ridden pitch, radians.
    ride: f32,
    /// The weight of the lying share.
    lying: f32,
    dt: f32,
    /// Whether the view was cut to the root.
    cut: bool,
    case: Option<Case>,
}

impl RideSpell {
    const fn new() -> Self {
        Self {
            group: None,
            seconds: 0.0,
            lying_s: 0.0,
            peak_ride: 0.0,
            peak_body: 0.0,
        }
    }

    /// Fold in one tick of the ride, and log a spell's start and end.
    fn step(&mut self, tick: RideTick) {
        let RideTick {
            group,
            body,
            ride,
            lying,
            dt,
            cut,
            case,
        } = tick;
        if group != self.group {
            if let Some(ended) = self.group {
                let spell = *self;
                report(
                    "view",
                    None,
                    "the view's ride of the body's pitch ends",
                    || {
                        Some(format!(
                            "group={} seconds={:.2} lying_s={:.2} peak_ride_deg={:.1} \
                             peak_body_pitch_deg={:.1} ride_deg={:.1} cut={cut} case={}",
                            ended.label(),
                            spell.seconds,
                            spell.lying_s,
                            spell.peak_ride.to_degrees(),
                            spell.peak_body.to_degrees(),
                            ride.to_degrees(),
                            case.map_or("none", Case::label),
                        ))
                    },
                );
            }
            *self = Self::new();
            self.group = group;
            if let Some(started) = group {
                report("view", None, "the view rides the body's pitch", || {
                    Some(format!(
                        "group={} case={} body_pitch_deg={} ride_deg={:.1}",
                        started.label(),
                        case.map_or("none", Case::label),
                        body.map_or_else(
                            || "unmeasured".to_owned(),
                            |body| format!("{:.1}", body.pitch.to_degrees())
                        ),
                        ride.to_degrees(),
                    ))
                });
            }
        }
        if self.group.is_some() {
            let dt = if dt.is_finite() { dt.max(0.0) } else { 0.0 };
            self.seconds += dt;
            if lying > 0.0 {
                self.lying_s += dt;
            }
            if ride.abs() > self.peak_ride.abs() {
                self.peak_ride = ride;
            }
            if let Some(body) = body.filter(|body| body.pitch.abs() > self.peak_body.abs()) {
                self.peak_body = body.pitch;
            }
        }
    }
}

/// A spell of the view swinging with the canopy, for the log: its start, with the case and the
/// root's tilt, and its end, with its length, the largest tilt, and the furthest the held head
/// stood from straight above the root.
#[derive(Debug, Copy, Clone, PartialEq)]
struct SwingSpell {
    active: bool,
    seconds: f32,
    /// The largest tilt of the root, radians.
    peak_tilt: f32,
    /// The furthest the held head stood from straight above the root, metres.
    peak_offset_m: f32,
}

/// One tick of the canopy's swing, for its spell.
#[derive(Debug, Copy, Clone, PartialEq)]
struct SwingTick {
    /// Whether the view swings with the canopy, or its swing is still going.
    active: bool,
    /// The swing's weight.
    swing: f32,
    /// The root's tilt from upright, radians.
    tilt: f32,
    /// How far the held head stands from straight above the root, metres.
    offset_m: f32,
    /// Whether a change of the swing eases rather than happening at once.
    eased: bool,
    dt: f32,
    case: Option<Case>,
}

impl SwingSpell {
    const fn new() -> Self {
        Self {
            active: false,
            seconds: 0.0,
            peak_tilt: 0.0,
            peak_offset_m: 0.0,
        }
    }

    /// Fold in one tick of the swing, and log a spell's start and end.
    fn step(&mut self, tick: SwingTick) {
        let SwingTick {
            active,
            swing,
            tilt,
            offset_m,
            eased,
            dt,
            case,
        } = tick;
        if active != self.active {
            if active {
                *self = Self::new();
                report("view", None, "the view swings with the canopy", || {
                    Some(format!(
                        "case={} tilt_deg={:.1} swing={swing:.2} eased={eased}",
                        case.map_or("none", Case::label),
                        tilt.to_degrees(),
                    ))
                });
            } else {
                let spell = *self;
                report(
                    "view",
                    None,
                    "the view's swing with the canopy ends",
                    || {
                        Some(format!(
                            "seconds={:.2} peak_tilt_deg={:.1} peak_offset_m={:.2} tilt_deg={:.1} \
                         eased={eased} case={}",
                            spell.seconds,
                            spell.peak_tilt.to_degrees(),
                            spell.peak_offset_m,
                            tilt.to_degrees(),
                            case.map_or("none", Case::label),
                        ))
                    },
                );
            }
            self.active = active;
        }
        if self.active {
            self.seconds += if dt.is_finite() { dt.max(0.0) } else { 0.0 };
            if tilt.is_finite() && tilt > self.peak_tilt {
                self.peak_tilt = tilt;
            }
            if offset_m.is_finite() && offset_m > self.peak_offset_m {
                self.peak_offset_m = offset_m;
            }
        }
    }
}

/// A spell of the view's frame tilting with the canopy, for the log: its start, with the case and
/// the bank and pitch it takes, and its end, with its length, the largest bank and pitch, and the
/// fastest the frame turned.
#[derive(Debug, Copy, Clone, PartialEq)]
struct TiltSpell {
    active: bool,
    seconds: f32,
    /// The largest bank and pitch, radians, each by magnitude.
    peak: BankPitch,
    /// The fastest the frame's tilt turned, radians per second.
    peak_rate: f32,
}

/// One tick of the view's tilt with the canopy, for its spell.
#[derive(Debug, Copy, Clone, PartialEq)]
struct TiltTick {
    /// Whether the view tilts with the canopy, or its tilt is still going.
    active: bool,
    /// The tilt's weight.
    weight: f32,
    /// The bank and pitch the frame takes.
    tilt: BankPitch,
    /// How fast the frame's tilt turned this tick, radians per second.
    rate: f32,
    /// Whether a change of the tilt eases rather than happening at once.
    eased: bool,
    dt: f32,
    case: Option<Case>,
}

impl TiltSpell {
    const fn new() -> Self {
        Self {
            active: false,
            seconds: 0.0,
            peak: BankPitch {
                bank: 0.0,
                pitch: 0.0,
            },
            peak_rate: 0.0,
        }
    }

    /// Fold in one tick of the tilt, and log a spell's start and end.
    fn step(&mut self, tick: TiltTick) {
        let TiltTick {
            active,
            weight,
            tilt,
            rate,
            eased,
            dt,
            case,
        } = tick;
        if active != self.active {
            if active {
                *self = Self::new();
                report("view", None, "the view tilts with the canopy", || {
                    Some(format!(
                        "case={} bank_deg={:.1} pitch_deg={:.1} tilt={weight:.2} eased={eased}",
                        case.map_or("none", Case::label),
                        tilt.bank.to_degrees(),
                        tilt.pitch.to_degrees(),
                    ))
                });
            } else {
                let spell = *self;
                report("view", None, "the view's tilt with the canopy ends", || {
                    Some(format!(
                        "seconds={:.2} peak_bank_deg={:.1} peak_pitch_deg={:.1} \
                         peak_rate_deg_s={:.0} eased={eased} case={}",
                        spell.seconds,
                        spell.peak.bank.to_degrees(),
                        spell.peak.pitch.to_degrees(),
                        spell.peak_rate.to_degrees(),
                        case.map_or("none", Case::label),
                    ))
                });
            }
            self.active = active;
        }
        if self.active {
            self.seconds += if dt.is_finite() { dt.max(0.0) } else { 0.0 };
            if tilt.bank.abs() > self.peak.bank.abs() {
                self.peak.bank = tilt.bank;
            }
            if tilt.pitch.abs() > self.peak.pitch.abs() {
                self.peak.pitch = tilt.pitch;
            }
            if rate.is_finite() && rate > self.peak_rate {
                self.peak_rate = rate;
            }
        }
    }
}

/// What must hold for the neutral head to be sampled on a tick.
#[derive(Debug, Copy, Clone)]
struct Measuring {
    /// No neutral head has been measured yet.
    unmeasured: bool,
    /// The view is held on the root in the case.
    eligible: bool,
    on_ground: bool,
    /// The movement task has run recently.
    grounded: bool,
    aiming: bool,
    /// Rico has stood still.
    still: bool,
    /// The body is in one of its standing idles: the neutral head is the one the standing body has
    /// there, not the head of a stop or a landing, whose clip holds the hips at another height.
    standing_idle: bool,
}

impl Measuring {
    fn holds(self) -> bool {
        self.unmeasured
            && self.eligible
            && self.on_ground
            && self.grounded
            && !self.aiming
            && self.still
            && self.standing_idle
    }
}

fn log_neutral(neutral: &Neutral, rule_state: Option<u32>) {
    let eye_height = neutral.eyes.y;
    tracing::info!(
        target: "controllers",
        head = ?neutral.head,
        neck = ?neutral.neck,
        eyes = ?neutral.eyes,
        eye_height,
        rule_state = rule_state.map(|state| format!("{state:#010x}")),
        "locomotion: measured Rico's neutral standing head (model space)",
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn measuring() -> Measuring {
        Measuring {
            unmeasured: true,
            eligible: true,
            on_ground: true,
            grounded: true,
            aiming: false,
            still: true,
            standing_idle: true,
        }
    }

    #[test]
    fn the_neutral_head_is_sampled_only_in_a_standing_idle() {
        assert!(measuring().holds());
        // A stop or a landing leaves Rico still on the ground with the clip's hips.
        assert!(
            !Measuring {
                standing_idle: false,
                ..measuring()
            }
            .holds()
        );
    }

    #[test]
    fn every_other_condition_still_gates_the_capture() {
        for gated in [
            Measuring {
                unmeasured: false,
                ..measuring()
            },
            Measuring {
                eligible: false,
                ..measuring()
            },
            Measuring {
                on_ground: false,
                ..measuring()
            },
            Measuring {
                grounded: false,
                ..measuring()
            },
            Measuring {
                aiming: true,
                ..measuring()
            },
            Measuring {
                still: false,
                ..measuring()
            },
        ] {
            assert!(!gated.holds(), "{gated:?}");
        }
    }
}
