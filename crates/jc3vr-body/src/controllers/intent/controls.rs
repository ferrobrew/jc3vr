//! The controller frame and its edges, reduced to the logical controls the binding tables read:
//! per-hand buttons with their edges, deadzoned sticks and triggers, what each hand's grip would
//! take, and whether a hand that closed on a hold is still closed ([`ClosedHand`]). Pure.

use body_rig::math::axis::{past_deadzone, radial_past_deadzone};
use glam::Vec2;
use jc3vr_input::frame::{Button, ControllerFrame, Edges, Hand, HandFrame};
use jc3vr_view::vr::input::{
    layout::{Input, Vec2Input, provides},
    semantic::bound::PhysicalSet,
};

use crate::controllers::{
    grab::GrabVolume,
    intent::config::{BindingsConfig, trigger_deadzone},
};

/// One digital input over the tick.
#[derive(Debug, Copy, Clone, PartialEq, Eq, Default)]
pub struct ButtonControl {
    /// Down at the latest frame.
    pub down: bool,
    /// Pressed at some frame since the last tick.
    pub pressed: bool,
    /// Released at some frame since the last tick.
    pub released: bool,
}

impl ButtonControl {
    /// Whether the button counts as held this tick. A press and release between two ticks still
    /// holds for one tick, so that a quick tap reaches the game.
    pub const fn held(self) -> bool {
        self.down || self.pressed
    }

    fn of(hand: &HandFrame, edges: &Edges, which: Hand, button: Button) -> Self {
        Self {
            down: hand.buttons.contains(button),
            pressed: edges.pressed(which, button),
            released: edges.released(which, button),
        }
    }
}

/// One controller's logical controls.
#[derive(Debug, Copy, Clone, PartialEq, Default)]
pub struct HandControls {
    /// The trigger's pull past the trigger deadzone, rescaled to `0..=1`.
    pub trigger: f32,
    /// The trigger pulled past the press threshold (with hysteresis).
    pub trigger_press: ButtonControl,
    /// The grip squeezed past the press threshold (with hysteresis).
    pub grip: ButtonControl,
    /// The grip as a hold reads it: down from a press for as long as the hand stays closed
    /// ([`ClosedHand`]). Every hold that ends when the grip is let go ends when this is up.
    pub hold: ButtonControl,
    /// The lower face button (A; X on the left Touch controller).
    pub a: ButtonControl,
    /// The upper face button (B; Y on the left Touch controller).
    pub b: ButtonControl,
    pub stick_click: ButtonControl,
    /// The system (or menu) button.
    pub system: ButtonControl,
    /// The trackpad pressed on its left half.
    pub trackpad_left: ButtonControl,
    /// The trackpad pressed on its right half.
    pub trackpad_right: ButtonControl,
    /// The thumbstick past the radial deadzone, rescaled, +Y forward.
    pub stick: Vec2,
    /// The thumbstick as reported, for consumers with their own deadzone (the body turn).
    pub stick_raw: Vec2,
    /// The thumb's position on the trackpad, each axis `-1..=1`, zero on a controller without one.
    pub trackpad: Vec2,
    /// What the hand would take with its grip (the bindings' `grab`).
    pub grab_volume: Option<GrabVolume>,
    /// Whether the hand moves slowly enough for a closed fist to take what it comes to
    /// ([`crate::controllers::grab::latch`]).
    pub grab_slow: bool,
    /// Whether what the hand could climb rushes past it on the grapple's line, so that only a hand that
    /// has just closed catches it ([`crate::controllers::grab::latch`]).
    pub hold_rushes: bool,
    /// Whether the hand holds a gun, which its closed fist then keeps rather than taking anything
    /// else ([`crate::controllers::grab::latch`]).
    pub holds_gun: bool,
    /// Whether the snatch holds the hand's grip for its catch while its line is out (the snatch's
    /// `reserved_hands`): a press closes the hand on nothing, and it takes nothing and drives no
    /// game action.
    pub catch_reserved: bool,
}

/// Both controllers' logical controls, and the layout's handedness.
#[derive(Debug, Copy, Clone, PartialEq, Default)]
pub struct Controls {
    /// Indexed by [`Hand::index`].
    pub hands: [HandControls; 2],
    /// The hand in the layout's "right" role: the guns, the fire trigger, and the body turn. The
    /// other hand takes the "left" role: the grapple, the move stick, and the tethers.
    pub dominant: Hand,
    /// The angle (radians, counter-clockwise from above) to rotate the move stick by on foot, so
    /// that its forward is the configured locomotion reference rather than the head.
    pub move_rotation: f32,
    /// Whether the move stick's click cycles to the next weapon on foot: the fallback for drawing
    /// weapons, on whenever the holsters are off.
    pub weapon_cycle: bool,
    /// Whether a gun is in the off-hand, in a mode whose triggers fire the hand weapons. The
    /// off-hand's trigger fires it, and where it would retract the tethers the off-hand's stick
    /// click does instead.
    pub dual_wield: bool,
    /// Whether the yank gesture fired this tick: a sharp pull of the grapple hand.
    pub yank: bool,
    /// Whether the physical grapple's yank fired this tick while the lock held the line.
    pub lock_yank: bool,
    /// Whether the grapple's aim is on a valid target away from the locked line's hook, so a tap
    /// that resumes the reel fires the hook again at it.
    pub grapple_retarget: bool,
    /// Whether a tether's first end, still on the wrist, can stiffen into a swing: the character is
    /// in the air off a jump or a fall holding the grapple button on it.
    pub tether_swing: bool,
    /// What the grapple button's gestures need to know of the game.
    pub grapple: GrappleContext,
    /// Whether the sight tuning capture chord is armed: the tuning tool is on and its marker is
    /// placed.
    pub sight_chord: bool,
    /// Whether the character is a ragdoll, where the gamepad's held B keeps it one.
    pub ragdolling: bool,
    /// The hand whose trigger belongs to the native UI pointer.
    pub pointer_hand: Option<Hand>,
    /// Whether a controller has a trackpad, so the menus page with the trackpads rather than the
    /// grips.
    pub trackpad_paging: bool,
    /// Each hand masked whole from the semantic actions by input recovery, by [`Hand::index`].
    pub masked_hands: [bool; 2],
    /// The inputs of each hand claimed by mechanisms outside the tables (the debug panel chord),
    /// masked from the semantic actions, by [`Hand::index`].
    pub masked_inputs: [PhysicalSet; 2],
    /// Each hand holds a gun (any part of one), by [`Hand::index`]. In a vehicle the hand's
    /// vehicle weapon action fires the gun rather than the vehicle's weapon.
    pub armed: [bool; 2],
    /// Whether a long press of the vehicle exit bails out by parachute rather than exiting: the
    /// choice latched for the press (the bindings' `bail`).
    pub bail: bool,
    /// Whether the current seated body state can take the stunt act; unknown retains the hold exit.
    pub stunt_available: Option<bool>,
}

/// What the grapple button's gestures (the grapple crate's `controllers::grapple_button`) need to
/// know of the game.
#[derive(Debug, Copy, Clone, PartialEq, Eq, Default)]
pub struct GrappleContext {
    /// Dual tethers are attached.
    pub tethers: bool,
    /// The grapple holds a line of its own to something, not carrying the character.
    pub line: bool,
    /// The game holds a grapple target in range under the grapple's aim.
    pub aim_target: bool,
    /// The hook reels in along a line to a target the lock can hold, from the reel's wind-up on:
    /// the button is the lock's. Were the wind-up's presses the game's, a press held into the reel
    /// would be the game's dual tether hold, whose release replaces the reel's line.
    pub reeling: bool,
    /// The seat grapple stands in for the game's
    /// ([`stands_in`](crate::controllers::facts::seat::stands_in)): the button's fire is the seat
    /// grapple's.
    pub seated: bool,
}

impl Controls {
    /// Derive the controls from a published frame, the edges since the last tick, and what each
    /// hand's grip would take.
    pub fn from_frame(
        frame: &ControllerFrame,
        edges: &Edges,
        config: &BindingsConfig,
        dominant: Hand,
        move_rotation: f32,
        grab_volumes: [Option<GrabVolume>; 2],
    ) -> Self {
        let hands = Hand::BOTH.map(|which| {
            let hand = frame.hand(which);
            let button = |b| ButtonControl::of(hand, edges, which, b);
            HandControls {
                trigger: scalar_deadzone(hand.inputs.trigger, trigger_deadzone()),
                trigger_press: button(Button::TriggerPress),
                grip: button(Button::SqueezePress),
                hold: button(Button::SqueezePress),
                a: button(Button::AClick),
                b: button(Button::BClick),
                stick_click: button(Button::ThumbstickClick),
                system: button(Button::SystemClick),
                trackpad_left: button(Button::TrackpadPressLeft),
                trackpad_right: button(Button::TrackpadPressRight),
                stick: radial_deadzone(hand.inputs.thumbstick, config.move_deadzone),
                stick_raw: hand.inputs.thumbstick,
                trackpad: hand.inputs.trackpad,
                grab_volume: grab_volumes[which.index()],
                grab_slow: false,
                hold_rushes: false,
                holds_gun: false,
                catch_reserved: false,
            }
        });
        Self {
            hands,
            dominant,
            move_rotation,
            weapon_cycle: false,
            dual_wield: false,
            yank: false,
            lock_yank: false,
            grapple_retarget: false,
            tether_swing: false,
            grapple: GrappleContext::default(),
            sight_chord: false,
            ragdolling: false,
            pointer_hand: None,
            masked_hands: [false; 2],
            masked_inputs: [PhysicalSet::EMPTY; 2],
            armed: [false; 2],
            bail: false,
            stunt_available: None,
            trackpad_paging: Hand::BOTH.into_iter().any(|which| {
                provides(
                    frame.hand(which).profile,
                    which,
                    Input::Vec2(Vec2Input::Trackpad),
                )
            }),
        }
    }

    pub fn hand(&self, hand: Hand) -> &HandControls {
        &self.hands[hand.index()]
    }

    /// The hand in the layout's "right" role.
    pub fn dom(&self) -> &HandControls {
        self.hand(self.dominant)
    }

    /// The hand in the layout's "left" role.
    pub fn off(&self) -> &HandControls {
        self.hand(self.dominant.other())
    }
}

/// Whether a hand that closed its grip is still closed, across ticks: the one rule every hold's
/// release reads.
///
/// A hand counts as closed from a grip press until the hand opens. On most grips the hand opens
/// when the press ends. A force-sensing grip (the Index's) presses on a deliberate squeeze, and its
/// force sags toward nothing while the hand stays wrapped round the handle, so there the hand is
/// still closed while the grip's squeeze value, the capacitive sense of the fingers round the
/// handle, stays at or above the value grips release at (the tuning's `press.squeeze`,
/// [`PressTuning`]), and opens when the fingers come off. Only a press closes the hand: fingers
/// resting round the handle keep a hold, but never start one.
///
/// [`PressTuning`]: jc3vr_view::tuning::PressTuning
#[derive(Debug, Copy, Clone, PartialEq, Eq, Default)]
pub struct ClosedHand {
    closed: bool,
}

impl ClosedHand {
    pub const fn new() -> Self {
        Self { closed: false }
    }

    /// Advance one tick with the hand's grip press and, on a force-sensing grip, its squeeze value
    /// (`None` on any other grip), and return the grip as a hold reads it: down while the hand is
    /// closed, with the press's press edge, and released only when the hand opened.
    pub fn step(
        &mut self,
        grip: ButtonControl,
        squeeze: Option<f32>,
        value_release: f32,
    ) -> ButtonControl {
        let fingers_round = squeeze.is_some_and(|v| v.is_finite() && v >= value_release);
        let down = grip.down || ((self.closed || grip.pressed) && fingers_round);
        self.closed = down;
        ButtonControl {
            down,
            pressed: grip.pressed,
            released: grip.released && !down,
        }
    }
}

/// A zone of a trackpad, as a pad press latches to it.
#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash)]
pub enum PadZone {
    Left,
    Right,
    Up,
    Down,
}

/// Whether a grip read on its own, with no history of the hand's ticks, holds what the hand has:
/// pressed, or on a force-sensing grip (`squeeze` is its squeeze value, `None` on any other grip)
/// with the fingers round the handle at or above the value grips release at, as a [`ClosedHand`]
/// that is closed reads it. A read with no history cannot tell a sagged hold from fingers resting
/// round the handle, so it errs toward the hold: fingers resting there read as holding.
pub(crate) fn holds_unseen(pressed: bool, squeeze: Option<f32>, value_release: f32) -> bool {
    pressed || squeeze.is_some_and(|v| v.is_finite() && v >= value_release)
}

/// A stick with a radial deadzone: zero inside `deadzone`, and outside it rescaled so that the
/// magnitude runs from zero at the deadzone's edge to one at full deflection, keeping the
/// direction.
pub fn radial_deadzone(stick: Vec2, deadzone: f32) -> Vec2 {
    radial_past_deadzone(stick, deadzone.clamp(0.0, 0.99), 1.0)
}

/// A `0..=1` axis with a deadzone at zero, rescaled so that it still reaches one.
#[inline]
pub fn scalar_deadzone(value: f32, deadzone: f32) -> f32 {
    past_deadzone(value.max(0.0), deadzone.clamp(0.0, 0.99), 1.0)
}

/// Rotate a stick vector (+X right, +Y forward) counter-clockwise, seen from above, by `angle`
/// radians.
pub fn rotate_stick(stick: Vec2, angle: f32) -> Vec2 {
    let (sin, cos) = angle.sin_cos();
    Vec2::new(stick.x * cos - stick.y * sin, stick.x * sin + stick.y * cos)
}

#[cfg(test)]
mod tests {
    use std::{f32::consts::FRAC_PI_2, time::Instant};

    use jc3vr_input::frame::{ActionSetKind, InteractionProfile};

    use super::*;

    fn close(a: Vec2, b: Vec2) -> bool {
        (a - b).length() < 1e-5
    }

    #[test]
    fn radial_deadzone_rescales_from_the_edge() {
        assert_eq!(radial_deadzone(Vec2::new(0.1, 0.0), 0.2), Vec2::ZERO);
        assert!(close(
            radial_deadzone(Vec2::new(0.0, 1.0), 0.2),
            Vec2::new(0.0, 1.0)
        ));
        assert!(close(
            radial_deadzone(Vec2::new(0.6, 0.0), 0.2),
            Vec2::new(0.5, 0.0)
        ));
        // Past full deflection (a square gate's corner) the magnitude is capped at one.
        let corner = radial_deadzone(Vec2::new(1.0, 1.0), 0.2);
        assert!((corner.length() - 1.0).abs() < 1e-5);
        assert_eq!(radial_deadzone(Vec2::new(f32::NAN, 0.0), 0.2), Vec2::ZERO);
    }

    #[test]
    fn scalar_deadzone_reaches_one() {
        assert_eq!(scalar_deadzone(0.04, 0.05), 0.0);
        assert_eq!(scalar_deadzone(1.0, 0.05), 1.0);
        assert!((scalar_deadzone(0.525, 0.05) - 0.5).abs() < 1e-5);
    }

    #[test]
    fn rotating_left_turns_forward_into_left() {
        assert!(close(
            rotate_stick(Vec2::Y, FRAC_PI_2),
            Vec2::new(-1.0, 0.0)
        ));
        assert!(close(rotate_stick(Vec2::X, FRAC_PI_2), Vec2::Y));
        assert!(close(
            rotate_stick(Vec2::new(0.3, 0.4), 0.0),
            Vec2::new(0.3, 0.4)
        ));
    }

    const PRESS: ButtonControl = ButtonControl {
        down: true,
        pressed: true,
        released: false,
    };
    const DOWN: ButtonControl = ButtonControl {
        down: true,
        pressed: false,
        released: false,
    };
    const LET_GO: ButtonControl = ButtonControl {
        down: false,
        pressed: false,
        released: true,
    };
    const UP: ButtonControl = ButtonControl {
        down: false,
        pressed: false,
        released: false,
    };
    const VALUE_RELEASE: f32 = 0.5;

    #[test]
    fn a_closed_hand_keeps_its_hold_while_a_force_grip_sags() {
        let mut hand = ClosedHand::new();
        assert!(hand.step(PRESS, Some(1.0), VALUE_RELEASE).held());
        assert!(hand.step(DOWN, Some(1.0), VALUE_RELEASE).held());
        // The force falls under its release with the fingers still round the handle.
        let sagged = hand.step(LET_GO, Some(1.0), VALUE_RELEASE);
        assert!(sagged.down && !sagged.released, "{sagged:?}");
        assert!(hand.step(UP, Some(VALUE_RELEASE), VALUE_RELEASE).held());
        // The fingers coming off open the hand, with a release edge.
        let opened = hand.step(UP, Some(0.3), VALUE_RELEASE);
        assert!(!opened.held(), "{opened:?}");
        assert!(!hand.step(UP, Some(1.0), VALUE_RELEASE).held());
    }

    #[test]
    fn a_closed_hand_opens_with_its_release_edge_on_the_tick_the_fingers_come_off() {
        let mut hand = ClosedHand::new();
        hand.step(PRESS, Some(1.0), VALUE_RELEASE);
        let opened = hand.step(LET_GO, Some(0.2), VALUE_RELEASE);
        assert_eq!(opened, LET_GO);
    }

    #[test]
    fn fingers_resting_round_the_handle_never_close_the_hand() {
        let mut hand = ClosedHand::new();
        for _ in 0..3 {
            assert!(!hand.step(UP, Some(1.0), VALUE_RELEASE).held());
        }
        // A tap between two ticks with the fingers round the handle closes it.
        let tap = ButtonControl {
            down: false,
            pressed: true,
            released: true,
        };
        assert!(hand.step(tap, Some(1.0), VALUE_RELEASE).down);
        assert!(hand.step(UP, Some(1.0), VALUE_RELEASE).held());
        assert!(!hand.step(UP, Some(f32::NAN), VALUE_RELEASE).held());
    }

    #[test]
    fn a_grip_without_a_force_sense_opens_with_its_press() {
        let mut hand = ClosedHand::new();
        assert!(hand.step(PRESS, None, VALUE_RELEASE).held());
        let let_go = hand.step(LET_GO, None, VALUE_RELEASE);
        assert_eq!(let_go, LET_GO);
        assert!(!let_go.held());
    }

    #[test]
    fn a_grip_read_on_its_own_holds_through_a_force_grip_sag() {
        assert!(holds_unseen(true, None, VALUE_RELEASE));
        assert!(!holds_unseen(false, None, VALUE_RELEASE));
        // A sagged force grip still wrapped round the handle holds; fingers off it do not.
        assert!(holds_unseen(false, Some(VALUE_RELEASE), VALUE_RELEASE));
        assert!(!holds_unseen(false, Some(0.3), VALUE_RELEASE));
        assert!(!holds_unseen(false, Some(f32::NAN), VALUE_RELEASE));
        assert!(holds_unseen(true, Some(0.0), VALUE_RELEASE));
    }

    #[test]
    fn a_tap_between_ticks_holds_for_one_tick() {
        let tap = ButtonControl {
            down: false,
            pressed: true,
            released: true,
        };
        assert!(tap.held());
        assert!(!ButtonControl::default().held());
    }

    fn frame_with_profiles(profiles: [InteractionProfile; 2]) -> ControllerFrame {
        let mut hands: [HandFrame; 2] = Default::default();
        for (hand, profile) in hands.iter_mut().zip(profiles) {
            hand.active = profile != InteractionProfile::None;
            hand.profile = profile;
        }
        ControllerFrame {
            sequence: 0,
            display_time_ns: 0,
            published_at: Instant::now(),
            focused: true,
            action_set: ActionSetKind::Ui,
            hands,
        }
    }

    #[test]
    fn the_menus_page_with_the_trackpads_only_on_a_controller_that_has_one() {
        let paging = |profiles| {
            Controls::from_frame(
                &frame_with_profiles(profiles),
                &Edges::default(),
                &BindingsConfig::new(),
                Hand::Right,
                0.0,
                [None; 2],
            )
            .trackpad_paging
        };
        let index = InteractionProfile::ValveIndex;
        let none = InteractionProfile::None;
        assert!(paging([index, index]));
        assert!(paging([none, index]));
        assert!(!paging([InteractionProfile::OculusTouch; 2]));
        assert!(!paging([InteractionProfile::Other; 2]));
        assert!(!paging([none, none]));
    }

    #[test]
    fn the_trackpad_halves_carry_their_edges() {
        let mut frame = frame_with_profiles([InteractionProfile::ValveIndex; 2]);
        frame.hands[0].buttons.set(Button::TrackpadPressLeft, true);
        let mut edges = Edges::default();
        edges.pressed[1].set(Button::TrackpadPressRight, true);
        edges.released[1].set(Button::TrackpadPressRight, true);
        let c = Controls::from_frame(
            &frame,
            &edges,
            &BindingsConfig::new(),
            Hand::Right,
            0.0,
            [None; 2],
        );
        assert!(c.hand(Hand::Left).trackpad_left.down);
        assert!(!c.hand(Hand::Left).trackpad_right.held());
        assert!(c.hand(Hand::Right).trackpad_right.held());
    }
}
