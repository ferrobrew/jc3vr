//! The per-mode binding tables: from the tick's semantic actions to the game actions wanted this
//! tick. Pure, with the little state the tables need across ticks (the pause button's long press,
//! the timed presses, what each grip press is doing ([`GripLatch`]), the wingsuit's evade press,
//! and the menu and pad latches).
//!
//! Each mode reads the semantic actions of its action set ([`jc3vr_view::vr::input::semantic`]),
//! which the player can rebind in the runtime; [`jc3vr_view::vr::input::semantic::defaults`]
//! suggests the layout. The gestures, the grabs, the chords, and the pointers read the raw controls
//! instead, and what they claim of a hand is masked from the semantic actions bound there
//! ([`crate::controllers::bindings::intents`]).
//!
//! Where a semantic action stands for a gamepad button, it injects every gameplay action the game's
//! default gamepad keymap puts on that button, and the game's own context picks the one that
//! applies (a virtual gamepad button). This is what keeps the game's tap and hold overloads intact:
//! the reload button is also the holster (hold), `USE_VEHICLE_MOD` is nitrous (hold) and the turbo
//! jump (tap), `ENTER_VEHICLE` held enters the gunner seat, and the grapple tethers on a hold, all
//! decided by the game from the hold time the tracker ([`jc3vr_body::controllers::intent::hold`])
//! writes. The mod resolves two overloads itself, by the press's length: the pause action, whose
//! short press opens the commlink and long press pauses, and a vehicle's stunt and exit, which a
//! table reads as a short and a long press ([`sink::Input::Short`] and [`sink::Input::Long`]).
//!
//! One action drives the mod rather than the game: on foot, flicking `crouch_flick` (the dominant
//! stick's vertical axis by default) down toggles the seated crouch
//! ([`jc3vr_body::controllers::roomscale::toggle_seated_crouch`]).
//!
//! The shared input arbiter resolves the system chords before these tables. They consume only
//! accepted semantic values and never recognize or cancel a second chord.
//!
//! The sight tuning chord drives the mod too, and only while the sight tuning tool's marker is
//! placed ([`Controls::sight_chord`]): on foot, holding both grips and pressing the dominant A
//! captures the held weapon's sight offset ([`jc3vr_body::controllers::aim::sights::tuning`]).
//! While it is armed, the dominant grip withholds the grapple (squeeze the dominant grip first) and
//! both grips withhold the jump, so the chord neither grapples nor jumps.
//!
//! While the hand climb holds the player ([`Bindings::set_climbing`]), the jump and the move stick
//! do not reach the game, whose jump, walk, and run states would start under the climb: a jump's
//! press goes to the climb instead ([`Step::climb_jump`]), which mantles with a ledge's top in hand
//! and pushes off a wall without one, and the move action reads at rest. A jump held back stays so
//! until its button is released, so a push off a wall falls without the game's jump or parachute.
//! Where the player stands and the climb has no mantle for the press, it is the game's jump after
//! all ([`ClimbHold::jump_is_games`]), and the hands let go for it.
//!
//! The tables themselves are declared once, in [`declare`](mod@declare), over the vocabulary of
//! [`sink`]. [`Bindings::step`] evaluates them against the tick's intents, and [`describe`] reads
//! the same declarations to list what each input does, for the controls summary
//! ([`crate::controllers::summary`]).

#[cfg(test)]
pub(crate) mod coverage;
pub mod declare;
pub mod describe;
pub mod menu;
pub mod sink;

use glam::Vec2;
use jc3gi::input::input_action_map::Action;
use jc3vr_body::controllers::{
    grab::{
        GrabVolume,
        latch::{GripLatch, LatchTick},
    },
    intent::{
        config::{crouch_flick, long_press_s, menu_stick_push},
        controls::{ButtonControl, Controls, GrappleContext},
        hold::{Desired, MapKind, Target, Want},
    },
    mode::{AirborneVariant, Mode, VehicleClass, VehicleSeat},
};
use jc3vr_grapple::controllers::grapple_button::{
    GrappleButton, GrapplePermissions, GrappleTick, LockButton, SeatRequest, grapple_press,
};
use jc3vr_input::{
    frame::Hand,
    semantic::{
        SemanticSet,
        vocabulary::{
            ActionId, GlobalAction, HelicopterAction, LandVehicleAction, MenuAction, OnFootAction,
            PlaneAction, WingsuitAction,
        },
    },
};
use jc3vr_physical::controllers::physical_hands::climb::ClimbPress;
use jc3vr_view::vr::input::semantic::bound::{Physical, PhysicalSet};
use jc3vr_weapons::controllers::weapons::wheel::select::WheelPress;

use crate::controllers::{
    bindings::{
        bail::ExitLatch,
        intents::{Gestures, Intents, Mask, MaskScope, SemanticInput},
        policy_a::runtime::Tick,
        tables::{
            declare::{PAD_Y_VEHICLE, TableCtx, declare, exit_action, stunt_action},
            sink::{
                Axis, EvalSink, Input, Latches, MAX_TIMED, MenuLatch, PadLatch, Press, PressTimer,
                Sink, TimedLatch,
            },
        },
    },
    tuning::GAMEPLAY,
};

/// One tick's output of the tables.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Step {
    /// The wanted game actions.
    pub desired: Vec<Desired>,
    /// The body-turn input for the headpose's VR turn scheme, `-1..=1`, positive turning right.
    /// Zero in the modes whose tables use the turn stick themselves.
    pub body_turn: f32,
    /// The seated crouch toggle was flicked this tick.
    pub(crate) crouch_toggle: bool,
    /// The grab each hand's grip started this tick, indexed by [`Hand::index`]: what the hand was
    /// in reach of at the press, or what a fist came to while the grip was held ([`GripLatch`]).
    /// The grabbing subsystems act on it; the tables inject nothing for it.
    pub grabs: [Option<GrabVolume>; 2],
    /// The sight tuning capture chord was pressed this tick.
    pub(crate) sight_capture: bool,
    /// Each hand's weapon wheel inputs, by [`Hand::index`]: the weapon-select trackpad press with
    /// the quadrant it latched to, and the `weapon_wheel` action's value. The wheel
    /// ([`jc3vr_weapons::controllers::weapons::wheel`]) acts on them; the tables inject nothing for
    /// the `weapon_wheel` action.
    pub wheel: [WheelPress; 2],
    /// The grapple's button is held this tick, in a mode with a grapple: the hand is aiming it.
    pub grapple_held: bool,
    /// What the grapple's button asks of the lock this tick
    /// ([`jc3vr_grapple::grapple::physical::lock`]).
    pub(crate) grapple_lock: Option<LockButton>,
    /// The grapple's button fired the seat grapple this tick ([`jc3vr_grapple::grapple::seat`]).
    pub(crate) grapple_seat_fire: Option<SeatRequest>,
    /// The jump was pressed while the hand climb held the player, and who took it: the climb, from
    /// which the tables held it back from the game, to mantle if a hand grips a ledge's top and to
    /// push off the wall if none does; or the game, for which the hands let go
    /// ([`jc3vr_physical::controllers::physical_hands::climb::finish_tick`]).
    pub(crate) climb_jump: Option<ClimbPress>,
}

/// The hand climb's hold on the player this tick.
#[derive(Debug, Copy, Clone, PartialEq, Eq, Default)]
pub(crate) struct ClimbHold {
    /// Whether a hand holds the player on a climb
    /// ([`jc3vr_physical::controllers::physical_hands::climb::climbing`]).
    pub(crate) climbing: bool,
    /// Whether a fresh jump is the game's under it: the player stands, and the climb has no mantle
    /// for the press ([`jc3vr_physical::controllers::physical_hands::climb::jump_route`]).
    pub(crate) jump_is_games: bool,
}

/// The tables and their cross-tick state.
#[derive(Debug, Clone, Default)]
pub struct Bindings {
    system: SystemButton,
    /// What each hand's grip press is doing, by [`Hand::index`].
    grips: [GripLatch; 2],
    /// Whether the crouch flick has fired and waits for the stick to come back.
    crouch_flicked: bool,
    /// Each hand's menu press latches, by [`Hand::index`].
    menu: [MenuLatch; 2],
    /// Each hand's pad press latch, by [`Hand::index`].
    pads: [PadLatch; 2],
    /// The grapple button's gestures.
    grapple: GrappleButton,
    /// Trigger sources accepted into the current grapple episode, including inseparable routes.
    grapple_triggers: [bool; 2],
    /// Accepted action and hand participants in derived gesture episodes.
    grapple_routes: Vec<(ActionId, Hand)>,
    system_routes: Vec<(ActionId, Hand)>,
    /// The press timers of the current mode's timed actions ([`Input::Short`], [`Input::Long`], and
    /// [`Input::LongHeld`]), each hand's by [`Hand::index`].
    timers: Vec<(ActionId, [PressTimer; 2])>,
    bail_hold: BailHold,
    exit: ExitLatch,
    /// Whether the local player stands on a vehicle's roof this tick.
    on_roof: bool,
    /// Whether the roof jump latch was active on the last tick.
    roof_latched: bool,
    /// Each hand's jump input has read up on the roof, by [`Hand::index`].
    roof_armed: [bool; 2],
    /// The hand climb's hold on the player this tick.
    climb: ClimbHold,
    /// Each hand's jump the climb holds back from the game, by [`Hand::index`]: held, or not
    /// observed, while the climb held the player, until an observed reading has it up.
    climb_held: [bool; 2],
    /// Whether this climb has logged holding a moved stick back.
    climb_stick_logged: bool,
}

impl Bindings {
    pub const fn new() -> Self {
        Self {
            system: SystemButton { held: None },
            grips: [GripLatch::Open; 2],
            crouch_flicked: false,
            menu: [MenuLatch {
                confirm: None,
                back: None,
                stick: None,
                page_prev: None,
                page_next: None,
            }; 2],
            pads: [PadLatch { press: None }; 2],
            grapple: GrappleButton::new(),
            grapple_triggers: [false; 2],
            grapple_routes: Vec::new(),
            system_routes: Vec::new(),
            timers: Vec::new(),
            bail_hold: BailHold::new(),
            exit: ExitLatch::new(),
            on_roof: false,
            roof_latched: false,
            roof_armed: [true; 2],
            climb: ClimbHold {
                climbing: false,
                jump_is_games: false,
            },
            climb_held: [false; 2],
            climb_stick_logged: false,
        }
    }

    /// Set the hand climb's hold on the player this tick. The bindings tick calls it before
    /// [`Self::step`], so the tables hold the jump and the move stick back under it.
    pub(crate) fn set_climbing(&mut self, climb: ClimbHold) {
        if climb.climbing != self.climb.climbing {
            if climb.climbing {
                tracing::info!(
                    target: "controllers",
                    "bindings: the hand climb holds the player; the jump goes to the climb and the move stick is held back"
                );
            } else {
                tracing::info!(
                    target: "controllers",
                    "bindings: the hand climb let go; the move stick and a fresh jump reach the game"
                );
            }
            self.climb_stick_logged = false;
        }
        self.climb = climb;
    }

    /// Update the climb's hold on the jump for this tick's intents, and return who took a jump
    /// pressed under the climb. While the hand climb holds the player, every jump is held back from
    /// the game and a press goes to the climb, which mantles with a ledge's top in hand and pushes
    /// off the wall without one. A hand whose jump was held, or not observed, on the climb's last
    /// tick stays held back until an observed reading has it up, so a press on the wall never jumps
    /// or opens the parachute once the climb lets go, the push falls, or the mantle lands. Only a
    /// fresh press while the climb has nothing for it ([`ClimbHold::jump_is_games`]) is left to the
    /// game.
    fn step_climb(&mut self, intents: &Intents) -> Option<ClimbPress> {
        let jump = OnFootAction::Jump.id();
        let mut pressed = None;
        for hand in Hand::BOTH {
            let i = hand.index();
            let intent = intents.hand(jump, hand);
            let button = intent.button;
            if self.climb.climbing {
                let games = self.climb.jump_is_games && intent.observed && !self.climb_held[i];
                self.climb_held[i] = !games && (button.held() || !intent.observed);
                if button.pressed {
                    if games {
                        pressed = Some(ClimbPress::Game);
                        tracing::info!(
                            target: "controllers",
                            hand = ?hand,
                            "bindings: a jump pressed standing with a hand on the world goes to the game"
                        );
                    } else {
                        pressed = Some(ClimbPress::Climb);
                        tracing::info!(
                            target: "controllers",
                            hand = ?hand,
                            "bindings: a jump pressed under the hand climb goes to the climb"
                        );
                    }
                }
            } else if self.climb_held[i] && intent.observed && !button.held() {
                self.climb_held[i] = false;
                tracing::info!(
                    target: "controllers",
                    hand = ?hand,
                    "bindings: the jump the climb held back was released"
                );
            }
        }
        if self.climb.climbing
            && !self.climb_stick_logged
            && intents.vector(OnFootAction::Move.id()) != Vec2::ZERO
        {
            self.climb_stick_logged = true;
            tracing::info!(
                target: "controllers",
                "bindings: the move stick is held back from the game under the hand climb"
            );
        }
        pressed
    }

    /// Set whether the local player stands on a vehicle's roof this tick. The bindings tick calls
    /// it before [`Self::step`], so the jump latch sees the roof before it evaluates the tables.
    pub(crate) fn set_on_roof(&mut self, on_roof: bool) {
        self.on_roof = on_roof;
    }

    /// Update the roof jump latch for this tick's intents: the jump is disarmed on stepping onto a
    /// roof, and each hand's input arms once an observed, unmasked reading has it up there, so a
    /// press begun in the seat or during the climb to the roof cannot jump on arrival.
    fn step_roof(&mut self, intents: &Intents) {
        if !self.on_roof {
            if self.roof_latched {
                self.roof_latched = false;
                tracing::info!(
                    target: "controllers",
                    "bindings: off the vehicle's roof, the jump is armed"
                );
            }
            self.roof_armed = [true; 2];
            return;
        }
        if !self.roof_latched {
            self.roof_latched = true;
            self.roof_armed = [false; 2];
            tracing::info!(
                target: "controllers",
                "bindings: standing on a vehicle's roof; the jump waits for its button to be released"
            );
        }
        let jump = OnFootAction::Jump.id();
        for hand in Hand::BOTH {
            let i = hand.index();
            let intent = intents.hand(jump, hand);
            if !intent.observed {
                continue;
            }
            let button = intent.button;
            if !button.held() {
                if !self.roof_armed[i] {
                    self.roof_armed[i] = true;
                    tracing::info!(
                        target: "controllers",
                        hand = ?hand,
                        "bindings: the roof jump is armed after its button was released"
                    );
                }
            } else if button.pressed && !self.roof_armed[i] {
                tracing::info!(
                    target: "controllers",
                    hand = ?hand,
                    "bindings: refused the roof jump press that began before its button was released on the roof"
                );
            }
        }
    }

    /// What each hand's grip press is doing, by [`Hand::index`].
    pub(crate) fn grip_latches(&self) -> [GripLatch; 2] {
        self.grips
    }

    /// A committed suit deployment consumes the grapple episode until its button is neutral.
    pub(crate) fn spend_grapple(&mut self) {
        self.grapple.spend();
    }

    /// Whether the current grapple button episode can still drive a physical pull.
    pub(crate) fn physical_grapple_held(&self, held: bool) -> bool {
        self.grapple.physical_button_held(held)
    }

    /// Whether the long press of `seat`'s exit action, on either hand, had reached `long_press_s`
    /// by the last step: the press the bail's choice is latched for
    /// ([`crate::controllers::bindings::bail`]).
    pub(crate) fn exit_press_long(&self, seat: VehicleSeat, long_press_s: f32) -> bool {
        let exit = exit_action(seat.class);
        self.timers
            .iter()
            .filter(|(id, _)| *id == exit)
            .flat_map(|(_, timers)| timers)
            .any(|timer| timer.long(long_press_s))
    }

    /// The snatch's target came into `hand`, whose grip was closed on nothing: from now on its grip
    /// holds the target by `volume`, as the grapple hand's grip holds a snatched target, so the
    /// closed hand takes nothing more it comes to.
    pub(crate) fn hold_catch(&mut self, hand: Hand, volume: GrabVolume) {
        let grip = &mut self.grips[hand.index()];
        if matches!(grip, GripLatch::Fist { .. }) {
            *grip = GripLatch::Grab(volume);
        }
    }

    /// End a grapple press a traversal spent once the button reads up, in any mode.
    pub(crate) fn observe_grapple_neutral(&mut self, button: ButtonControl, readable: bool) {
        self.grapple.observe_spent_neutral(button, readable);
    }

    /// Claim the snatch's B episode before ordinary grapple evaluation.
    pub(crate) fn claim_snatch(
        &mut self,
        button: ButtonControl,
        eligible: bool,
        usable: bool,
        all_sources_neutral: bool,
    ) -> bool {
        self.grapple
            .observe_snatch_neutral(button, usable && all_sources_neutral);
        self.grapple.claim_snatch(button, eligible && usable)
    }

    /// Reset the tables while retaining ownership of a consumed snatch press.
    pub(crate) fn reset_preserving_snatch(&mut self) {
        let mut grapple = self.grapple;
        grapple.cancel();
        *self = Self::new();
        self.grapple = grapple;
    }

    pub(crate) fn grapple_gate_open(mode: Mode, controls: &Controls) -> bool {
        !matches!(mode, Mode::OnFoot(_)) || !SightChord::of(controls).dominant_grip
    }

    pub(crate) fn semantic_masks(&self, mode: Mode, controls: &Controls) -> Vec<Mask> {
        let mut masks = context_masks(mode, &TableCtx::of(controls), controls.dominant);
        for hand in Hand::BOTH {
            let i = hand.index();
            // A grip press latched to a grab belongs to the grab for the whole press.
            if self.grips[i].grabbing() {
                masks.push(Mask {
                    hand,
                    scope: MaskScope::Input(Physical::Grip),
                    exempt: None,
                });
            }
            if controls.masked_hands[i] {
                masks.push(Mask {
                    hand,
                    scope: MaskScope::Hand,
                    exempt: None,
                });
            }
            for physical in MASKABLE {
                if controls.masked_inputs[i].contains(physical) {
                    masks.push(Mask {
                        hand,
                        scope: MaskScope::Input(physical),
                        exempt: None,
                    });
                }
            }
        }
        masks
    }

    pub(crate) fn effective_masks(
        &self,
        mode: Mode,
        controls: &Controls,
        input: &SemanticInput,
    ) -> Vec<Mask> {
        let mut masks = self.semantic_masks(mode, controls);
        if mode == Mode::Ui
            && let Some(hand) = controls.pointer_hand
        {
            let select = MenuAction::PointerSelect.id();
            masks.retain(|mask| mask.exempt != Some(select));
            if let Some(action) = input.get(select) {
                for physical in MASKABLE {
                    if action.bound[hand.index()].contains(physical) {
                        masks.push(Mask {
                            hand,
                            scope: MaskScope::Input(physical),
                            exempt: Some(select),
                        });
                    }
                }
            }
        }
        masks
    }

    /// Read the current grapple gesture permissions without advancing the tables.
    pub(crate) fn grapple_permissions(&self, context: GrappleContext) -> GrapplePermissions {
        self.grapple.current_permissions(context)
    }

    /// Cancel only a grapple episode attributable to a trigger whose ownership or usability
    /// changed.
    pub(crate) fn cancel_trigger_gestures(&mut self, changed: [bool; 2]) {
        if Hand::BOTH
            .into_iter()
            .any(|hand| changed[hand.index()] && self.grapple_triggers[hand.index()])
        {
            self.grapple.cancel();
            self.grapple_triggers = [false; 2];
            self.grapple_routes.clear();
        }
    }

    /// Invalidate derived episodes before unavailable delivery can appear to release a button.
    pub(crate) fn cancel_routed_gestures(&mut self, tick: &Tick) {
        if self
            .grapple_routes
            .iter()
            .any(|&(id, hand)| tick.cancelled(id, hand))
        {
            self.grapple.cancel();
            self.grapple_triggers = [false; 2];
            self.grapple_routes.clear();
        }
        if self
            .system_routes
            .iter()
            .any(|&(id, hand)| tick.cancelled(id, hand))
        {
            self.system = SystemButton::default();
            self.system_routes.clear();
        }
    }

    /// Evaluate the tables for `mode`: `controls` are the tick's raw controls, which the gestures,
    /// grabs, and chords read, and `input` its semantic actions, which the tables read. `dt` is the
    /// tick's length in real seconds: it times the player's grips and long presses.
    pub fn step(
        &mut self,
        mode: Mode,
        controls: &Controls,
        input: &SemanticInput,
        dt: f32,
    ) -> Step {
        let chord = match mode {
            Mode::OnFoot(_) => SightChord::of(controls),
            _ => SightChord::default(),
        };
        let off_hand = controls.dominant.other();
        let grabs = Hand::BOTH.map(|hand| {
            let volume = controls.hand(hand).grab_volume;
            // The chord's off-hand grip press is part of the chord, not a grab: it must not let go
            // of a foregrip the off-hand holds.
            let volume = volume.filter(|v| {
                !(chord.dominant_grip && hand == off_hand && *v == GrabVolume::Foregrip)
            });
            // A grip held for the snatch's catch closes on nothing but the snatch's own line.
            let reserved = controls.hand(hand).catch_reserved;
            self.grips[hand.index()].step(LatchTick {
                grip: controls.hand(hand).grip,
                closed: controls.hand(hand).hold.held(),
                target: volume.filter(|v| !reserved || *v == GrabVolume::GrappleLine),
                bound: !reserved && grip_bound(input, hand),
                slow: controls.hand(hand).grab_slow,
                holds_gun: controls.hand(hand).holds_gun,
                holds_line: hand == off_hand && (controls.grapple.line || controls.grapple.reeling),
                hold_rushes: controls.hand(hand).hold_rushes,
                dt,
            })
        });
        let mut ctx = TableCtx::of(controls);
        let masks = self.effective_masks(mode, controls, input);
        let intents = Intents::build(
            input,
            &masks,
            Gestures {
                yank: controls.yank,
            },
            off_hand,
        );
        self.step_roof(&intents);
        let climb_jump = self.step_climb(&intents);
        for hand in Hand::BOTH {
            let i = hand.index();
            menu::step(&mut self.menu[i], &intents, hand, menu_stick_push());
            menu::step_pad(&mut self.pads[i], &intents, hand);
        }
        let (immediate_exit, exit_click) = if let Mode::Vehicle(seat) = mode {
            let button = [exit_action(seat.class), stunt_action(seat.class)]
                .into_iter()
                .map(|id| intents.button(id))
                .fold(ButtonControl::default(), merge_buttons);
            // The mech's tap is MECH_JUMP, whose feasibility the vehicle stunt act does not test.
            let available = controls
                .stunt_available
                .filter(|_| seat.class != VehicleClass::Mech);
            self.exit.step(button, available)
        } else {
            self.exit = ExitLatch::new();
            (false, false)
        };
        let mut timed = self.step_timers(mode, &ctx, &intents, dt, long_press_s());
        if immediate_exit {
            for latch in &mut timed {
                for (_, press) in latch.presses.iter_mut().flatten() {
                    *press = Default::default();
                }
            }
        }
        let bail_active = if immediate_exit {
            self.bail_hold = BailHold::new();
            false
        } else {
            self.bail_hold.step(mode, ctx.bail, &timed, dt)
        };
        if bail_active {
            ctx.bail = true;
            if let Mode::Vehicle(seat) = mode {
                let exit = exit_action(seat.class);
                for latch in &mut timed {
                    for (id, press) in latch.presses.iter_mut().flatten() {
                        if *id == exit {
                            press.short = false;
                            press.long_held = true;
                        }
                    }
                }
            }
        }
        if ctx.bail && !bail_active {
            for latch in &mut timed {
                for (_, press) in latch.presses.iter_mut().flatten() {
                    press.long_held = false;
                }
            }
        }
        let latches = Latches {
            chord_grip: chord.dominant_grip,
            chord_armed: chord.armed,
            ragdolling: controls.ragdolling,
            armed: controls.armed,
            timed,
            menu: self.menu,
            pads: self.pads,
            roof_armed: self.roof_armed,
            climb: self.climb,
            climb_held: self.climb_held,
        };
        let map = match mode {
            Mode::Ui => MapKind::Ui,
            _ => MapKind::Player,
        };
        let mut out = EvalSink::new(&intents, latches, controls.move_rotation, map);
        declare(&mut out, mode, &ctx);
        if exit_click {
            out.desired
                .extend(PAD_Y_VEHICLE.iter().map(|&action| Desired {
                    target: Target {
                        map: MapKind::Player,
                        action,
                    },
                    want: Want::Click,
                }));
        }
        let mut grapple_held = false;
        let mut grapple_lock = None;
        let mut grapple_seat_fire = None;
        if let Some((inputs, actions)) = grapple_press(mode) {
            let button = inputs
                .iter()
                .map(|&a| intents.button(a))
                .fold(ButtonControl::default(), merge_buttons);
            grapple_held = self.grapple.physical_button_held(button.down);
            if !self.grapple.pending() {
                self.grapple_triggers = [false; 2];
                self.grapple_routes.clear();
            }
            for hand in Hand::BOTH {
                for &id in inputs {
                    if intents.hand(id, hand).button.held()
                        && let Some(action) = input.get(id)
                    {
                        if !self.grapple_routes.contains(&(id, hand)) {
                            self.grapple_routes.push((id, hand));
                        }
                        let bound = action.bound[hand.index()];
                        self.grapple_triggers[hand.index()] |= bound.contains(Physical::Trigger)
                            || bound == bound.with_unknown()
                            || bound == PhysicalSet::EMPTY;
                    }
                }
            }
            let grapple = self.grapple.apply(
                GrappleTick {
                    button,
                    context: controls.grapple,
                    yank: controls.yank,
                    lock_yank: controls.lock_yank,
                    retarget: controls.grapple_retarget,
                    tether_swing: controls.tether_swing,
                    dt,
                },
                actions,
                &mut out.desired,
            );
            grapple_lock = grapple.lock;
            grapple_seat_fire = grapple.seat_fire;
            if !self.grapple.pending() {
                self.grapple_triggers = [false; 2];
                self.grapple_routes.clear();
            }
        }
        let body_turn = body_turn_action(mode).map_or(0.0, |a| intents.raw(a));
        if self.system.held.is_none() {
            self.system_routes.clear();
        }
        let pause = GlobalAction::Pause.id();
        for hand in Hand::BOTH {
            if intents.hand(pause, hand).button.held()
                && !self.system_routes.contains(&(pause, hand))
            {
                self.system_routes.push((pause, hand));
            }
        }
        self.system
            .step(&mut out.desired, intents.button(pause), dt, long_press_s());
        if self.system.held.is_none() {
            self.system_routes.clear();
        }
        if intents.button(GlobalAction::OpenCommlink.id()).pressed {
            toggle(&mut out.desired, Action::GUI_PDA);
        }
        if mode != Mode::Ui {
            skip_cutscene(
                &mut out.desired,
                intents.button(GlobalAction::SkipCutscene.id()),
            );
        }
        let crouch_toggle = matches!(mode, Mode::OnFoot(_))
            && flick_down(
                &mut self.crouch_flicked,
                intents.raw(OnFootAction::CrouchFlick.id()),
                crouch_flick(),
            );
        let select = OnFootAction::WeaponSelectPress.id();
        let wheel = Hand::BOTH.map(|hand| WheelPress {
            pad: intents.hand(select, hand).button,
            zone: self.pads[hand.index()].zone(select),
            stick: intents.hand(OnFootAction::WeaponWheel.id(), hand).value,
        });
        Step {
            desired: out.desired,
            body_turn,
            crouch_toggle,
            grabs,
            sight_capture: chord.capture,
            wheel,
            grapple_held,
            grapple_lock,
            grapple_seat_fire,
            climb_jump,
        }
    }
}

impl Bindings {
    /// Advance the press timers of the actions `mode`'s table reads by press length, dropping the
    /// timers of actions it no longer reads, and return each hand's presses this tick.
    fn step_timers(
        &mut self,
        mode: Mode,
        ctx: &TableCtx,
        intents: &Intents,
        dt: f32,
        long_press_s: f32,
    ) -> [TimedLatch; 2] {
        let mut collect = TimedInputs(Vec::new());
        declare(&mut collect, mode, ctx);
        let actions = collect.0;
        self.timers.retain(|(id, _)| actions.contains(id));
        let mut latches = [TimedLatch::default(); 2];
        for (slot, &id) in actions.iter().take(MAX_TIMED).enumerate() {
            let timers = match self.timers.iter_mut().find(|(t, _)| *t == id) {
                Some((_, timers)) => timers,
                None => {
                    self.timers.push((id, [PressTimer::default(); 2]));
                    &mut self.timers.last_mut().expect("just pushed").1
                }
            };
            for hand in Hand::BOTH {
                let press =
                    timers[hand.index()].step(intents.hand(id, hand).button, dt, long_press_s);
                latches[hand.index()].presses[slot] = Some((id, press));
            }
        }
        latches
    }
}

#[derive(Debug, Clone, Default)]
struct BailHold {
    active: Option<(VehicleSeat, f32)>,
    spent: bool,
}

impl BailHold {
    const fn new() -> Self {
        Self {
            active: None,
            spent: false,
        }
    }

    fn step(&mut self, mode: Mode, bail: bool, timed: &[TimedLatch; 2], dt: f32) -> bool {
        let Mode::Vehicle(seat) = mode else {
            *self = Self::new();
            return false;
        };
        if self.active.is_some_and(|(previous, _)| previous != seat) {
            *self = Self::new();
        }
        let exit = exit_action(seat.class);
        let held = timed.iter().any(|latch| latch.of(exit).long_held);
        let started = timed.iter().any(|latch| latch.of(exit).long);
        if !held && self.active.is_none() {
            self.spent = false;
        }
        let beginning = self.active.is_none() && !self.spent && bail && started;
        if beginning {
            self.active = Some((seat, 0.0));
        }
        let Some((_, elapsed)) = self.active.as_mut() else {
            return false;
        };
        let dt = if dt.is_finite() { dt.max(0.0) } else { 0.0 };
        if !beginning {
            *elapsed += dt;
        }
        let tuning = &GAMEPLAY.get().bindings.bail;
        if *elapsed >= tuning.hold_max_s || (!held && *elapsed >= tuning.hold_min_s) {
            self.active = None;
            self.spent = held;
            return false;
        }
        true
    }
}

/// Collects the actions a table reads by press length.
struct TimedInputs(Vec<ActionId>);

impl Sink for TimedInputs {
    fn hold(&mut self, presses: &[Press], _: &[Action]) {
        for press in presses {
            if let Input::Short(id) | Input::Long(id) | Input::LongHeld(id) = press.input
                && !self.0.contains(&id)
            {
                self.0.push(id);
            }
        }
    }
    fn click(&mut self, press: Press, action: Action) {
        self.hold(&[press], &[action]);
    }
    fn analog(&mut self, _: Axis, _: Action) {}
    fn axis(&mut self, _: Axis, _: Action, _: Action) {}
}

/// The masks the table context implies in `mode`: with a pistol in the off-hand, its trigger
/// belongs to the pistol's fire action; in a menu, the native UI pointer's trigger belongs to the
/// pointer.
pub(crate) fn context_masks(mode: Mode, ctx: &TableCtx, dominant: Hand) -> Vec<Mask> {
    let mut masks = Vec::new();
    let set = SemanticSet::of(mode.action_set());
    if ctx.dual_wield
        && triggers_fire_hand_weapons(mode)
        && let Some(pistol) = fire_off_hand_pistol(set)
    {
        masks.push(Mask {
            hand: dominant.other(),
            scope: MaskScope::Input(Physical::Trigger),
            exempt: Some(pistol),
        });
    }
    if mode == Mode::Ui
        && let Some(hand) = ctx.pointer_hand
    {
        masks.push(Mask {
            hand,
            scope: MaskScope::Input(Physical::Trigger),
            exempt: Some(MenuAction::PointerSelect.id()),
        });
    }
    masks
}

/// Whether the hands' triggers fire the hand weapons in `mode`: everywhere but the wingsuit, a
/// driver's seat, and the menus.
pub(crate) const fn triggers_fire_hand_weapons(mode: Mode) -> bool {
    match mode {
        Mode::OnFoot(_) => true,
        Mode::Airborne(variant) => !matches!(variant, AirborneVariant::Wingsuit),
        Mode::Vehicle(seat) => !seat.driver,
        Mode::Ui => false,
    }
}

/// The off-hand pistol's fire action of `set`, for the sets whose hands fire pistols.
const fn fire_off_hand_pistol(set: SemanticSet) -> Option<ActionId> {
    match set {
        SemanticSet::OnFoot => Some(OnFootAction::FireOffHandPistol.id()),
        SemanticSet::LandVehicle => Some(LandVehicleAction::FireOffHandPistol.id()),
        SemanticSet::Helicopter => Some(HelicopterAction::FireOffHandPistol.id()),
        SemanticSet::Plane => Some(PlaneAction::FireOffHandPistol.id()),
        SemanticSet::Global | SemanticSet::Wingsuit | SemanticSet::Menu => None,
    }
}

/// The inputs a mechanism outside the tables may claim ([`Controls::masked_inputs`]).
const MASKABLE: [Physical; 8] = [
    Physical::Trigger,
    Physical::Grip,
    Physical::Thumbstick,
    Physical::ThumbstickClick,
    Physical::Trackpad,
    Physical::LowerFace,
    Physical::UpperFace,
    Physical::System,
];

/// Two presses of one gesture as one: held while either is, with either's edges.
pub(crate) fn merge_buttons(a: ButtonControl, b: ButtonControl) -> ButtonControl {
    ButtonControl {
        down: a.down || b.down,
        pressed: a.pressed || b.pressed,
        released: a.released || b.released,
    }
}

/// The action whose value turns the body in `mode`, or `None` in the modes whose tables use the
/// turn input themselves.
pub(crate) const fn body_turn_action(mode: Mode) -> Option<ActionId> {
    match mode {
        Mode::OnFoot(_) | Mode::Airborne(AirborneVariant::Falling | AirborneVariant::Parachute) => {
            Some(OnFootAction::Turn.id())
        }
        Mode::Airborne(AirborneVariant::Wingsuit) => Some(WingsuitAction::Turn.id()),
        Mode::Vehicle(seat) => match seat.class {
            VehicleClass::Helicopter | VehicleClass::Plane => None,
            VehicleClass::Car
            | VehicleClass::Motorcycle
            | VehicleClass::Sea
            | VehicleClass::Mech
            | VehicleClass::Unknown => Some(LandVehicleAction::Turn.id()),
        },
        Mode::Ui => None,
    }
}

/// Whether a game action of the tick's sets reads `hand`'s grip: a press there with nothing in
/// reach drives that action rather than closing the hand into a fist.
fn grip_bound(input: &SemanticInput, hand: Hand) -> bool {
    [&input.global, &input.mode]
        .into_iter()
        .flat_map(|set| &set.actions)
        .any(|action| action.bound[hand.index()].contains(Physical::Grip))
}

/// A downward flick of a stick axis `y` (+Y forward) past `threshold`: fires once, then re-arms
/// once the stick is back above half the threshold.
fn flick_down(fired: &mut bool, y: f32, threshold: f32) -> bool {
    let threshold = threshold.clamp(0.05, 1.0);
    if !y.is_finite() {
        return false;
    }
    if *fired {
        if y > -threshold * 0.5 {
            *fired = false;
        }
        false
    } else if y <= -threshold {
        *fired = true;
        true
    } else {
        false
    }
}

/// The sight tuning capture chord on foot: both grips held and the dominant A pressed, armed only
/// while [`Controls::sight_chord`] is set.
#[derive(Debug, Copy, Clone, PartialEq, Eq, Default)]
struct SightChord {
    /// The dominant grip is held with the chord armed: the off-hand's grapple is withheld.
    dominant_grip: bool,
    /// Both grips are held with the chord armed: the dominant A's jump is withheld.
    armed: bool,
    /// The dominant A was pressed with both grips held.
    capture: bool,
}

impl SightChord {
    fn of(c: &Controls) -> Self {
        if !c.sight_chord {
            return Self::default();
        }
        let (dom, off) = (c.dom(), c.off());
        let dominant_grip = dom.grip.held();
        let armed = dominant_grip && off.grip.held();
        Self {
            dominant_grip,
            armed,
            capture: armed && dom.a.pressed,
        }
    }
}

/// The pause action: a press shorter than the long-press time clicks pause on release; holding it
/// that long clicks the commlink at once, and the release then does nothing. Both clicks go to the
/// player map through its blockers, which is where the game reads the toggles while a menu is up,
/// and to the UI map, which the open screen reads.
#[derive(Debug, Clone, Default)]
struct SystemButton {
    /// How long the current press has been held, and whether it already fired the long press.
    held: Option<(f32, bool)>,
}

impl SystemButton {
    fn step(&mut self, out: &mut Vec<Desired>, button: ButtonControl, dt: f32, long_press_s: f32) {
        let dt = if dt.is_finite() { dt.max(0.0) } else { 0.0 };
        if button.held() {
            let (seconds, fired) = match self.held {
                Some((seconds, fired)) => (seconds + dt, fired),
                None => (0.0, false),
            };
            let long = !fired && seconds >= long_press_s;
            if long {
                toggle(out, Action::GUI_PAUSE);
            }
            self.held = Some((seconds, fired || long));
        } else if let Some((_, fired)) = self.held.take()
            && !fired
        {
            toggle(out, Action::GUI_PDA);
        }
    }
}

/// The cutscene skip: held while the action is. A cutscene reads its skip from the UI action map
/// whenever no game screen takes input, so it goes there, from every mode outside the menus.
fn skip_cutscene(out: &mut Vec<Desired>, button: ButtonControl) {
    if button.held() {
        out.push(Desired {
            target: Target {
                map: MapKind::Ui,
                action: Action::SKIP_CUTSCENE,
            },
            want: Want::Hold(1.0),
        });
    }
}

fn toggle(out: &mut Vec<Desired>, action: Action) {
    for map in [MapKind::PlayerThroughBlockers, MapKind::Ui] {
        out.push(Desired {
            target: Target { map, action },
            want: Want::Click,
        });
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod grapple_permission_tests {
    use super::*;

    #[test]
    fn grapple_permissions_forward_the_current_phase_without_advancing() {
        let mut bindings = Bindings::new();
        let context = GrappleContext {
            tethers: true,
            line: false,
            aim_target: false,
            reeling: false,
            seated: false,
        };
        for button in [
            ButtonControl {
                down: true,
                pressed: true,
                released: false,
            },
            ButtonControl {
                down: false,
                pressed: false,
                released: true,
            },
        ] {
            bindings.grapple.step(GrappleTick {
                button,
                context,
                yank: false,
                lock_yank: false,
                retarget: false,
                tether_swing: false,
                dt: 0.0,
            });
        }
        let before = bindings.grapple;
        let expected = GrapplePermissions {
            release: true,
            tighten: true,
            lock: false,
        };
        assert_eq!(bindings.grapple_permissions(context), expected);
        assert_eq!(bindings.grapple_permissions(context), expected);
        assert_eq!(bindings.grapple, before);
    }
}
