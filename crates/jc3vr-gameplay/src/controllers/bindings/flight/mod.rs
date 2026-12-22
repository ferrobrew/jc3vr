//! Wingsuit gesture integration after hand interactions and before final action resolution.
//!
//! Each change of the recognizer's phase, and each transition it requests, is logged at info level
//! with the gate that blocks it and the arm measures it saw, while the player is falling, under a
//! canopy, in the suit, tumbling through the air, or on a line that can yield, so a session's log
//! shows what the recognizer made of the player's arms.
//!
//! A ragdoll suspends the gestures, save the tumble through the air whose state takes a press of
//! the suit's opening as the suit's recovery from the fall (`docs/engine/gameplay/wingsuit.md`, "Out
//! of a tumble"), where the spread arms open the suit.

use std::{fmt, sync::LazyLock, time::Instant};

use jc3gi::input::input_action_map::Action::{
    CANCEL, FIRE_GRAPPLE, OPEN_PARACHUTE, PUSH_GRAPPLE, RETRACT_GRAPPLE,
};
use jc3vr_body::{
    controllers::{
        body::BodyDimensions,
        fingers::{grip, grip::GripSource},
        grab::GrabVolume,
        hands::tuning::GripOffset,
        intent::hold::{Desired, MapKind, Target, Want},
        mode::{AirborneVariant, Detection, Mode, OnFootVariant, Traversal},
        physics::{grapple_hook as hook, local_player::LocalPlayer},
    },
    hooks::animation::{active_state_type_id, body_rule_system},
};
use jc3vr_core::{game_tick::GameTick, hash::StateSet, published::Stamp};
use jc3vr_input::frame::{Button, ControllerFrame, Hand};
use jc3vr_physical::controllers::physical_hands::grip_sources as physical_grips;
use jc3vr_vehicles::vehicles::{
    tuning::WingsuitGesturesTuning,
    wingsuit::gestures::{
        Blocked, FlightCalibration, FlightPose, GestureAvailability, GestureCommands, GestureInput,
        GesturePhase, HandClaims, Stage, SuitTransition, WingsuitGestures, desired_for,
    },
};
use jc3vr_view::{
    recorder::{events, events::EventKind},
    vr::input::flight_pose,
};
use jc3vr_weapons::controllers::{
    loadout::contents, weapons, weapons::grip_sources as weapon_grips,
};
use tracking_format::event::{Label, WingsuitGesture};

/// Recognition and the calibration that interprets its pose history belong to one binding state.
#[derive(Debug, Default)]
pub(super) struct FlightState {
    gestures: WingsuitGestures,
    calibration: Option<Calibration>,
    retract_active_wire: bool,
    /// The active line was already retracted for this deployment: a retry must not retract a new
    /// line the player fired during the deploy window.
    retracted_line: bool,
    /// The phase and its cause last logged, or `None` while the player is not falling, under a
    /// canopy, in the suit, or on a line that can yield.
    logged: Option<(GesturePhase, Option<Why>)>,
    /// The suit opening sent last, until the game enters the suit, the request lapses, or another
    /// request replaces it, so the log names a refusal.
    pending_deploy: Option<PendingDeploy>,
}

impl FlightState {
    /// Clear pose history without lowering the gesture sample watermark.
    pub(super) fn reset(&mut self) {
        self.gestures.reset();
        self.retract_active_wire = false;
        self.retracted_line = false;
        self.pending_deploy = None;
    }

    pub(super) fn current(&self) -> GestureAvailability {
        self.gestures.current()
    }

    fn calibrate(&mut self, calibration: Calibration) {
        if self
            .calibration
            .is_none_or(|last| !last.same_bits(calibration))
        {
            self.reset();
        }
        self.calibration = Some(calibration);
    }

    /// Drop a pending deploy once the character is out of the fall or the gesture's deploy intent
    /// has lapsed: only a request the game has not yet opened or that is still being retried can
    /// be named a refusal by the next request.
    fn settle_deploy(&mut self, tick: &Tick<'_>) {
        if self.pending_deploy.is_none() {
            return;
        }
        if !matches!(tick_stage(tick), Stage::Fall | Stage::Tumble)
            || !self.gestures.deploy_pending()
        {
            self.pending_deploy = None;
        }
    }
}

pub(super) struct Tick<'a> {
    pub frame: &'a ControllerFrame,
    /// Where the grip sits in each hand, by [`Hand::index`].
    pub grip_offset: [GripOffset; 2],
    /// The wingsuit gestures' tuning, the fixed one outside the tests.
    pub gestures: &'a WingsuitGesturesTuning,
    pub dimensions: &'a BodyDimensions,
    pub detection: Detection,
    /// Rico is off the ground on foot, from the jump's grace on, as the view anchor last read it
    /// ([`jc3vr_body::controllers::locomotion::anchor::AnchorStatus::airborne`]).
    pub airborne: bool,
    pub ready: bool,
    /// Rico is in a ragdoll, by the character's own signal or in the state that carries none
    /// ([`covering`]).
    pub ragdoll: bool,
    /// Rico tumbles through the air in the ragdoll that takes the suit's opening ([`tumbling`]).
    pub tumbling: bool,
    pub grapple: bool,
    pub grabs: [Option<GrabVolume>; 2],
    /// What each hand is within reach of this tick, by [`Hand::index`].
    pub reaches: [&'a [GrabVolume]; 2],
    pub dt: f32,
    /// The local character's vertical speed and height for the deploy log, when readable.
    pub reading: Option<DeployReading>,
}

/// What the game's opening gates read from the local character, for the deploy log.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(super) struct DeployReading {
    /// The measured world velocity's vertical component, metres per second, positive up.
    pub vertical_mps: f32,
    /// The character's height over the ground, metres, when the body rule system is readable.
    pub height_m: Option<f32>,
}

/// Whether the local character tumbles through the air in the ragdoll whose state takes a press of
/// the suit's opening as the suit's recovery from the fall. The game's own fall-time condition
/// still decides whether a press recovers, so an early press is refused and retried.
pub(super) fn tumbling(game: &GameTick<'_>) -> bool {
    static TUMBLES: LazyLock<StateSet> = LazyLock::new(|| StateSet::new(["S_FLAILING_RAGDOLL"]));
    in_state(game, &TUMBLES)
}

/// Whether the local character is in the covering ragdoll that follows a fast impact. It carries
/// none of the character's own ragdoll signals, so the mode reads it as a fall, but it takes no
/// press of the suit's opening.
pub(super) fn covering(game: &GameTick<'_>) -> bool {
    static COVERS: LazyLock<StateSet> = LazyLock::new(|| StateSet::new(["S_RAGDOLL_COVERING"]));
    in_state(game, &COVERS)
}

/// Whether the local character's body rule system is in one of `states`.
fn in_state(game: &GameTick<'_>, states: &StateSet) -> bool {
    let Some(player) = LocalPlayer::get(game) else {
        return false;
    };
    // SAFETY: the binding game stage runs on the game thread at a serial point of the frame, where
    // the live local character's rule systems are readable through the tick's invariant.
    unsafe { active_state_type_id(player.character()) }.is_some_and(|state| states.contains(state))
}

/// Read the local character's vertical speed and height for [`DeployReading`], or `None` when the
/// character is unavailable.
pub(super) fn deploy_reading(game: &GameTick<'_>) -> Option<DeployReading> {
    let player = LocalPlayer::get(game)?;
    let character = player.character();
    // SAFETY: the binding game stage runs on the game thread at a serial point of the frame, where
    // the live local character's rule systems are readable through the tick's invariant.
    let height_m = unsafe { body_rule_system(character) }.map(|rules| rules.m_HeightOverGround);
    Some(DeployReading {
        vertical_mps: character.m_MeasuredWorldVelocity.data[1],
        height_m,
    })
}

/// The last opening request sent to the game, for the refusal log.
#[derive(Debug, Copy, Clone)]
struct PendingDeploy {
    /// The mode when the request was sent.
    mode: Mode,
    /// The grapple traversal when the request was sent.
    traversal: Option<Traversal>,
    /// The character's vertical speed and height when the request was sent.
    reading: Option<DeployReading>,
}

/// What the binding knows about the deploy the gestures are asking for.
#[derive(Debug, Copy, Clone, Default)]
struct DeployContext {
    /// The grapple traversal detection sees as the request goes in.
    traversal: Option<Traversal>,
    /// Whether the active line must be retracted before the opening is sent.
    retract_line: bool,
    /// The character's vertical speed and height, when readable.
    reading: Option<DeployReading>,
}

pub(super) fn evaluate(
    state: &mut FlightState,
    tick: &Tick<'_>,
    desired: &[Desired],
) -> GestureCommands {
    let input = observation(tick, desired, Instant::now());
    let config = tick.gestures;
    if input.is_none() {
        cancel_without_tracking(state, tick, desired);
    }
    let commands = evaluate_input(
        state,
        Calibration {
            grip_offset: tick.grip_offset,
            dimensions: *tick.dimensions,
        },
        input,
        config,
    );
    note(state, tick, input, Pass::Evaluate);
    if let Some(transition) = commands.transition {
        tracing::info!(
            target: "controllers",
            "wingsuit gestures: {} the suit {}",
            match transition {
                SuitTransition::Deploy => "deploying",
                SuitTransition::Close => "closing",
            },
            Measures(input.and_then(|input| input.pose)),
        );
    }
    commands
}

/// State actions can add a canopy request or acquire a hand after gesture evaluation.
pub(super) fn commit(
    state: &mut FlightState,
    commands: GestureCommands,
    tick: &Tick<'_>,
    desired: &mut Vec<Desired>,
) {
    let calibration = Calibration {
        grip_offset: tick.grip_offset,
        dimensions: *tick.dimensions,
    };
    state.calibrate(calibration);
    let input = observation(tick, desired, Instant::now());
    let config = tick.gestures;
    if input.is_none() {
        cancel_without_tracking(state, tick, desired);
    }
    state.settle_deploy(tick);
    let context = DeployContext {
        traversal: tick.detection.traversal,
        retract_line: deploy_retracts_wire(tick.detection, tick.airborne, tick.grapple),
        reading: tick.reading,
    };
    commit_input(state, commands, input, config, context, desired);
    retract_committed_wire(state, || {
        // SAFETY: the binding game stage runs before the world update on the game thread.
        if let Some(hook) = unsafe { hook::local_hook() }
            && hook.m_ActiveWire.exists()
        {
            // RetractActiveWire leaves dual tethers intact and releases a hang into a fall; a reel
            // or a fall opens the suit through the game's own transition, which retracts the wire.
            unsafe { hook.RetractActiveWire() };
        }
    });
    note(state, tick, input, Pass::Commit);
}

/// Why the recognizer is unavailable, as far as the binding owner can tell.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
enum Why {
    /// No live head and controller packet matched this tick's controller frame.
    NoSample,
    /// The binding owner suspended gameplay input for the gestures.
    Suspended(Suspension),
    /// The recognizer's own gate.
    Blocked(Blocked),
    /// The samples went back in time or paused past the largest gap, which cancels the gestures.
    Interrupted,
    /// The observation changed between the gesture evaluation and the action commit.
    Revalidated,
}

impl fmt::Display for Why {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoSample => f.write_str("no live head and controller sample matches the tick"),
            Self::Suspended(suspension) => fmt::Display::fmt(suspension, f),
            Self::Blocked(blocked) => fmt::Display::fmt(blocked, f),
            Self::Interrupted => f.write_str("the samples went back or paused"),
            Self::Revalidated => {
                f.write_str("the sample changed before the actions were committed")
            }
        }
    }
}

/// The binding owner's reason to suspend gameplay input for the gestures.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
enum Suspension {
    MaskedHands,
    Menu,
    ModeChanging,
    Ragdoll,
    Stashed,
}

impl fmt::Display for Suspension {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::MaskedHands => "a recovery mask holds a hand",
            Self::Menu => "a menu is open",
            Self::ModeChanging => "the mode is changing",
            Self::Ragdoll => "the player is ragdolling",
            Self::Stashed => "the inventory is stashed",
        })
    }
}

/// Where in the tick a phase is noted.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
enum Pass {
    Evaluate,
    Commit,
}

/// Log the recognizer's phase when it, or the gate behind it, changed since the last log. Outside
/// a fall (a jump included), a canopy, the suit, a tumble, and a yieldable line, only the first
/// tick there is logged.
fn note(state: &mut FlightState, tick: &Tick<'_>, input: Option<GestureInput>, pass: Pass) {
    let watched = tick_stage(tick) != Stage::Other;
    let phase = state.gestures.phase();
    let entry = watched.then(|| {
        let why = (phase == GesturePhase::Unavailable).then(|| match input {
            None => Why::NoSample,
            Some(input) => suspension(tick)
                .map(Why::Suspended)
                .or_else(|| input.blocked().map(Why::Blocked))
                .unwrap_or(match pass {
                    Pass::Evaluate => Why::Interrupted,
                    Pass::Commit => Why::Revalidated,
                }),
        });
        (phase, why)
    });
    if entry == state.logged {
        return;
    }
    state.logged = entry;
    events::note_with(|| {
        EventKind::WingsuitGesture(Box::new(WingsuitGesture {
            phase: entry.map(|(phase, _)| Label::Owned(phase.to_string())),
            why: entry
                .and_then(|(_, why)| why)
                .map(|why| Label::Owned(why.to_string())),
        }))
    });
    match entry {
        None => tracing::info!(
            target: "controllers",
            "wingsuit gestures: idle, the player is neither falling, tumbling, under a canopy, nor in the suit"
        ),
        Some((phase, Some(why))) => tracing::info!(
            target: "controllers",
            "wingsuit gestures: {phase} ({why}) {}",
            Measures(input.and_then(|input| input.pose)),
        ),
        Some((phase, None)) => tracing::info!(
            target: "controllers",
            "wingsuit gestures: {phase} {}",
            Measures(input.and_then(|input| input.pose)),
        ),
    }
}

/// The arm measures of a pose, for the log.
struct Measures(Option<FlightPose>);

impl fmt::Display for Measures {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Some(pose) = self.0 else {
            return f.write_str("with no arm pose");
        };
        write!(
            f,
            "with lateral [{:.2}, {:.2}] reach [{:.2}, {:.2}] height [{:.2}, {:.2}] spans, \
             arm angle [{:.0}, {:.0}] and palm roll [{:.0}, {:.0}] degrees",
            pose.lateral[0],
            pose.lateral[1],
            pose.reach[0],
            pose.reach[1],
            pose.height[0],
            pose.height[1],
            pose.angle_deg[0],
            pose.angle_deg[1],
            pose.palm_roll_deg[0],
            pose.palm_roll_deg[1],
        )
    }
}

#[derive(Debug, Copy, Clone)]
struct Calibration {
    grip_offset: [GripOffset; 2],
    dimensions: BodyDimensions,
}

impl Calibration {
    fn same_bits(self, other: Self) -> bool {
        self.values().map(f32::to_bits) == other.values().map(f32::to_bits)
            && self.dimensions.seated_eye_height.map(f32::to_bits)
                == other.dimensions.seated_eye_height.map(f32::to_bits)
    }

    fn values(self) -> [f32; 20] {
        let [left, right] = self.grip_offset;
        let body = self.dimensions;
        [
            left.position_m.x,
            left.position_m.y,
            left.position_m.z,
            left.rotation_deg.x,
            left.rotation_deg.y,
            left.rotation_deg.z,
            right.position_m.x,
            right.position_m.y,
            right.position_m.z,
            right.rotation_deg.x,
            right.rotation_deg.y,
            right.rotation_deg.z,
            body.height,
            body.eye_height,
            body.shoulder_height,
            body.shoulder_width,
            body.arm_span,
            body.upper_arm,
            body.forearm,
            body.hand,
        ]
    }
}

fn observation(tick: &Tick<'_>, desired: &[Desired], now: Instant) -> Option<GestureInput> {
    let packet = flight_pose::for_frame(tick.frame, now)?;
    Some(GestureInput {
        sample: packet.sample(),
        mode: tick.detection.mode,
        airborne: tick.airborne,
        deploy_grapple: deploy_grapple(tick.detection, tick.airborne, tick.grapple),
        gameplay: suspension(tick).is_none(),
        canopy_requested: canopy(desired),
        tumbling: tick.tumbling,
        pose: FlightPose::from_packet(
            &packet,
            &FlightCalibration {
                grip_offset: &tick.grip_offset,
                dimensions: tick.dimensions,
            },
            now,
        ),
        claims: claims(tick, Stamp::now()),
    })
}

fn evaluate_input(
    state: &mut FlightState,
    calibration: Calibration,
    input: Option<GestureInput>,
    config: &WingsuitGesturesTuning,
) -> GestureCommands {
    state.calibrate(calibration);
    let Some(input) = input else {
        state.gestures.tracking_lost();
        return GestureCommands::default();
    };
    state.gestures.step(input, config)
}

fn commit_input(
    state: &mut FlightState,
    commands: GestureCommands,
    input: Option<GestureInput>,
    config: &WingsuitGesturesTuning,
    context: DeployContext,
    desired: &mut Vec<Desired>,
) {
    state.retract_active_wire = false;
    let Some(mut input) = input else {
        if !canopy(desired) {
            state.gestures.tracking_lost();
        } else {
            state.reset();
        }
        return;
    };
    input.canopy_requested |= canopy(desired);
    // A new line fired after the deployment retracted the old one is not the deployment's to
    // retract; the guard clears once the player is out of the fall or the suit.
    if !input.deploy_grapple && !matches!(input.stage(), Stage::Fall | Stage::Parachute) {
        state.retracted_line = false;
    }
    if state.gestures.revalidate(input, config) == GestureAvailability::Unavailable {
        if input.blocked() != Some(Blocked::NoPose) {
            state.reset();
        }
        return;
    }
    // The suit's opening act is taken by the fall out of the parachute, not by the canopy state:
    // cut the canopy first, and the retry opens the suit once the fall begins.
    if input.stage() == Stage::Parachute && commands.transition == Some(SuitTransition::Deploy) {
        desired.push(Desired {
            target: Target {
                map: MapKind::Player,
                action: CANCEL,
            },
            want: Want::Click,
        });
        return;
    }
    let stage = match input.stage() {
        // A remaining canopy command (not a deploy, which cuts the canopy above) is read as a
        // fall's: the parachute has no suit command of its own.
        Stage::Parachute => Stage::Fall,
        stage => stage,
    };
    match desired_for(commands, stage, canopy(desired)) {
        Ok(inputs) => {
            if commands.transition == Some(SuitTransition::Deploy) {
                desired.retain(|input| {
                    input.target.map != MapKind::Player
                        || !matches!(
                            input.target.action,
                            FIRE_GRAPPLE | RETRACT_GRAPPLE | PUSH_GRAPPLE
                        )
                });
                let retract = input.deploy_grapple && context.retract_line;
                state.retract_active_wire = retract && !state.retracted_line;
                if let Some(previous) = state.pending_deploy.replace(PendingDeploy {
                    mode: input.mode,
                    traversal: context.traversal,
                    reading: context.reading,
                }) {
                    tracing::info!(
                        target: "controllers",
                        previous_mode = ?previous.mode,
                        previous_traversal = ?previous.traversal,
                        previous_vertical_mps = ?previous.reading.map(|reading| reading.vertical_mps),
                        previous_height_m = ?previous.reading.and_then(|reading| reading.height_m),
                        mode = ?input.mode,
                        traversal = ?context.traversal,
                        vertical_mps = ?context.reading.map(|reading| reading.vertical_mps),
                        height_m = ?context.reading.and_then(|reading| reading.height_m),
                        "wingsuit gestures: the last opening request did not open the suit; asking again"
                    );
                }
                tracing::info!(
                    target: "controllers",
                    vertical_mps = ?context.reading.map(|reading| reading.vertical_mps),
                    height_m = ?context.reading.and_then(|reading| reading.height_m),
                    mode = ?input.mode,
                    traversal = ?context.traversal,
                    retract,
                    "wingsuit gestures: sent the suit's opening"
                );
            }
            desired.extend(inputs);
        }
        Err(rejection) => {
            tracing::info!(
                target: "controllers",
                ?rejection,
                ?stage,
                "wingsuit gestures: the commands were rejected; the gestures start over"
            );
            state.reset();
        }
    }
}

fn retract_committed_wire(state: &mut FlightState, retract: impl FnOnce()) {
    if std::mem::take(&mut state.retract_active_wire) {
        retract();
        state.retracted_line = true;
    }
}

fn cancel_without_tracking(state: &mut FlightState, tick: &Tick<'_>, desired: &[Desired]) {
    if canopy(desired) {
        state.gestures.note_canopy_request();
    }
    if suspension(tick).is_some()
        || !matches!(
            tick_stage(tick),
            Stage::Fall | Stage::Parachute | Stage::Tumble
        )
        || canopy(desired)
        || claims(tick, Stamp::now()) != [HandClaims::default(); 2]
    {
        state.reset();
    }
}

/// The stage the gestures see this tick, as [`GestureInput::stage`] reads it.
fn tick_stage(tick: &Tick<'_>) -> Stage {
    if deploy_grapple(tick.detection, tick.airborne, tick.grapple) {
        Stage::Fall
    } else if tick.tumbling {
        Stage::Tumble
    } else {
        Stage::of(tick.detection.mode, tick.airborne)
    }
}

/// The first reason the binding owner suspends gameplay input for the gestures, if any. A tumble
/// through the air is the one ragdoll the gestures run in.
fn suspension(tick: &Tick<'_>) -> Option<Suspension> {
    if !tick.ready {
        Some(Suspension::MaskedHands)
    } else if tick.detection.mode == Mode::Ui {
        Some(Suspension::Menu)
    } else if tick.detection.held.is_some() {
        Some(Suspension::ModeChanging)
    } else if tick.ragdoll && !tick.tumbling {
        Some(Suspension::Ragdoll)
    } else if weapons::inventory::status().stashed {
        Some(Suspension::Stashed)
    } else {
        None
    }
}

fn canopy(desired: &[Desired]) -> bool {
    desired
        .iter()
        .any(|input| input.target.map == MapKind::Player && input.target.action == OPEN_PARACHUTE)
}

fn claims(tick: &Tick<'_>, now: Stamp) -> [HandClaims; 2] {
    let mechanical = weapons::reload::mechanical_hands();
    // Only the finish half and a stand-down change the brace, so the record is current here.
    let held = contents::hands();
    Hand::BOTH.map(|hand| {
        let i = hand.index();
        let grip = grip::current(hand, now, grip::max_age(tick.dt))
            .is_some_and(|grip| claims_gesture(grip.source));
        HandClaims {
            grip: grip || tick.grabs[i].is_some() || held[i].braces.is_some(),
            slot: tick.frame.hand(hand).buttons.contains(Button::SqueezePress)
                && tick.reaches[i].iter().copied().any(GrabVolume::on_body),
            mechanical: mechanical[i],
            grapple: grapple_claim(tick.detection, tick.airborne, tick.grapple),
        }
    })
}

/// An active line in free flight, a reel-in, or a hang can yield to deployment. A reel's states
/// take the suit's opening act directly, so the request goes in while the reel still runs; a hang's
/// states have no opening of their own, and every other yielding line is retracted first, with the
/// request following once the character has fallen clear and retried while the pose is held.
fn deploy_grapple(detection: Detection, airborne: bool, grapple: bool) -> bool {
    grapple
        && match detection.traversal {
            Some(Traversal::PreReel | Traversal::ReelingIn) => matches!(
                detection.mode,
                Mode::OnFoot(OnFootVariant::Ground) | Mode::Airborne(AirborneVariant::Falling)
            ),
            Some(Traversal::PreHang | Traversal::ReeledIn) => matches!(
                detection.mode,
                Mode::OnFoot(OnFootVariant::Ground)
                    | Mode::Airborne(AirborneVariant::Falling | AirborneVariant::Parachute)
            ),
            None => Stage::of(detection.mode, airborne) == Stage::Fall,
        }
}

/// Whether a deploy on the active line retracts the wire before the opening is sent: a hang's
/// states have no suit opening of their own, and an attached line in free flight is retracted as
/// before. A reel's states take the opening act directly and the opening state retracts the wire
/// itself, so a reel's wire is left for the game.
fn deploy_retracts_wire(detection: Detection, airborne: bool, grapple: bool) -> bool {
    deploy_grapple(detection, airborne, grapple)
        && !matches!(
            detection.traversal,
            Some(Traversal::PreReel | Traversal::ReelingIn)
        )
}

fn grapple_claim(detection: Detection, airborne: bool, grapple: bool) -> bool {
    (grapple || detection.traversal.is_some()) && !deploy_grapple(detection, airborne, grapple)
}

/// Whether a grip of `source` claims its hand away from the gestures. Neither the line's finger
/// pose nor a flat palm does: the grapple claims the hand through [`grapple_claim`] for exactly as
/// long as it should, while the line's pose outlasts the line by a few ticks, and a flat palm is a
/// passive contact, which the fingers also report in free fall with the arms spread, not a grip.
fn claims_gesture(source: GripSource) -> bool {
    !holds_item(source) && ![grip::GRAPPLE_LINE, grip::SURFACE].contains(&source)
}

/// Whether a grip of `source` is a held item, which rides along in the hand rather than claiming
/// it. A magazine is the reload's, which claims the hand itself.
fn holds_item(source: GripSource) -> bool {
    [
        weapon_grips::GUN,
        weapon_grips::GRENADE,
        weapon_grips::C4,
        physical_grips::PICKUP,
    ]
    .contains(&source)
}

#[cfg(test)]
mod tests;
