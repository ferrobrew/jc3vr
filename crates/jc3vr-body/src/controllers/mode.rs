//! The per-tick mode detector: which of the game's control modes the player is in, and so which
//! OpenXR action set and which bindings apply.
//!
//! It runs once per engine input tick, in the input tick's game stage
//! (the gameplay crate's `controllers::bindings::stage`), in two halves:
//!
//! - [`read_snapshot`], the imperative shell: one read of the local character's state words, the
//!   vehicle predicates only while a vehicle state is indicated, the grapple traversal bits, and the
//!   pause and UI signals, into a [`ModeSnapshot`];
//! - [`ModeDetector::observe`], the functional core: the ordered rules
//!   (`docs/mod/input/controllers.md`, "Mode detection") over the snapshot, with the
//!   debounce and the hold cases.
//!
//! The rules, first match wins:
//!
//! 1. A menu is up: [`Mode::Ui`]. The signals are the clock's pause (which covers the pause menu,
//!    the commlink, the pause utility, and the other pause reasons), the player action map's UI
//!    blocker (a game screen owns input, which covers the map without a pause), and the mod's own
//!    editing capture. A visible read-only panel is not a menu signal.
//! 2. A teleport is in flight, or the character is not readable (no character, no control
//!    parameters, or no animation instance in the first frames after a spawn): hold the current
//!    mode.
//! 3. Seated in a vehicle, including the entry and exit animations: [`Mode::Vehicle`]. The attach
//!    state is a state-machine predicate, so it outranks the raw state bits an ejection or an exit
//!    passes through. The predicate holds in a short list of the game's vehicle states and the
//!    motorbike's riding bit, and most entry and exit states are in neither (the no-door entry, the
//!    stunt-area entries and exits, the grapple reel into a seat), so the seat tables' entry and
//!    exit states count too while the character has a vehicle
//!    ([`in_vehicle_sequence`]).
//! 4. Grapple traversal: the gameplay mode (on foot or airborne) holds, and the traversal is
//!    flagged.
//! 5. to 7. The wingsuit, the parachute, and falling: [`Mode::Airborne`].
//! 8. and 9. Swimming and everything else: [`Mode::OnFoot`].
//!
//! A change between gameplay modes must persist for the controls tuning's `mode.debounce_ticks`
//! ticks before it takes effect, so a one-tick flicker during an animation blend does not switch
//! the action set. Entering and leaving the UI is immediate: the UI signals do not flicker, and a
//! late switch would send a menu press to the gameplay bindings.

use std::sync::{
    LazyLock,
    atomic::{AtomicBool, Ordering},
};

use jc3gi::{
    character::character::Character,
    clock::Clock,
    game_world::GameWorld,
    input::input_action_map::{InputSystemBlocker, LocalPlayerActionMap},
    state::StateBitFlag,
    vehicle::vehicle::Seat,
};
use jc3vr_core::{game_tick::GameTick, hash::StateSet};
use jc3vr_input::{capture::debug_ui_capture, frame::ActionSetKind};
use parking_lot::Mutex;

use crate::{
    controllers::{
        intent::tuning::CONTROLS,
        physics::{grapple_hook, local_player::LocalPlayer},
        roomscale::seat::{self, SeatPhase},
    },
    hooks::animation::active_state_type_id,
};

/// The mod contributes a UI-mode signal only while it owns editing input.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum DebugUiCapture {
    #[default]
    Released,
    Editing,
}

impl DebugUiCapture {
    pub(crate) fn current() -> Self {
        if debug_ui_capture().is_some_and(|snapshot| snapshot.edit_capture.any()) {
            Self::Editing
        } else {
            Self::Released
        }
    }

    pub(crate) const fn is_editing(self) -> bool {
        matches!(self, Self::Editing)
    }
}

/// The control mode the bindings act in.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum Mode {
    /// On foot, including swimming.
    OnFoot(OnFootVariant),
    /// Seated in a vehicle.
    Vehicle(VehicleSeat),
    /// Falling, the wingsuit, or the parachute.
    Airborne(AirborneVariant),
    /// A game menu (or the mod's panel) is up.
    Ui,
}

impl Mode {
    /// The OpenXR mode set this mode selects. Falling and the parachute share `on_foot`, whose
    /// actions they read alike, so a grapple jump does not switch sets; the wingsuit has its own.
    /// A seat selects its class's set, driver or passenger.
    pub const fn action_set(self) -> ActionSetKind {
        match self {
            Mode::OnFoot(_)
            | Mode::Airborne(AirborneVariant::Falling | AirborneVariant::Parachute) => {
                ActionSetKind::OnFoot
            }
            Mode::Airborne(AirborneVariant::Wingsuit) => ActionSetKind::Wingsuit,
            Mode::Vehicle(seat) => match seat.class {
                VehicleClass::Helicopter => ActionSetKind::Helicopter,
                VehicleClass::Plane => ActionSetKind::Plane,
                VehicleClass::Motorcycle
                | VehicleClass::Car
                | VehicleClass::Sea
                | VehicleClass::Mech
                | VehicleClass::Unknown => ActionSetKind::LandVehicle,
            },
            Mode::Ui => ActionSetKind::Ui,
        }
    }

    /// Whether this is one of the two gameplay modes grapple traversal holds.
    const fn is_traversal_mode(self) -> bool {
        matches!(self, Mode::OnFoot(_) | Mode::Airborne(_))
    }
}

impl Default for Mode {
    fn default() -> Self {
        Mode::OnFoot(OnFootVariant::Ground)
    }
}

/// The on-foot variants.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum OnFootVariant {
    Ground,
    Swimming,
}

/// The airborne variants.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum AirborneVariant {
    /// Falling, free-falling, or fast-falling.
    Falling,
    Wingsuit,
    /// The parachute, including hanging from a vehicle-attached parachute.
    Parachute,
}

/// The seat the player occupies.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub struct VehicleSeat {
    pub class: VehicleClass,
    /// Whether the player is in the driver's seat, which selects the driver bindings.
    pub driver: bool,
}

/// The vehicle classes the bindings distinguish, resolved in the order listed.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum VehicleClass {
    Helicopter,
    Plane,
    Motorcycle,
    Car,
    /// Boats and jetskis, which share one class: no jetski discriminator is bound.
    Sea,
    /// The mech: it walks on the car's stick actions and has its own punch, jump, and weapons.
    Mech,
    /// The attach state is up but the vehicle is not (yet) resolvable, or is of no class above.
    /// Bound like a car.
    Unknown,
}

/// A grapple traversal sub-state, flagged for the hand tiers. The gameplay mode holds through it.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum Traversal {
    /// The reel-in wind-up.
    PreReel,
    /// Reeling in.
    ReelingIn,
    /// The wind-up to a hang.
    PreHang,
    /// Reeled onto an attach point with a live wire.
    ReeledIn,
}

/// What the detector concluded this tick.
#[derive(Debug, Copy, Clone, PartialEq, Eq, Default)]
pub struct Detection {
    pub mode: Mode,
    pub traversal: Option<Traversal>,
    /// Why the mode was held rather than re-evaluated, if it was.
    pub held: Option<HoldReason>,
}

/// Why the detector held the previous mode.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum HoldReason {
    /// A teleport is in flight.
    Teleporting,
    /// The character, its control parameters, or its animation instance is not readable yet.
    CharacterUnavailable,
    /// A new mode is waiting out the debounce.
    Debouncing,
}

/// The engine state the rules read, gathered once per tick by [`read_snapshot`].
#[derive(Debug, Copy, Clone, PartialEq, Eq, Default)]
pub struct ModeSnapshot {
    pub ui: UiSignals,
    /// A deferred teleport is being serviced.
    pub teleporting: bool,
    /// `None` when the local character is not readable (rule 2).
    pub character: Option<CharacterSnapshot>,
}

/// The menu signals of rule 1.
#[derive(Debug, Copy, Clone, PartialEq, Eq, Default)]
pub struct UiSignals {
    /// The game clock is stopped: some pause reason (the pause menu, the commlink, the pause
    /// utility, a message box, ...) holds.
    pub clock_stopped: bool,
    /// A game UI screen has input priority (the player action map's UI blocker).
    pub screen_focus: bool,
    /// The mod owns editing input; a visible read-only panel does not assert this signal.
    pub mod_panel: bool,
}

impl UiSignals {
    pub const fn any(self) -> bool {
        self.clock_stopped || self.screen_focus || self.mod_panel
    }
}

/// The local character's state for the gameplay rules.
#[derive(Debug, Copy, Clone, PartialEq, Eq, Default)]
pub struct CharacterSnapshot {
    /// The first three state-bitflag words, indexed by [`StateBitFlag`] value.
    pub state_bits: [u64; 3],
    /// `Some` while the character is in a vehicle attach state (seated, or entering or leaving), or
    /// in an entry or exit state of the seat tables with a vehicle ([`in_vehicle_sequence`]).
    pub vehicle: Option<VehicleSeat>,
    /// The seat tables' phase of the body rule system's current state.
    pub seat: SeatPhase,
    /// The body rule system's current state, by its name hash.
    pub rule_state: Option<u32>,
    /// Whether the character has a vehicle.
    pub has_vehicle: bool,
    /// Whether the grappling hook has a live wire.
    pub grapple_wire: bool,
    /// Whether the character is reeled in or hangs from the grapple.
    pub reeled_in: bool,
}

impl CharacterSnapshot {
    /// Whether `flag` is set in the state words.
    pub fn has(&self, flag: StateBitFlag) -> bool {
        let bit = flag as u32 as usize;
        self.state_bits
            .get(bit / 64)
            .is_some_and(|word| (word >> (bit % 64)) & 1 != 0)
    }

    /// Whether the state words say the character swims, at the surface or underwater.
    pub fn swimming(&self) -> bool {
        self.has(StateBitFlag::SB_IS_SWIMMING) || self.has(StateBitFlag::SB_IS_UW_SWIMMING)
    }

    /// Whether the character has left its vehicle partway through an exit: the seat tables still
    /// read the exit, but the character has no vehicle and is out of the game's attach states. The
    /// detached half of an exit by parachute, of a fall out of the seat, and of a jump off a roof
    /// are this, and the character is under the canopy or in the air by then.
    pub fn left_vehicle(&self) -> bool {
        self.seat == SeatPhase::Exiting && !self.has_vehicle && self.vehicle.is_none()
    }
}

/// The debounced mode state machine.
#[derive(Debug, Clone, Default)]
pub(crate) struct ModeDetector {
    current: Detection,
    /// A gameplay mode that differs from the current one, and for how many consecutive ticks it
    /// has been classified.
    candidate: Option<(Mode, u32)>,
}

impl ModeDetector {
    pub const fn new() -> Self {
        Self {
            current: Detection {
                mode: Mode::OnFoot(OnFootVariant::Ground),
                traversal: None,
                held: None,
            },
            candidate: None,
        }
    }

    /// The last detection.
    pub fn current(&self) -> Detection {
        self.current
    }

    /// Fold one tick's snapshot in and return the detection.
    pub fn observe(&mut self, snapshot: &ModeSnapshot, debounce_ticks: u32) -> Detection {
        if snapshot.ui.any() {
            self.candidate = None;
            self.current = Detection {
                mode: Mode::Ui,
                traversal: None,
                held: None,
            };
            return self.current;
        }
        // Leaving the UI is immediate too: the mode under the menu is re-classified from scratch.
        let leaving_ui = self.current.mode == Mode::Ui;

        let hold = |reason| Detection {
            held: Some(reason),
            ..self.current
        };
        if snapshot.teleporting {
            self.current = hold(HoldReason::Teleporting);
            return self.current;
        }
        let Some(character) = snapshot.character else {
            self.current = hold(HoldReason::CharacterUnavailable);
            return self.current;
        };

        let traversal = traversal(&character);
        let classified = match (traversal, self.current.mode) {
            (Some(_), previous) if previous.is_traversal_mode() && character.vehicle.is_none() => {
                previous
            }
            _ => classify(&character),
        };

        let mode = if leaving_ui || classified == self.current.mode {
            self.candidate = None;
            classified
        } else {
            let seen = match self.candidate {
                Some((mode, ticks)) if mode == classified => ticks + 1,
                _ => 1,
            };
            if seen >= debounce_ticks.max(1) {
                self.candidate = None;
                classified
            } else {
                self.candidate = Some((classified, seen));
                self.current = Detection {
                    mode: self.current.mode,
                    traversal,
                    held: Some(HoldReason::Debouncing),
                };
                return self.current;
            }
        };
        self.current = Detection {
            mode,
            traversal,
            held: None,
        };
        self.current
    }
}

/// Rules 3 and 5 to 9 over a readable character.
pub fn classify(character: &CharacterSnapshot) -> Mode {
    if let Some(seat) = character.vehicle {
        return Mode::Vehicle(seat);
    }
    if character.has(StateBitFlag::SB_IS_WINGSUIT) {
        return Mode::Airborne(AirborneVariant::Wingsuit);
    }
    if character.has(StateBitFlag::SB_IS_PARACHUTING)
        || character.has(StateBitFlag::SB_IN_ATTACHED_TO_PARACHUTE)
    {
        return Mode::Airborne(AirborneVariant::Parachute);
    }
    if character.has(StateBitFlag::SB_IS_FALLING)
        || character.has(StateBitFlag::SB_IS_FREE_FALLING)
        || character.has(StateBitFlag::SB_IS_FASTFALLING)
    {
        return Mode::Airborne(AirborneVariant::Falling);
    }
    if character.swimming() {
        return Mode::OnFoot(OnFootVariant::Swimming);
    }
    Mode::OnFoot(OnFootVariant::Ground)
}

/// Rule 4's traversal sub-state. The character bits come first: the hook's own state is sticky
/// after a reel ends, so the reeled-in state also needs a live wire.
pub fn traversal(character: &CharacterSnapshot) -> Option<Traversal> {
    if character.has(StateBitFlag::SB_IN_PRE_REEL) {
        Some(Traversal::PreReel)
    } else if character.has(StateBitFlag::SB_IN_REELING_IN) {
        Some(Traversal::ReelingIn)
    } else if character.has(StateBitFlag::SB_IN_PRE_HANG) {
        Some(Traversal::PreHang)
    } else if character.reeled_in && character.grapple_wire {
        Some(Traversal::ReeledIn)
    } else {
        None
    }
}

/// Run the detector for this input tick: read the engine, fold the snapshot in, select the action
/// set, and publish the detection for [`current`]. Called from the game stage while the controllers
/// are enabled.
pub fn tick(game: &GameTick<'_>) -> Detection {
    let snapshot = read_snapshot(game);
    let mut detector = DETECTOR.lock();
    let before = detector.current().mode;
    let detection = detector.observe(&snapshot, CONTROLS.get().mode.debounce_ticks);
    drop(detector);
    if before != detection.mode {
        tracing::debug!(target: "controllers", ?before, after = ?detection.mode, "mode change");
    }
    if let Some(character) = &snapshot.character {
        warn_on_disagreement(character, &detection);
        note_left_vehicle(character, &detection);
    }
    *LAST_SNAPSHOT.lock() = Some(snapshot);
    jc3vr_view::vr::input::set_active_action_set(detection.mode.action_set());
    detection
}

/// The last detection, for the debug UI and the other subsystems.
pub fn current() -> Detection {
    DETECTOR.lock().current()
}

/// The last snapshot the detector read, for the debug UI.
pub fn last_snapshot() -> Option<ModeSnapshot> {
    *LAST_SNAPSHOT.lock()
}

/// Whether the character hung on the wall a grapple's reel ended at, at the last snapshot
/// ([`hangs_on_wall`]).
pub fn on_wall() -> bool {
    LAST_SNAPSHOT
        .lock()
        .and_then(|snapshot| snapshot.character)
        .is_some_and(|character| hangs_on_wall(character.rule_state))
}

/// Whether `rule_state`, the body rule system's, is one of the grapple's wall attaches: a clip holds
/// the character against the wall the reel brought him to, which none of the grapple's own predicates
/// report. The game counts him as supported there.
pub(crate) fn hangs_on_wall(rule_state: Option<u32>) -> bool {
    static ATTACHES: LazyLock<StateSet> = LazyLock::new(|| {
        StateSet::new([
            "S_GRAPPLE_ATTACH_0",
            "S_GRAPPLE_ATTACH_120L",
            "S_GRAPPLE_ATTACH_120R",
        ])
    });
    rule_state.is_some_and(|state| ATTACHES.contains(state))
}

/// Whether the character had left its vehicle partway through an exit at the last snapshot
/// ([`CharacterSnapshot::left_vehicle`]).
pub fn left_vehicle() -> bool {
    LAST_SNAPSHOT
        .lock()
        .and_then(|snapshot| snapshot.character)
        .is_some_and(|character| character.left_vehicle())
}

/// Read the engine state the rules need, in a game tick before the world update (the game stage):
/// the vehicle predicates walk the animation rule system and the interaction graph, which the world
/// update mutates.
pub(crate) fn read_snapshot(game: &GameTick<'_>) -> ModeSnapshot {
    let ui = UiSignals {
        clock_stopped: unsafe { Clock::get() }.is_some_and(|clock| clock.m_Stop),
        screen_focus: unsafe { LocalPlayerActionMap::get() }.is_some_and(|map| {
            map.as_input_action_map().m_Disabled & (1 << InputSystemBlocker::Ui as u32) != 0
        }),
        mod_panel: DebugUiCapture::current().is_editing(),
    };
    let teleporting =
        unsafe { GameWorld::get() }.is_some_and(|world| unsafe { world.IsTeleporting() });
    let character =
        LocalPlayer::get(game).and_then(|player| unsafe { read_character(player.character()) });
    ModeSnapshot {
        ui,
        teleporting,
        character,
    }
}

/// Warn, once for each state, when the seat tables put the character in an entry or an exit, and
/// the settled mode is not a vehicle: the mode detection missed a state the seat tracker knows,
/// which is how the F1 car's no-door entry went unseen for a second.
fn warn_on_disagreement(character: &CharacterSnapshot, detection: &Detection) {
    let Some(state) = character.rule_state else {
        return;
    };
    if !disagrees(character, detection) {
        return;
    }
    let mut warned = WARNED.lock();
    if warned.len() >= WARN_LIMIT || warned.contains(&state) {
        return;
    }
    warned.push(state);
    tracing::warn!(
        target: "controllers",
        state = format_args!("{state:#010x}"),
        name = seat::state_name(state),
        seat = character.seat.label(),
        mode = ?detection.mode,
        has_vehicle = character.has_vehicle,
        "mode: the seat tables put the character in a vehicle entry or exit, but the mode is not a vehicle"
    );
}

/// Whether the seat tables say the character enters or exits a vehicle while the mode, settled and
/// not a menu, is not one. An exit whose character has left the vehicle
/// ([`CharacterSnapshot::left_vehicle`]) is not a vehicle any more, and the mode is right not to
/// count it.
fn disagrees(character: &CharacterSnapshot, detection: &Detection) -> bool {
    character.seat.is_transition()
        && !character.left_vehicle()
        && detection.held.is_none()
        && !matches!(detection.mode, Mode::Vehicle(_) | Mode::Ui)
}

/// Log the tick the character leaves its vehicle partway through an exit, once for each time it
/// does: the view's entry and exit steps end there.
fn note_left_vehicle(character: &CharacterSnapshot, detection: &Detection) {
    let left = character.left_vehicle();
    if LEFT_VEHICLE.swap(left, Ordering::Relaxed) == left || !left {
        return;
    }
    tracing::info!(
        target: "controllers",
        state = format_args!("{:#010x}", character.rule_state.unwrap_or_default()),
        name = character.rule_state.and_then(seat::state_name),
        mode = ?detection.mode,
        "mode: the character left the vehicle partway through its exit"
    );
}

/// Whether the last snapshot had the character out of its vehicle partway through an exit, for
/// [`note_left_vehicle`]'s edge.
static LEFT_VEHICLE: AtomicBool = AtomicBool::new(false);

/// The states [`warn_on_disagreement`] has warned of.
static WARNED: Mutex<Vec<u32>> = Mutex::new(Vec::new());

/// The most distinct states [`warn_on_disagreement`] warns of.
const WARN_LIMIT: usize = 32;

/// The detector state, advanced by [`tick`].
static DETECTOR: Mutex<ModeDetector> = Mutex::new(ModeDetector::new());

static LAST_SNAPSHOT: Mutex<Option<ModeSnapshot>> = Mutex::new(None);

/// The character half of [`read_snapshot`], or `None` while any pointer the rules need is null.
unsafe fn read_character(character: &Character) -> Option<CharacterSnapshot> {
    let control = unsafe { character.m_ControlParameters.as_ref() }?;
    // The state-machine predicates chase the body rule system's current state with no null checks.
    let rule_state = unsafe { active_state_type_id(character) };
    if character.m_AnimatedModel.m_InstanceData.is_null() || rule_state.is_none() {
        return None;
    }
    let vm = &control.m_UserVM;
    let state_bits = [
        vm.m_CurrentStateBitFlags0,
        vm.m_CurrentStateBitFlags1,
        vm.m_CurrentStateBitFlags2,
    ];
    let seat = seat::classify(rule_state);
    let has_vehicle = !unsafe { character.GetVehiclePtr() }.is_null();
    let vehicle = in_vehicle_sequence(
        unsafe { character.IsInVehicleAttachState() },
        seat,
        has_vehicle,
    )
    .then(|| unsafe { read_vehicle(character) });
    let hook = unsafe { grapple_hook::of(character) };
    let grapple_wire = hook.is_some_and(|h| h.m_ActiveWire.exists());
    let reeled_in = hook.is_some()
        && (unsafe { character.IsReeledIn() } || unsafe { character.IsGrappleHanging() });
    Some(CharacterSnapshot {
        state_bits,
        vehicle,
        seat,
        rule_state,
        has_vehicle,
        grapple_wire,
        reeled_in,
    })
}

/// Whether the character is in a vehicle sequence for rule 3: the game's attach predicate holds, or
/// the body rule system is in an entry or exit state of the seat tables while the character has a
/// vehicle. The predicate covers a short list of the game's states (the car's idle, passenger,
/// seat-switch, and reverse states, the ground entry, the exiting state, the mounted gun's idle,
/// and the ejection death) and the motorbike's riding bit, so the no-door entry, the stunt-area
/// entries and exits, and the grapple's reel into a seat are in neither. Without a vehicle an
/// entry state is a mounted gun's or a tripod's, which the vehicle modes do not serve.
pub fn in_vehicle_sequence(attach: bool, seat: SeatPhase, has_vehicle: bool) -> bool {
    attach || (seat.is_transition() && has_vehicle)
}

/// Resolve the vehicle class and seat. The class predicates each walk the interaction graph, so
/// they run only while the attach state holds, in the resolution order.
unsafe fn read_vehicle(character: &Character) -> VehicleSeat {
    let class = unsafe {
        if character.IsAttachedToMech() {
            VehicleClass::Mech
        } else if character.IsAttachedToHelicopter() {
            VehicleClass::Helicopter
        } else if character.IsAttachedToAirVehicle() {
            VehicleClass::Plane
        } else if character.IsAttachedToLandVehicle() {
            if character.IsRidingMC() {
                VehicleClass::Motorcycle
            } else {
                VehicleClass::Car
            }
        } else if character.IsAttachedToSeaVehicle() {
            VehicleClass::Sea
        } else {
            VehicleClass::Unknown
        }
    };
    let driver = unsafe { character.GetVehiclePtr().as_ref() }
        .is_some_and(|vehicle| vehicle.m_LocalPlayerSeat == Seat::EDriverSeat);
    VehicleSeat { class, driver }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn debounce_ticks() -> u32 {
        CONTROLS.get().mode.debounce_ticks
    }

    fn bits(flags: &[StateBitFlag]) -> [u64; 3] {
        let mut words = [0u64; 3];
        for &f in flags {
            let bit = f as u32 as usize;
            words[bit / 64] |= 1 << (bit % 64);
        }
        words
    }

    fn with_flags(flags: &[StateBitFlag]) -> ModeSnapshot {
        ModeSnapshot {
            character: Some(CharacterSnapshot {
                state_bits: bits(flags),
                ..Default::default()
            }),
            ..Default::default()
        }
    }

    fn in_vehicle(class: VehicleClass, driver: bool) -> ModeSnapshot {
        ModeSnapshot {
            character: Some(CharacterSnapshot {
                vehicle: Some(VehicleSeat { class, driver }),
                ..Default::default()
            }),
            ..Default::default()
        }
    }

    /// Observe `snapshot` until the debounce lets it through.
    fn settle(detector: &mut ModeDetector, snapshot: &ModeSnapshot) -> Detection {
        for _ in 0..debounce_ticks() {
            detector.observe(snapshot, debounce_ticks());
        }
        detector.current()
    }

    #[test]
    fn flags_read_across_words() {
        let c = CharacterSnapshot {
            state_bits: bits(&[StateBitFlag::SB_IS_SWIMMING, StateBitFlag::SB_IS_WINGSUIT]),
            ..Default::default()
        };
        assert!(c.has(StateBitFlag::SB_IS_SWIMMING));
        assert!(c.has(StateBitFlag::SB_IS_WINGSUIT));
        assert!(!c.has(StateBitFlag::SB_IS_PARACHUTING));
    }

    #[test]
    fn rules_follow_the_plan_order() {
        let classify_flags = |flags: &[StateBitFlag]| {
            classify(&CharacterSnapshot {
                state_bits: bits(flags),
                ..Default::default()
            })
        };
        assert_eq!(classify_flags(&[]), Mode::OnFoot(OnFootVariant::Ground));
        assert_eq!(
            classify_flags(&[StateBitFlag::SB_IS_UW_SWIMMING]),
            Mode::OnFoot(OnFootVariant::Swimming)
        );
        assert_eq!(
            classify_flags(&[StateBitFlag::SB_IS_FREE_FALLING]),
            Mode::Airborne(AirborneVariant::Falling)
        );
        // The parachute outranks the fall bits it overlaps with, and the wingsuit outranks both.
        assert_eq!(
            classify_flags(&[StateBitFlag::SB_IS_FALLING, StateBitFlag::SB_IS_PARACHUTING]),
            Mode::Airborne(AirborneVariant::Parachute)
        );
        assert_eq!(
            classify_flags(&[
                StateBitFlag::SB_IS_WINGSUIT,
                StateBitFlag::SB_IS_PARACHUTING
            ]),
            Mode::Airborne(AirborneVariant::Wingsuit)
        );
        assert_eq!(
            classify_flags(&[StateBitFlag::SB_IN_ATTACHED_TO_PARACHUTE]),
            Mode::Airborne(AirborneVariant::Parachute)
        );
        // A vehicle attach state outranks every bit (ejecting passes through it).
        let seated = CharacterSnapshot {
            state_bits: bits(&[StateBitFlag::SB_IS_FALLING]),
            vehicle: Some(VehicleSeat {
                class: VehicleClass::Plane,
                driver: true,
            }),
            ..Default::default()
        };
        assert!(matches!(classify(&seated), Mode::Vehicle(_)));
    }

    #[test]
    fn ui_is_immediate_both_ways() {
        let mut d = ModeDetector::new();
        settle(&mut d, &in_vehicle(VehicleClass::Car, true));
        let mut paused = in_vehicle(VehicleClass::Car, true);
        paused.ui.clock_stopped = true;
        assert_eq!(d.observe(&paused, debounce_ticks()).mode, Mode::Ui);
        let resumed = in_vehicle(VehicleClass::Car, true);
        assert!(matches!(
            d.observe(&resumed, debounce_ticks()).mode,
            Mode::Vehicle(_)
        ));
    }

    #[test]
    fn the_ui_signals_each_select_the_ui() {
        for ui in [
            UiSignals {
                clock_stopped: true,
                ..Default::default()
            },
            UiSignals {
                screen_focus: true,
                ..Default::default()
            },
            UiSignals {
                mod_panel: true,
                ..Default::default()
            },
        ] {
            let mut d = ModeDetector::new();
            let snapshot = ModeSnapshot {
                ui,
                ..Default::default()
            };
            assert_eq!(d.observe(&snapshot, debounce_ticks()).mode, Mode::Ui);
        }
    }

    #[test]
    fn a_one_tick_flicker_does_not_switch() {
        let mut d = ModeDetector::new();
        let ground = with_flags(&[]);
        let falling = with_flags(&[StateBitFlag::SB_IS_FALLING]);
        settle(&mut d, &ground);
        let flicker = d.observe(&falling, debounce_ticks());
        assert_eq!(flicker.mode, Mode::OnFoot(OnFootVariant::Ground));
        assert_eq!(flicker.held, Some(HoldReason::Debouncing));
        assert_eq!(
            d.observe(&ground, debounce_ticks()).mode,
            Mode::OnFoot(OnFootVariant::Ground)
        );
        // The interrupted candidate starts over.
        d.observe(&falling, debounce_ticks());
        assert_eq!(
            d.observe(&falling, debounce_ticks()).mode,
            Mode::Airborne(AirborneVariant::Falling)
        );
    }

    #[test]
    fn a_zero_debounce_switches_at_once() {
        let mut d = ModeDetector::new();
        let falling = with_flags(&[StateBitFlag::SB_IS_FALLING]);
        assert_eq!(
            d.observe(&falling, 0).mode,
            Mode::Airborne(AirborneVariant::Falling)
        );
    }

    #[test]
    fn spawn_and_teleport_hold_the_mode() {
        let mut d = ModeDetector::new();
        settle(&mut d, &in_vehicle(VehicleClass::Helicopter, true));
        let spawn = ModeSnapshot::default();
        let held = d.observe(&spawn, debounce_ticks());
        assert!(matches!(held.mode, Mode::Vehicle(_)));
        assert_eq!(held.held, Some(HoldReason::CharacterUnavailable));

        let mut teleport = with_flags(&[]);
        teleport.teleporting = true;
        let held = d.observe(&teleport, debounce_ticks());
        assert!(matches!(held.mode, Mode::Vehicle(_)));
        assert_eq!(held.held, Some(HoldReason::Teleporting));
    }

    #[test]
    fn traversal_holds_the_gameplay_mode() {
        let mut d = ModeDetector::new();
        let falling = with_flags(&[StateBitFlag::SB_IS_FREE_FALLING]);
        settle(&mut d, &falling);
        // Reeling in from the air, the character loses the fall bits; the set stays airborne.
        let reeling = with_flags(&[StateBitFlag::SB_IN_REELING_IN]);
        let detection = settle(&mut d, &reeling);
        assert_eq!(detection.mode, Mode::Airborne(AirborneVariant::Falling));
        assert_eq!(detection.traversal, Some(Traversal::ReelingIn));

        // From the ground, the same traversal stays on foot even though it sets the fall bits.
        let mut d = ModeDetector::new();
        settle(&mut d, &with_flags(&[]));
        let pre = with_flags(&[StateBitFlag::SB_IN_PRE_REEL, StateBitFlag::SB_IS_FALLING]);
        let detection = settle(&mut d, &pre);
        assert_eq!(detection.mode, Mode::OnFoot(OnFootVariant::Ground));
        assert_eq!(detection.traversal, Some(Traversal::PreReel));
    }

    #[test]
    fn a_reeled_state_needs_a_live_wire() {
        let mut c = CharacterSnapshot {
            reeled_in: true,
            ..Default::default()
        };
        assert_eq!(traversal(&c), None);
        c.grapple_wire = true;
        assert_eq!(traversal(&c), Some(Traversal::ReeledIn));
    }

    #[test]
    fn modes_select_their_action_sets() {
        let seat = |class, driver| Mode::Vehicle(VehicleSeat { class, driver });
        let cases = [
            (Mode::OnFoot(OnFootVariant::Ground), ActionSetKind::OnFoot),
            (Mode::OnFoot(OnFootVariant::Swimming), ActionSetKind::OnFoot),
            (
                Mode::Airborne(AirborneVariant::Falling),
                ActionSetKind::OnFoot,
            ),
            (
                Mode::Airborne(AirborneVariant::Parachute),
                ActionSetKind::OnFoot,
            ),
            (
                Mode::Airborne(AirborneVariant::Wingsuit),
                ActionSetKind::Wingsuit,
            ),
            (seat(VehicleClass::Car, true), ActionSetKind::LandVehicle),
            (
                seat(VehicleClass::Motorcycle, false),
                ActionSetKind::LandVehicle,
            ),
            (seat(VehicleClass::Sea, false), ActionSetKind::LandVehicle),
            (
                seat(VehicleClass::Unknown, true),
                ActionSetKind::LandVehicle,
            ),
            (seat(VehicleClass::Mech, true), ActionSetKind::LandVehicle),
            (
                seat(VehicleClass::Helicopter, false),
                ActionSetKind::Helicopter,
            ),
            (seat(VehicleClass::Plane, true), ActionSetKind::Plane),
            (Mode::Ui, ActionSetKind::Ui),
        ];
        for (mode, set) in cases {
            assert_eq!(mode.action_set(), set, "{mode:?}");
        }
    }

    #[test]
    fn an_entry_the_attach_predicate_misses_is_a_vehicle_sequence_with_a_vehicle() {
        // The no-door entry is in the seat tables but not in the game's attach list.
        assert!(in_vehicle_sequence(false, SeatPhase::Entering, true));
        assert!(in_vehicle_sequence(false, SeatPhase::Exiting, true));
        // A mounted gun's or a tripod's entry has no vehicle, so the vehicle modes do not serve it.
        assert!(!in_vehicle_sequence(false, SeatPhase::Entering, false));
        // A seated state outside the attach list (a mounted gun's) is left to its own handling.
        assert!(!in_vehicle_sequence(false, SeatPhase::Locked, true));
        assert!(!in_vehicle_sequence(false, SeatPhase::Out, true));
        // The attach predicate alone is enough, as it always was.
        assert!(in_vehicle_sequence(true, SeatPhase::Out, false));
    }

    #[test]
    fn a_settled_mode_that_misses_an_entry_is_a_disagreement() {
        let entering = CharacterSnapshot {
            seat: SeatPhase::Entering,
            ..Default::default()
        };
        let on_foot = Detection::default();
        assert!(disagrees(&entering, &on_foot));
        let vehicle = Detection {
            mode: Mode::Vehicle(VehicleSeat {
                class: VehicleClass::Car,
                driver: true,
            }),
            ..Detection::default()
        };
        assert!(!disagrees(&entering, &vehicle));
        // A held or debouncing detection has not settled, and a menu owns the mode.
        let debouncing = Detection {
            held: Some(HoldReason::Debouncing),
            ..on_foot
        };
        assert!(!disagrees(&entering, &debouncing));
        let ui = Detection {
            mode: Mode::Ui,
            ..on_foot
        };
        assert!(!disagrees(&entering, &ui));
        assert!(!disagrees(&CharacterSnapshot::default(), &on_foot));
    }

    #[test]
    fn the_detached_half_of_an_exit_has_left_the_vehicle() {
        // The parachute bail's detached half: the seat tables still read the exit, the character
        // has no vehicle, and the mode is the parachute.
        let detached = CharacterSnapshot {
            seat: SeatPhase::Exiting,
            state_bits: bits(&[StateBitFlag::SB_IS_PARACHUTING]),
            ..Default::default()
        };
        assert!(detached.left_vehicle());
        let parachute = Detection {
            mode: classify(&detached),
            ..Detection::default()
        };
        assert_eq!(parachute.mode, Mode::Airborne(AirborneVariant::Parachute));
        assert!(!disagrees(&detached, &parachute), "not a missed entry");
        // The attached half still has the vehicle, or is in the game's attach states.
        let attached = CharacterSnapshot {
            has_vehicle: true,
            ..detached
        };
        assert!(!attached.left_vehicle());
        let attach_state = CharacterSnapshot {
            vehicle: Some(VehicleSeat {
                class: VehicleClass::Car,
                driver: true,
            }),
            ..detached
        };
        assert!(!attach_state.left_vehicle());
        // An entry without a vehicle has not left one, and still warns.
        let entering = CharacterSnapshot {
            seat: SeatPhase::Entering,
            ..Default::default()
        };
        assert!(!entering.left_vehicle());
        assert!(disagrees(&entering, &Detection::default()));
    }
}
