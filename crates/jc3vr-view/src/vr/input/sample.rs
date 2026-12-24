//! The per-frame input update: sync the actions, read every raw input, locate the controller
//! spaces and hand joints at the predicted display time, re-base them into the cockpit frame,
//! publish the [`ControllerFrame`], read and publish the active semantic actions
//! ([`SemanticFrame`]), run the self-check and the bound-source refresh, and play what the
//! haptics mixer gives each hand.

use std::{ptr, sync::atomic::Ordering, time::Instant};

use glam::Vec3;
use jc3vr_input::{
    frame::{
        ButtonSet, ControllerFrame, HAND_JOINT_COUNT, Hand, HandFrame, HandInputs, HandJoint,
        InteractionProfile, Pose, TrackedPose, derive_buttons,
    },
    haptics::{mixer::HapticPulse, output as haptic_output},
    semantic::SemanticSet,
};
use openxr as xr;
use openxr::sys;
use tracking_format::input::{
    DiscontinuityReason, InputRoute, RouteSample, ValueBits, policy::PROTECTED_CONTROLS,
};

use crate::{
    tuning::HAPTICS,
    vr::{
        convert,
        input::{
            PROFILES_DIRTY, STATUS,
            actions::{SetId, State},
            active_action_set,
            config::{SamplingConfig, press_rules},
            flight_pose,
            flight_pose::PendingHead,
            layout::{BoolInput, FloatInput, Vec2Input},
            reads::Reads,
            scripted,
            self_check::CheckFrame,
            semantic::{
                admission, frame as semantic_frame,
                frame::{ActionState, ActionValue, SemanticFrame, SetState},
                history,
            },
            sources,
            state::InputState,
        },
        recenter::Baseline,
    },
};

impl InputState {
    /// Run the frame's input update. Called by the VR frame loop under the runtime lock, once per
    /// frame, after the eye views are located. With the controllers disabled, publishes nothing
    /// and drops the queued haptics.
    pub(crate) fn update(
        &mut self,
        session: &xr::Session<xr::D3D11>,
        local: &xr::Space,
        time: xr::Time,
        baseline: Option<Baseline>,
        cfg: &SamplingConfig,
        flight_head: Option<PendingHead>,
    ) -> Option<ControllerFrame> {
        if !cfg.enabled {
            flight_pose::unavailable();
            history::interrupt(DiscontinuityReason::Unavailable);
            semantic_frame::clear();
            haptic_output::clear();
            self.previous_buttons = [ButtonSet::EMPTY; 2];
            return None;
        }
        self.sync_trackers(session, cfg.input.hand_tracking);

        let mode = active_action_set();
        let focused = match self.actions.sync(session, mode) {
            Ok(focused) => focused,
            Err(e) => {
                self.note_failure(&e);
                flight_pose::unavailable();
                history::interrupt(DiscontinuityReason::Unavailable);
                semantic_frame::clear();
                return None;
            }
        };
        let observed_at = history::observation_time();
        let script = scripted::latest(Instant::now());
        self.follow_script(script.is_some());
        let focused = focused || script.is_some();
        let active_sets = [
            SetId::Hands,
            SetId::Semantic(SemanticSet::Global),
            SetId::Semantic(SemanticSet::of(mode)),
        ];
        let profiles_changed = script.is_none() && self.refresh_profiles(session);
        if script.is_none() {
            if profiles_changed {
                self.sources.mark_stale();
            }
            self.sources.update(session, &self.actions, &active_sets);
        }
        let reads = match &script {
            Some(controllers) => Reads::Script {
                controllers,
                dominant: self.dominant,
            },
            None => Reads::Runtime {
                actions: &self.actions,
                session,
            },
        };

        let sampling = Sampling {
            reads,
            local,
            time,
            baseline,
        };
        let mut hands: [HandFrame; 2] = Default::default();
        let mut first_error = None;
        let mut joints_error = None;
        let generation = sources::observation_generation(self.profiles, self.dominant);
        let mut observed = Vec::new();
        // The chord arbiter's protected controls, in its order
        // (`jc3vr_gameplay::controllers::bindings::policy_a::Control`).
        let mut raw = [State::<bool>::default(); PROTECTED_CONTROLS];
        for (index, (hand, input)) in [
            (Hand::Left, BoolInput::ThumbstickClick),
            (Hand::Right, BoolInput::ThumbstickClick),
            (Hand::Right, BoolInput::BClick),
            (Hand::Right, BoolInput::AClick),
        ]
        .into_iter()
        .enumerate()
        {
            match reads.bool_state(input, hand) {
                Ok(state) => {
                    raw[index] = state;
                    observed.push(RouteSample {
                        route: InputRoute::Raw(index as u8),
                        value: ValueBits::Bool(state.value),
                        active: state.active,
                        down: state.value,
                        change: state.change,
                        sources: sources::observation_sources(SetId::Hands, input.name()),
                    });
                }
                Err(error) => {
                    first_error.get_or_insert(error);
                    observed.push(RouteSample {
                        route: InputRoute::Raw(index as u8),
                        value: ValueBits::Bool(false),
                        active: false,
                        down: false,
                        change: None,
                        sources: sources::observation_sources(SetId::Hands, input.name()),
                    });
                }
            }
        }
        for hand in Hand::BOTH {
            accept_hand(
                self.sample_hand(&sampling, hand, &raw),
                &mut hands[hand.index()],
                &mut first_error,
                &mut joints_error,
            );
        }
        self.previous_buttons = [hands[0].buttons, hands[1].buttons];

        let frame = ControllerFrame {
            sequence: 0,
            display_time_ns: time.as_nanos(),
            published_at: Instant::now(),
            focused,
            action_set: mode,
            hands,
        };

        let semantic = SemanticFrame {
            published_at: Instant::now(),
            action_set: mode,
            global: self.read_set(&reads, SemanticSet::Global, &mut first_error, &mut observed),
            mode: self.read_set(
                &reads,
                SemanticSet::of(mode),
                &mut first_error,
                &mut observed,
            ),
        };
        // The check is of how the runtime treats the layout, which a script says nothing of.
        if script.is_none() {
            self.self_check.update(&CheckFrame {
                session,
                actions: &self.actions,
                profiles: self.profiles,
                profiles_changed,
                mode,
                focused,
                dominant: self.dominant,
                hands: &frame.hands,
                semantic: &semantic,
            });
        }
        let flight_controllers = flight_head
            .as_ref()
            .filter(|_| first_error.is_none())
            .map(|_| frame.clone());
        let mut live_controllers = first_error.is_none().then(|| frame.clone());
        admission::apply(&frame.hands, &mut observed);
        let (frame_sequence, published_at) = semantic_frame::publish(frame, semantic);
        if let Some(controllers) = live_controllers.as_mut() {
            controllers.sequence = frame_sequence;
            controllers.published_at = published_at;
        }
        match (flight_head, flight_controllers) {
            (Some(head), Some(controllers)) => {
                flight_pose::complete(head, controllers, (frame_sequence, published_at));
            }
            _ => flight_pose::unavailable(),
        }
        history::publish_observation(
            history::LiveSample {
                samples: observed,
                context: mode.index() as u64,
                focused,
                generation,
                observed_at,
                frame_sequence,
            },
            true,
        );

        if let Err(e) = self.flush_haptics(session, cfg) {
            first_error.get_or_insert(e);
        }
        match first_error.or(joints_error) {
            Some(e) => self.note_failure(&e),
            None => self.note_success(),
        }
        live_controllers
    }

    /// Read every action of the semantic `set`, both hands, and derive each one's digital state
    /// against the previous frame's ([`semantic_frame::digital`]). An action that cannot be read
    /// reads at rest and inactive, and the first error rides alongside.
    fn read_set(
        &self,
        reads: &Reads,
        set: SemanticSet,
        first_error: &mut Option<anyhow::Error>,
        observed: &mut Vec<RouteSample>,
    ) -> SetState {
        let previous = semantic_frame::previous_down(set);
        let rules = Hand::BOTH.map(|hand| press_rules(self.profiles[hand.index()], hand));
        let actions = set
            .actions()
            .iter()
            .enumerate()
            .map(|(index, def)| {
                Hand::BOTH.map(|hand| {
                    let (mut state, change) =
                        reads.semantic(set, index, hand).unwrap_or_else(|e| {
                            first_error.get_or_insert(e);
                            (ActionState::rest(def.kind), None)
                        });
                    let was_down = previous
                        .as_ref()
                        .and_then(|p| p.get(index))
                        .is_some_and(|p| p[hand.index()]);
                    state.down = semantic_frame::digital(
                        set,
                        index,
                        state.value,
                        &rules[hand.index()],
                        was_down,
                    );
                    observed.push(RouteSample {
                        route: InputRoute::Semantic {
                            set: set.index() as u8,
                            action: index as u16,
                            hand: hand.index() as u8,
                        },
                        value: match state.value {
                            ActionValue::Bool(value) => ValueBits::Bool(value),
                            ActionValue::Float(value) => ValueBits::Float(value.to_bits()),
                            ActionValue::Vec2(value) => {
                                ValueBits::Vec2([value.x.to_bits(), value.y.to_bits()])
                            }
                        },
                        active: state.active,
                        down: state.down,
                        change,
                        sources: sources::observation_sources(SetId::Semantic(set), def.name),
                    });
                    state
                })
            })
            .collect();
        SetState { set, actions }
    }

    /// Take the hands over from the runtime's controllers when a script begins, and give them back
    /// when it ends: their profile and their bound sources are the script's until then.
    fn follow_script(&mut self, active: bool) {
        if self.scripted == active {
            return;
        }
        self.scripted = active;
        if active {
            self.profiles = [InteractionProfile::ValveIndex; 2];
            STATUS.lock().profiles = self.profiles;
            sources::publish_defaults(scripted::PROFILE, self.dominant);
        } else {
            PROFILES_DIRTY.store(true, Ordering::Relaxed);
            self.sources.forget();
        }
        tracing::info!(target: "vr", active, "input: a script holds the controllers");
    }

    /// Re-query each hand's interaction profile after the runtime reported a change. Returns
    /// whether it re-queried.
    fn refresh_profiles(&mut self, session: &xr::Session<xr::D3D11>) -> bool {
        if !PROFILES_DIRTY.swap(false, Ordering::Relaxed) {
            return false;
        }
        for hand in Hand::BOTH {
            let path = session.current_interaction_profile(self.actions.hand_path(hand));
            self.profiles[hand.index()] = match path {
                Ok(p) if p == xr::Path::NULL => InteractionProfile::None,
                Ok(p) => self
                    .profile_paths
                    .iter()
                    .find(|(known, _)| *known == p)
                    .map_or(InteractionProfile::Other, |&(_, profile)| profile),
                Err(e) => {
                    tracing::warn!(target: "vr", "input: querying the {} profile failed: {e}", hand.label());
                    InteractionProfile::None
                }
            };
        }
        tracing::info!(target: "vr", profiles = ?self.profiles, "input: interaction profiles");
        STATUS.lock().profiles = self.profiles;
        true
    }

    /// Sample `hand`. A failure to locate the hand joints does not fail the hand, since the joints
    /// only feed the finger curls: the frame goes without them, and the error rides alongside.
    fn sample_hand(
        &self,
        sampling: &Sampling,
        hand: Hand,
        raw: &[State<bool>; PROTECTED_CONTROLS],
    ) -> anyhow::Result<(HandFrame, Option<anyhow::Error>)> {
        let Sampling {
            reads,
            local,
            time,
            baseline,
        } = *sampling;
        let mut active = false;
        let mut read_bool = |input| -> anyhow::Result<bool> {
            let state = match input {
                BoolInput::ThumbstickClick => raw[hand.index()],
                BoolInput::BClick if hand == Hand::Right => raw[2],
                BoolInput::AClick if hand == Hand::Right => raw[3],
                _ => reads.bool_state(input, hand)?,
            };
            active |= state.active;
            Ok(state.value)
        };
        let trigger_click = read_bool(BoolInput::TriggerClick)?;
        let trigger_touch = read_bool(BoolInput::TriggerTouch)?;
        let thumbstick_click = read_bool(BoolInput::ThumbstickClick)?;
        let thumbstick_touch = read_bool(BoolInput::ThumbstickTouch)?;
        let trackpad_touch = read_bool(BoolInput::TrackpadTouch)?;
        let a_click = read_bool(BoolInput::AClick)?;
        let a_touch = read_bool(BoolInput::ATouch)?;
        let b_click = read_bool(BoolInput::BClick)?;
        let b_touch = read_bool(BoolInput::BTouch)?;
        let system_click = read_bool(BoolInput::SystemClick)?;

        let mut read_float = |input| -> anyhow::Result<f32> {
            let state = reads.float_state(input, hand)?;
            active |= state.active;
            Ok(state.value)
        };
        let trigger = read_float(FloatInput::Trigger)?;
        let squeeze = read_float(FloatInput::Squeeze)?;
        let squeeze_force = read_float(FloatInput::SqueezeForce)?;
        let trackpad_force = read_float(FloatInput::TrackpadForce)?;

        let mut read_vec2 = |input| -> anyhow::Result<glam::Vec2> {
            let state = reads.vec2_state(input, hand)?;
            active |= state.active;
            Ok(state.value)
        };
        let thumbstick = read_vec2(Vec2Input::Thumbstick)?;
        let trackpad = read_vec2(Vec2Input::Trackpad)?;

        active |= reads.grip_active(hand)?;

        let inputs = HandInputs {
            trigger,
            trigger_click,
            trigger_touch,
            squeeze,
            squeeze_force,
            thumbstick,
            thumbstick_click,
            thumbstick_touch,
            trackpad,
            trackpad_force,
            trackpad_touch,
            a_click,
            a_touch,
            b_click,
            b_touch,
            system_click,
        };
        let profile = self.profiles[hand.index()];
        let buttons = derive_buttons(
            &inputs,
            self.previous_buttons[hand.index()],
            &press_rules(profile, hand),
        );

        let (grip, aim) = match &reads {
            Reads::Runtime { .. } => {
                let locate = |space: &xr::Space| -> anyhow::Result<TrackedPose> {
                    let (location, velocity) = space.relate(local, time)?;
                    Ok(tracked_pose(&location, Some(&velocity), baseline))
                };
                (
                    locate(&self.grip[hand.index()])?,
                    locate(&self.aim[hand.index()])?,
                )
            }
            Reads::Script { controllers, .. } => (controllers.grip(hand), controllers.aim(hand)),
        };

        let mut joints_error = None;
        let joints = match (&self.trackers, self.locate_hand_joints, &reads) {
            (Some(trackers), Some(locate), Reads::Runtime { .. }) => {
                let motion_range = self
                    .conforming_motion_range
                    .then_some(sys::HandJointsMotionRangeEXT::CONFORMING_TO_CONTROLLER);
                // SAFETY: `locate` is the instance's own entry point, and the tracker and `local`
                // belong to the session being sampled.
                let located = unsafe {
                    locate_joints(locate, &trackers[hand.index()], local, time, motion_range)
                };
                match located {
                    Ok(locations) => {
                        locations.map(|locations| joints_to_cockpit(&locations, baseline))
                    }
                    Err(e) => {
                        joints_error = Some(anyhow::anyhow!(
                            "locating the {} hand joints: {e}",
                            hand.label()
                        ));
                        None
                    }
                }
            }
            _ => None,
        };

        let frame = HandFrame {
            active,
            profile,
            grip,
            aim,
            inputs,
            buttons,
            joints,
        };
        Ok((frame, joints_error))
    }

    /// Play what the haptics mixer gives each hand, scaled by the haptics intensity, or forget
    /// everything it holds with the haptics off.
    fn flush_haptics(
        &self,
        session: &xr::Session<xr::D3D11>,
        cfg: &SamplingConfig,
    ) -> anyhow::Result<()> {
        let haptics_cfg = cfg.haptics;
        if !haptics_cfg.enabled {
            haptic_output::clear();
            return Ok(());
        }
        let pending = haptic_output::mix(Instant::now(), &HAPTICS.get().mix);
        for hand in Hand::BOTH {
            if let Some(pulse) = pending[hand.index()] {
                let vibration = vibration(pulse, haptics_cfg.intensity);
                self.actions.apply_haptic(session, hand, &vibration)?;
            }
        }
        Ok(())
    }

    fn note_failure(&mut self, error: &anyhow::Error) {
        self.failure_count += 1;
        if !self.failing {
            self.failing = true;
            tracing::warn!(target: "vr", "input: the frame update failed: {error:#}");
        } else if self.failure_count.is_multiple_of(FAILURE_LOG_INTERVAL) {
            tracing::warn!(target: "vr", count = self.failure_count, "input: the frame update is still failing: {error:#}");
        }
    }

    fn note_success(&mut self) {
        if self.failing {
            tracing::info!(target: "vr", frames = self.failure_count, "input: the frame update recovered");
            self.failing = false;
            self.failure_count = 0;
        }
    }
}

fn accept_hand(
    result: anyhow::Result<(HandFrame, Option<anyhow::Error>)>,
    hand: &mut HandFrame,
    critical: &mut Option<anyhow::Error>,
    diagnostic: &mut Option<anyhow::Error>,
) {
    match result {
        Ok((frame, error)) => {
            *hand = frame;
            if let Some(error) = error {
                diagnostic.get_or_insert(error);
            }
        }
        Err(error) => {
            critical.get_or_insert(error);
        }
    }
}

/// What one frame's sample reads against.
struct Sampling<'a> {
    reads: Reads<'a>,
    /// The LOCAL reference space, the base every location is taken in.
    local: &'a xr::Space,
    /// The frame's predicted display time.
    time: xr::Time,
    /// The recenter baseline, re-basing LOCAL into the cockpit frame.
    baseline: Option<Baseline>,
}

/// How many consecutive failed frames pass between repeated failure logs (a few seconds at a
/// headset's frame rate).
const FAILURE_LOG_INTERVAL: u32 = 300;

/// `XR_FREQUENCY_UNSPECIFIED`: the runtime's default vibration frequency.
const FREQUENCY_UNSPECIFIED: f32 = 0.0;

fn vibration(pulse: HapticPulse, intensity: f32) -> sys::HapticVibration {
    sys::HapticVibration {
        ty: sys::HapticVibration::TYPE,
        next: ptr::null(),
        duration: xr::Duration::from_nanos(
            i64::try_from(pulse.duration.as_nanos()).unwrap_or(i64::MAX),
        ),
        frequency: pulse.frequency_hz.unwrap_or(FREQUENCY_UNSPECIFIED),
        amplitude: (pulse.amplitude * intensity).clamp(0.0, 1.0),
    }
}

/// Convert a located space into a [`TrackedPose`] in the cockpit frame.
fn tracked_pose(
    location: &xr::SpaceLocation,
    velocity: Option<&xr::SpaceVelocity>,
    baseline: Option<Baseline>,
) -> TrackedPose {
    let flags = location.location_flags;
    let velocity_flags = velocity.map(|v| v.velocity_flags);
    let has = |f: xr::SpaceVelocityFlags| velocity_flags.is_some_and(|flags| flags.contains(f));
    TrackedPose {
        pose: to_cockpit(location.pose, baseline),
        position_valid: flags.contains(xr::SpaceLocationFlags::POSITION_VALID),
        orientation_valid: flags.contains(xr::SpaceLocationFlags::ORIENTATION_VALID),
        position_tracked: flags.contains(xr::SpaceLocationFlags::POSITION_TRACKED),
        orientation_tracked: flags.contains(xr::SpaceLocationFlags::ORIENTATION_TRACKED),
        linear_velocity: velocity
            .filter(|_| has(xr::SpaceVelocityFlags::LINEAR_VALID))
            .map(|v| rotate_to_cockpit(v.linear_velocity, baseline)),
        angular_velocity: velocity
            .filter(|_| has(xr::SpaceVelocityFlags::ANGULAR_VALID))
            .map(|v| rotate_to_cockpit(v.angular_velocity, baseline)),
    }
}

/// Locate a hand's joints in `base` at `time`, with `motion_range` chained onto the locate info when
/// given (`XR_EXT_hand_joints_motion_range`; the crate's own locate chains nothing). `None` while
/// the runtime reports the hand inactive.
///
/// # Safety
///
/// `locate` must be the `xrLocateHandJointsEXT` of the instance that owns `tracker` and `base`, and
/// a motion range may be given only when that instance has `XR_EXT_hand_joints_motion_range`.
unsafe fn locate_joints(
    locate: sys::pfn::LocateHandJointsEXT,
    tracker: &xr::HandTracker,
    base: &xr::Space,
    time: xr::Time,
    motion_range: Option<sys::HandJointsMotionRangeEXT>,
) -> xr::Result<Option<xr::HandJointLocations>> {
    let range_info = motion_range.map(|range| sys::HandJointsMotionRangeInfoEXT {
        ty: sys::HandJointsMotionRangeInfoEXT::TYPE,
        next: ptr::null(),
        hand_joints_motion_range: range,
    });
    let locate_info = sys::HandJointsLocateInfoEXT {
        ty: sys::HandJointsLocateInfoEXT::TYPE,
        next: range_info
            .as_ref()
            .map_or(ptr::null(), |info| ptr::from_ref(info).cast()),
        base_space: base.as_raw(),
        time,
    };
    let mut locations = [xr::HandJointLocation {
        location_flags: xr::SpaceLocationFlags::EMPTY,
        pose: xr::Posef::IDENTITY,
        radius: 0.0,
    }; HAND_JOINT_COUNT];
    let mut located = sys::HandJointLocationsEXT {
        ty: sys::HandJointLocationsEXT::TYPE,
        next: ptr::null_mut(),
        is_active: false.into(),
        joint_count: HAND_JOINT_COUNT as u32,
        joint_locations: locations.as_mut_ptr(),
    };
    let result = unsafe { locate(tracker.as_raw(), &locate_info, &mut located) };
    if result.into_raw() < 0 {
        return Err(result);
    }
    Ok(bool::from(located.is_active).then_some(locations))
}

fn joints_to_cockpit(
    locations: &xr::HandJointLocations,
    baseline: Option<Baseline>,
) -> [HandJoint; HAND_JOINT_COUNT] {
    std::array::from_fn(|i| {
        let joint = &locations[i];
        let flags = joint.location_flags;
        HandJoint {
            pose: to_cockpit(joint.pose, baseline),
            radius: joint.radius,
            position_valid: flags.contains(xr::SpaceLocationFlags::POSITION_VALID),
            orientation_valid: flags.contains(xr::SpaceLocationFlags::ORIENTATION_VALID),
            position_tracked: flags.contains(xr::SpaceLocationFlags::POSITION_TRACKED),
            orientation_tracked: flags.contains(xr::SpaceLocationFlags::ORIENTATION_TRACKED),
        }
    })
}

/// Re-base a LOCAL-space pose into the cockpit frame, as the eye views are.
fn to_cockpit(pose: xr::Posef, baseline: Option<Baseline>) -> Pose {
    convert::pose(baseline.map_or(pose, |b| b.rebase(pose)))
}

/// Rotate a LOCAL-space vector (a velocity) into the cockpit frame.
fn rotate_to_cockpit(v: xr::Vector3f, baseline: Option<Baseline>) -> Vec3 {
    let v = convert::vec3(v);
    baseline.map_or(v, |b| b.rotate(v))
}

#[cfg(test)]
mod tests {
    use glam::Quat;

    use super::*;

    #[test]
    fn optional_joint_error_preserves_controller_publication_and_ordered_history() {
        let _serial = history::TEST_LOCK.lock();
        let _flight = flight_pose::test_guard();
        history::take_gameplay();
        history::take_capture();
        let mut hand = HandFrame::default();
        let mut critical = None;
        let mut diagnostic = None;
        accept_hand(
            Ok((
                HandFrame {
                    active: true,
                    grip: TrackedPose {
                        position_valid: true,
                        orientation_valid: true,
                        ..Default::default()
                    },
                    ..Default::default()
                },
                Some(anyhow::anyhow!("input: optional joint query failed")),
            )),
            &mut hand,
            &mut critical,
            &mut diagnostic,
        );
        assert!(critical.is_none());
        assert!(diagnostic.is_some());
        assert!(hand.active && hand.grip.is_valid() && hand.joints.is_none());
        let mut observed = vec![RouteSample {
            route: InputRoute::Raw(0),
            value: ValueBits::Bool(true),
            active: true,
            down: true,
            change: None,
            sources: tracking_format::input::SourceQuery::NotEnumerated,
        }];
        admission::apply(&[hand, HandFrame::default()], &mut observed);
        history::publish_observation(
            history::LiveSample {
                samples: observed,
                context: 0,
                focused: true,
                generation: 1,
                observed_at: history::observation_time(),
                frame_sequence: 1,
            },
            critical.is_none(),
        );
        let published = history::take_gameplay();
        assert!(
            matches!(&published.last().unwrap().record, tracking_format::input::InputRecord::Group(group) if group.samples[0].active && group.samples[0].down)
        );
        history::take_capture();
    }

    #[test]
    fn a_tracked_location_converts_with_its_flags() {
        let location = xr::SpaceLocation {
            location_flags: xr::SpaceLocationFlags::POSITION_VALID
                | xr::SpaceLocationFlags::ORIENTATION_VALID
                | xr::SpaceLocationFlags::ORIENTATION_TRACKED,
            pose: xr::Posef {
                orientation: xr::Quaternionf::IDENTITY,
                position: xr::Vector3f {
                    x: 0.1,
                    y: 1.2,
                    z: -0.3,
                },
            },
        };
        let velocity = xr::SpaceVelocity {
            velocity_flags: xr::SpaceVelocityFlags::LINEAR_VALID,
            linear_velocity: xr::Vector3f {
                x: 1.0,
                y: 0.0,
                z: 0.0,
            },
            angular_velocity: xr::Vector3f::default(),
        };
        let tracked = tracked_pose(&location, Some(&velocity), None);
        assert!(tracked.is_valid());
        assert!(!tracked.is_tracked(), "the position is inferred");
        assert_eq!(tracked.pose.position, Vec3::new(0.1, 1.2, -0.3));
        assert_eq!(tracked.linear_velocity, Some(Vec3::X));
        assert_eq!(tracked.angular_velocity, None);
    }

    #[test]
    fn joint_sampling_preserves_every_independent_xr_flag_combination() {
        let flag_bits = [
            xr::SpaceLocationFlags::POSITION_VALID,
            xr::SpaceLocationFlags::ORIENTATION_VALID,
            xr::SpaceLocationFlags::POSITION_TRACKED,
            xr::SpaceLocationFlags::ORIENTATION_TRACKED,
        ];
        let locations = std::array::from_fn(|i| {
            let flags = flag_bits.iter().enumerate().fold(
                xr::SpaceLocationFlags::EMPTY,
                |flags, (bit, flag)| {
                    if i & (1 << bit) != 0 {
                        flags | *flag
                    } else {
                        flags
                    }
                },
            );
            xr::HandJointLocation {
                location_flags: flags,
                pose: xr::Posef {
                    position: xr::Vector3f {
                        x: i as f32 * 0.1,
                        y: 1.2,
                        z: -0.3,
                    },
                    orientation: xr::Quaternionf {
                        x: 0.0,
                        y: 0.6,
                        z: 0.0,
                        w: 0.8,
                    },
                },
                radius: i as f32 * 0.001,
            }
        });
        let joints = joints_to_cockpit(&locations, None);
        for (i, joint) in joints.iter().enumerate() {
            assert_eq!(joint.position_valid, i & 1 != 0);
            assert_eq!(joint.orientation_valid, i & 2 != 0);
            assert_eq!(joint.position_tracked, i & 4 != 0);
            assert_eq!(joint.orientation_tracked, i & 8 != 0);
            assert_eq!(joint.pose.position, Vec3::new(i as f32 * 0.1, 1.2, -0.3));
            assert_eq!(joint.pose.orientation, Quat::from_xyzw(0.0, 0.6, 0.0, 0.8));
            assert_eq!(joint.pose, to_cockpit(locations[i].pose, None));
            assert_eq!(joint.radius.to_bits(), locations[i].radius.to_bits());
        }
    }

    #[test]
    fn haptic_amplitude_is_scaled_and_clamped() {
        let pulse = HapticPulse {
            duration: std::time::Duration::from_millis(30),
            frequency_hz: None,
            amplitude: 0.8,
        };
        let v = vibration(pulse, 0.5);
        assert!((v.amplitude - 0.4).abs() < 1e-6);
        assert_eq!(v.frequency, FREQUENCY_UNSPECIFIED);
        assert_eq!(v.duration.as_nanos(), 30_000_000);
        assert_eq!(vibration(pulse, 2.0).amplitude, 1.0);
    }
}
