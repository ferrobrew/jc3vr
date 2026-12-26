//! Docking a held weapon on the body and taking it off, as one object: the short snap between the
//! socket and the hand, and the watch on the grip that lets go of it. Pure.
//!
//! A draw or a dock moves the weapon's guns between a socket's bone and a hand attach bone at a
//! stroke. [`Snap`] hides the switch: for its duration the rigid grip places the gun's hand attach
//! bone part of the way between the socket's pose and the hand's grip ([`Snap::toward_hand`]),
//! easing in and out, so the gun slides off the socket into the hand, or out of the hand onto the
//! socket, and the bone table switches where the two poses meet. A draw switches at its start and
//! slides toward the hand; a dock slides toward the socket and switches at its end.
//!
//! A gun taken from the world (off the ground, out of a character's hands, or off a rack) slides
//! the same way from where it was in the world ([`SnapFrom::World`]), so it is seen to leave its
//! place rather than appear in the hand.
//!
//! With the grip held to hold a gun, [`ReleaseWatch`] reports the holding hand's grip opening
//! after it took the gun by a grab; what the release does is the table's decision
//! ([`crate::controllers::loadout::grab::release`]).
//!
//! A dock of the weapon the game wields ends only where the character's animation allows
//! holstering ([`Inventory::GetAnimationAllowsHolstering`]). A dock whose slide arrives while it
//! does not keeps the gun on the socket and waits there ([`arrival`], [`DockWait`]): a let-go
//! while Rico starts or stops a run puts the gun away a moment later rather than dropping it.
//!
//! [`Inventory::GetAnimationAllowsHolstering`]: jc3gi::character::inventory::Inventory::GetAnimationAllowsHolstering

use body_rig::math::smooth::smoothstep;
use jc3gi::equipment::weapon::WeaponBase;
use jc3vr_core::game_ptr::GamePtr;
use jc3vr_input::frame::{Hand, Pose};

use crate::controllers::{loadout::Socket, weapons::hold::tuning::HOLD};

#[derive(Debug, Copy, Clone, PartialEq)]
pub(crate) struct ReleaseIntent {
    pub weapon: GamePtr<WeaponBase>,
    pub socket: Option<Socket>,
    remaining_s: f32,
}

impl ReleaseIntent {
    pub(crate) fn new(weapon: GamePtr<WeaponBase>, socket: Option<Socket>) -> Self {
        Self {
            weapon,
            socket,
            remaining_s: HOLD.get().hold.release_intent_s,
        }
    }

    /// Follow the release for one tick of `dt` seconds: `weapon` is the hand's weapon now,
    /// `closed` whether its grip closed again, `near` whether the hand is still by the intended
    /// socket, and `committed` whether a dock already carries the weapon onto that socket (its
    /// slide there, or its wait there for the animation). Returns whether the release still
    /// stands.
    ///
    /// A release that has not started a dock keeps its socket only while the hand stays near and
    /// for [`release_intent_s`](crate::controllers::weapons::hold::tuning::HoldTuning::release_intent_s),
    /// and then lets the weapon fall. A committed dock keeps its socket wherever the hand goes and
    /// however long the dock takes: only a regrip or the weapon leaving the hand ends it.
    pub(crate) fn step(
        &mut self,
        weapon: Option<GamePtr<WeaponBase>>,
        closed: bool,
        near: bool,
        committed: bool,
        dt: f32,
    ) -> bool {
        if weapon != Some(self.weapon) || closed {
            return false;
        }
        if committed {
            return true;
        }
        if dt.is_finite() && dt > 0.0 {
            self.remaining_s = (self.remaining_s - dt).max(0.0);
        }
        if !near || self.remaining_s <= 0.0 {
            self.socket = None;
        }
        true
    }
}

/// Whether the character's animation lets the weapon a dock carries be holstered now, with the
/// body's rule state (its name's hash) for the log.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub(crate) enum HolsterGate {
    /// Nothing holds the dock back: the animation allows holstering, or the game does not wield
    /// the weapon.
    Open { rule_state: Option<u32> },
    /// The game wields the weapon and
    /// [`Inventory::GetAnimationAllowsHolstering`](jc3gi::character::inventory::Inventory::GetAnimationAllowsHolstering)
    /// is false.
    Closed { rule_state: Option<u32> },
}

/// A dock whose gun has arrived on its socket and waits there, held from firing, for the
/// character's animation to allow holstering.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(crate) struct DockWait {
    /// The body's rule state (its name's hash) when the wait began.
    pub rule_state: Option<u32>,
    waited_s: f32,
}

impl DockWait {
    pub(crate) const fn new(rule_state: Option<u32>) -> Self {
        Self {
            rule_state,
            waited_s: 0.0,
        }
    }

    /// Count `dt` more seconds of the wait; a time that is not a positive number counts nothing.
    pub(crate) fn advance(&mut self, dt: f32) {
        if dt.is_finite() && dt > 0.0 {
            self.waited_s += dt;
        }
    }

    /// How long the gun has waited on the socket, seconds.
    pub(crate) fn waited_s(&self) -> f32 {
        self.waited_s
    }
}

/// What a dock whose slide has arrived on its socket does this tick.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(crate) enum Arrival {
    /// The table takes the dock now; `waited` is the wait it ends, when the gun waited.
    Dock { waited: Option<DockWait> },
    /// The gun stays on the socket, held from firing; `began` on the tick the wait starts.
    Wait { began: bool },
}

/// The tick of `dt` seconds of a dock whose slide has arrived, with `gate` the animation's say on
/// holstering now and `wait` the wait under way, which this starts, counts, and ends. A dock the
/// animation holds back never falls for it: the gun waits on the socket until the animation allows
/// holstering, and only a regrip or the weapon leaving the hand ends the wait otherwise.
pub(crate) fn arrival(wait: &mut Option<DockWait>, gate: HolsterGate, dt: f32) -> Arrival {
    match gate {
        HolsterGate::Open { .. } => Arrival::Dock {
            waited: wait.take(),
        },
        HolsterGate::Closed { rule_state } => match wait {
            Some(under_way) => {
                under_way.advance(dt);
                Arrival::Wait { began: false }
            }
            None => {
                *wait = Some(DockWait::new(rule_state));
                Arrival::Wait { began: true }
            }
        },
    }
}

#[derive(Debug, Copy, Clone, Default)]
pub(crate) struct DrawRearm {
    blocked: [bool; 2],
}

impl DrawRearm {
    pub(crate) const fn new() -> Self {
        Self {
            blocked: [false; 2],
        }
    }

    pub(crate) fn docked(&mut self) {
        self.blocked = [true; 2];
    }

    pub(crate) fn observe(&mut self, grips: [Option<bool>; 2]) {
        for (blocked, grip) in self.blocked.iter_mut().zip(grips) {
            if grip == Some(false) {
                *blocked = false;
            }
        }
    }

    pub(crate) fn blocked(&self, hand: Hand) -> bool {
        self.blocked[hand.index()]
    }
}

pub(crate) fn draw_blocked(docking: bool, docked_this_tick: bool) -> bool {
    docking || docked_this_tick
}

/// Which way a snap moves the gun.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum SnapKind {
    /// From the socket into the hand.
    Draw,
    /// From the hand onto the socket.
    Holster,
}

impl SnapKind {
    pub const fn label(self) -> &'static str {
        match self {
            SnapKind::Draw => "draw",
            SnapKind::Holster => "dock",
        }
    }
}

/// Where the far end of a snap is: the place the gun slides from (a draw) or to (a holster).
#[derive(Debug, Copy, Clone, PartialEq)]
pub enum SnapFrom {
    /// A dock bone on the body.
    Dock {
        /// The dock bone (an `NBone::ESafeBoneIndex`) the gun sits on while docked.
        bone: u32,
        /// The gun's pose relative to the dock bone while docked, in the skeleton's model space.
        offset: Pose,
    },
    /// A fixed pose in the world, where the gun was before a hand took it.
    World(Pose),
}

/// A gun moving between a dock and a hand.
#[derive(Debug, Copy, Clone, PartialEq)]
pub struct Snap {
    pub kind: SnapKind,
    /// The weapon.
    pub weapon: GamePtr<WeaponBase>,
    pub hand: Hand,
    pub from: SnapFrom,
    elapsed_s: f32,
    duration_s: f32,
}

impl Snap {
    pub fn new(
        kind: SnapKind,
        weapon: GamePtr<WeaponBase>,
        hand: Hand,
        from: SnapFrom,
        duration_s: f32,
    ) -> Self {
        Self {
            kind,
            weapon,
            hand,
            from,
            elapsed_s: 0.0,
            duration_s: if duration_s.is_finite() {
                duration_s.max(0.0)
            } else {
                0.0
            },
        }
    }

    /// Advance the snap by `dt` seconds.
    pub fn advance(&mut self, dt: f32) {
        if dt.is_finite() && dt > 0.0 {
            let elapsed = self.elapsed_s + dt;
            // A run of ticks summing to the duration may fall short of it by rounding.
            self.elapsed_s = if elapsed >= self.duration_s - ROUNDING_S {
                self.duration_s
            } else {
                elapsed
            };
        }
    }

    /// Whether the gun has arrived.
    pub fn done(&self) -> bool {
        self.elapsed_s >= self.duration_s
    }

    /// How far the gun is from the dock toward the hand, `0..=1`, eased in and out.
    pub fn toward_hand(&self) -> f32 {
        let eased = if self.duration_s > 0.0 {
            smoothstep(self.elapsed_s / self.duration_s)
        } else {
            1.0
        };
        match self.kind {
            SnapKind::Draw => eased,
            SnapKind::Holster => 1.0 - eased,
        }
    }
}

/// How close to its duration a snap counts as arrived, seconds.
const ROUNDING_S: f32 = 1e-5;

/// Watches the holding hand's grip while the grip holds the gun.
#[derive(Debug, Copy, Clone, PartialEq, Eq, Default)]
pub(crate) struct ReleaseWatch {
    state: ReleaseState,
    /// Each hand's grip on the last tick, by [`Hand::index`], for [`Self::latch_press`].
    before: [bool; 2],
}

impl ReleaseWatch {
    pub const fn new() -> Self {
        Self {
            state: ReleaseState::Unarmed,
            before: [false; 2],
        }
    }

    /// `hand` took the gun by a grab: its grip holds it from now on.
    pub fn arm(&mut self, hand: Hand) {
        self.state = ReleaseState::Holding(hand);
    }

    /// Stop watching a gun that left the hand for another, keeping the grip's last state, so that
    /// a grip already held when the new gun arrived is not taken for a press.
    pub(crate) fn unarm(&mut self) {
        self.state = ReleaseState::Unarmed;
    }

    /// Stop watching. The gun stays in the hand, and is the grip's again once the grip closes on
    /// it ([`Self::latch_press`]): after a stand-down (a tracking loss, a lost focus, the debug
    /// panel) a gun held through it is kept rather than dropped by the masked grip.
    pub fn disarm(&mut self) {
        self.state = ReleaseState::Unarmed;
        self.before = [false; 2];
    }

    /// Fold in one input tick before [`Self::observe_action`]: a gun in `holder`'s hand that no grab
    /// put there (a draw the game made, the weapon wheel's, or one kept across a stand-down) becomes
    /// the grip's on the tick the grip closes on it. Only a press counts, not a grip already held
    /// when the gun arrived, so a hand that held a vehicle's control while the game drew the gun
    /// does not drop it on letting go. Returns the hand when it latched.
    pub(crate) fn latch_press(&mut self, holder: Option<Hand>, grips: [bool; 2]) -> Option<Hand> {
        let before = std::mem::replace(&mut self.before, grips);
        let hand = holder.filter(|h| self.armed().is_none() && grips[h.index()])?;
        if before[hand.index()] {
            return None;
        }
        self.state = ReleaseState::Holding(hand);
        Some(hand)
    }

    /// Fold in one input tick: `holder` is the hand holding the gun, and `grips` whether each
    /// hand's grip is held, by [`Hand::index`]. Returns the holding hand when its grip opened. A
    /// gun that left the armed hand disarms the watch.
    #[cfg(test)]
    pub fn observe(&mut self, holder: Option<Hand>, grips: [bool; 2]) -> Option<Hand> {
        self.observe_action(holder, grips, [false; 2])
    }

    /// Retain an open grip while a physical action owns the hand. The owning watch resets this
    /// state when its exact weapon changes; a regrip cancels the deferred release.
    pub(crate) fn observe_action(
        &mut self,
        holder: Option<Hand>,
        grips: [bool; 2],
        action_hands: [bool; 2],
    ) -> Option<Hand> {
        let hand = self.armed()?;
        if holder != Some(hand) {
            self.state = ReleaseState::Unarmed;
            return None;
        }
        if grips[hand.index()] {
            self.state = ReleaseState::Holding(hand);
            return None;
        }
        if action_hands[hand.index()] {
            self.state = ReleaseState::Deferred(hand);
            return None;
        }
        self.state = ReleaseState::Unarmed;
        Some(hand)
    }

    pub fn armed(&self) -> Option<Hand> {
        match self.state {
            ReleaseState::Unarmed => None,
            ReleaseState::Holding(hand) | ReleaseState::Deferred(hand) => Some(hand),
        }
    }
}

#[derive(Debug, Copy, Clone, PartialEq, Eq, Default)]
enum ReleaseState {
    #[default]
    Unarmed,
    Holding(Hand),
    Deferred(Hand),
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::ptr_at;

    fn snap(kind: SnapKind, duration_s: f32) -> Snap {
        Snap::new(
            kind,
            ptr_at(0x1000),
            Hand::Left,
            SnapFrom::World(Pose::IDENTITY),
            duration_s,
        )
    }

    #[test]
    fn a_draw_slides_from_the_dock_to_the_hand() {
        let mut s = snap(SnapKind::Draw, 0.12);
        assert_eq!(s.toward_hand(), 0.0);
        let mut last = 0.0;
        for _ in 0..12 {
            s.advance(0.01);
            let t = s.toward_hand();
            assert!(t >= last, "{t} after {last}");
            last = t;
        }
        assert!(s.done());
        assert!((s.toward_hand() - 1.0).abs() < 1e-6);
    }

    #[test]
    fn a_dock_cannot_be_interrupted_or_redrawn_on_its_completion_tick() {
        assert!(!draw_blocked(false, false));
        assert!(draw_blocked(true, false));
        assert!(draw_blocked(false, true));
        assert!(draw_blocked(true, true));
    }

    #[test]
    fn a_completed_dock_requires_each_closed_hand_to_open_before_drawing() {
        let mut rearm = DrawRearm::new();
        rearm.docked();
        rearm.observe([Some(true), None]);
        assert!(rearm.blocked(Hand::Left));
        assert!(rearm.blocked(Hand::Right));
        rearm.observe([Some(false), Some(true)]);
        assert!(!rearm.blocked(Hand::Left));
        assert!(rearm.blocked(Hand::Right));
        rearm.observe([Some(true), Some(false)]);
        assert!(!rearm.blocked(Hand::Left));
        assert!(!rearm.blocked(Hand::Right));
    }

    #[test]
    fn pending_release_expires_to_drop_without_changing_weapons_or_sockets() {
        let socket = Socket::Hip(Hand::Left);
        let step = HOLD.get().hold.release_intent_s * 0.6;
        let mut intent = ReleaseIntent::new(ptr_at(7), Some(socket));
        assert!(intent.step(Some(ptr_at(7)), false, true, false, step));
        assert_eq!(intent.socket, Some(socket));
        assert!(intent.step(Some(ptr_at(7)), false, true, false, step));
        assert_eq!(intent.socket, None);
        for _ in 0..10 {
            assert!(intent.step(Some(ptr_at(7)), false, true, false, step));
            assert_eq!(intent.socket, None);
        }
        assert!(!intent.step(Some(ptr_at(8)), false, true, false, step));
        assert!(!intent.step(None, false, true, false, step));
    }

    #[test]
    fn regripping_cancels_and_moving_away_ends_holster_retries() {
        let mut intent = ReleaseIntent::new(ptr_at(7), Some(Socket::Hip(Hand::Left)));
        assert!(!intent.step(Some(ptr_at(7)), true, true, false, 0.01));
        assert!(intent.step(Some(ptr_at(7)), false, false, false, 0.01));
        assert_eq!(intent.socket, None);
        assert!(intent.step(Some(ptr_at(7)), false, true, false, 0.01));
        assert_eq!(intent.socket, None);
    }

    #[test]
    fn release_timeout_ignores_invalid_time() {
        let mut intent = ReleaseIntent::new(ptr_at(7), Some(Socket::Hip(Hand::Left)));
        for dt in [f32::NAN, f32::INFINITY, -1.0, 0.0] {
            assert!(intent.step(Some(ptr_at(7)), false, true, false, dt));
            assert_eq!(intent.socket, Some(Socket::Hip(Hand::Left)));
        }
        assert!(intent.step(
            Some(ptr_at(7)),
            false,
            true,
            false,
            HOLD.get().hold.release_intent_s
        ));
        assert_eq!(intent.socket, None);
    }

    #[test]
    fn a_committed_dock_keeps_its_socket_wherever_the_hand_goes_and_however_long_it_takes() {
        let socket = Socket::Shoulder(Hand::Right);
        let mut intent = ReleaseIntent::new(ptr_at(7), Some(socket));
        // Rico starts a run: the hand swings away from the shoulder for far longer than a
        // release waits, while the gun waits on the socket.
        for _ in 0..200 {
            assert!(intent.step(Some(ptr_at(7)), false, false, true, 0.0133));
            assert_eq!(intent.socket, Some(socket));
        }
        // A regrip still takes the gun back, and a gun that left the hand ends the release.
        let mut regripped = intent;
        assert!(!regripped.step(Some(ptr_at(7)), true, false, true, 0.0133));
        assert!(!intent.step(Some(ptr_at(8)), false, false, true, 0.0133));
    }

    #[test]
    fn a_dock_the_animation_holds_back_waits_on_the_socket_then_docks() {
        const RUN_START: u32 = 0x1234_5678;
        const RUN: u32 = 0x9abc_def0;
        let mut wait = None;
        assert_eq!(
            arrival(&mut wait, HolsterGate::Open { rule_state: None }, 0.0133),
            Arrival::Dock { waited: None },
            "an arrival the animation allows docks at once"
        );
        let closed = HolsterGate::Closed {
            rule_state: Some(RUN_START),
        };
        assert_eq!(
            arrival(&mut wait, closed, 0.0133),
            Arrival::Wait { began: true }
        );
        // The wait is said once, however many ticks it lasts and whatever state follows.
        for tick in 0..30 {
            let gate = HolsterGate::Closed {
                rule_state: Some(if tick < 20 { RUN_START } else { RUN }),
            };
            assert_eq!(
                arrival(&mut wait, gate, 0.0133),
                Arrival::Wait { began: false }
            );
        }
        let Arrival::Dock {
            waited: Some(waited),
        } = arrival(&mut wait, HolsterGate::Open { rule_state: None }, 0.0133)
        else {
            panic!("the gun docks once the animation allows it");
        };
        assert_eq!(
            waited.rule_state,
            Some(RUN_START),
            "the state that held it back"
        );
        assert!((waited.waited_s() - 30.0 * 0.0133).abs() < 1e-4);
        assert_eq!(wait, None, "the wait ends with the dock");
    }

    #[test]
    fn a_dock_wait_counts_no_bad_time() {
        let mut wait = DockWait::new(None);
        for dt in [f32::NAN, f32::INFINITY, -1.0, 0.0] {
            wait.advance(dt);
        }
        assert_eq!(wait.waited_s(), 0.0);
        wait.advance(0.25);
        assert_eq!(wait.waited_s(), 0.25);
    }

    #[test]
    fn a_holster_slides_from_the_hand_to_the_dock() {
        let mut s = snap(SnapKind::Holster, 0.12);
        assert_eq!(s.toward_hand(), 1.0);
        s.advance(0.06);
        assert!((s.toward_hand() - 0.5).abs() < 1e-6, "halfway at half time");
        s.advance(1.0);
        assert!(s.done());
        assert_eq!(s.toward_hand(), 0.0);
    }

    #[test]
    fn a_snap_ignores_bad_time() {
        let s = snap(SnapKind::Draw, f32::NAN);
        assert!(s.done(), "a snap without a duration has arrived");
        assert_eq!(s.toward_hand(), 1.0);
        let mut s = snap(SnapKind::Draw, 0.1);
        s.advance(f32::NAN);
        s.advance(-1.0);
        assert_eq!(s.toward_hand(), 0.0);
    }

    #[test]
    fn the_holding_hand_s_release_is_reported_once() {
        let mut w = ReleaseWatch::new();
        assert_eq!(w.observe(Some(Hand::Left), [false; 2]), None, "unarmed");
        w.arm(Hand::Left);
        assert_eq!(w.observe(Some(Hand::Left), [true, false]), None);
        // The other hand's grip does not count.
        assert_eq!(w.observe(Some(Hand::Left), [true, true]), None);
        assert_eq!(w.observe(Some(Hand::Left), [false, true]), Some(Hand::Left));
        assert_eq!(w.observe(Some(Hand::Left), [false, true]), None);
    }

    #[test]
    fn a_gun_no_grab_put_in_the_hand_is_the_grips_once_it_closes() {
        let mut w = ReleaseWatch::new();
        // The wheel put the gun in the right hand with its grip open.
        assert_eq!(w.latch_press(Some(Hand::Right), [false; 2]), None);
        assert_eq!(
            w.observe(Some(Hand::Right), [false; 2]),
            None,
            "not yet held"
        );
        // The grip closes on it: from now on it holds the gun.
        assert_eq!(
            w.latch_press(Some(Hand::Right), [false, true]),
            Some(Hand::Right)
        );
        assert_eq!(w.observe(Some(Hand::Right), [false, true]), None);
        assert_eq!(w.latch_press(Some(Hand::Right), [false; 2]), None);
        assert_eq!(w.observe(Some(Hand::Right), [false; 2]), Some(Hand::Right));
    }

    #[test]
    fn a_grip_already_held_when_the_gun_arrived_does_not_latch() {
        let mut w = ReleaseWatch::new();
        // The hand held a vehicle's control as the game drew the gun into it.
        assert_eq!(w.latch_press(None, [true, false]), None);
        assert_eq!(w.latch_press(Some(Hand::Left), [true, false]), None);
        assert_eq!(w.observe(Some(Hand::Left), [false; 2]), None, "kept");
        // A fresh press latches.
        assert_eq!(w.latch_press(Some(Hand::Left), [false; 2]), None);
        assert_eq!(
            w.latch_press(Some(Hand::Left), [true, false]),
            Some(Hand::Left)
        );
    }

    #[test]
    fn a_stand_down_keeps_the_gun_and_relatches_on_the_next_press() {
        let mut w = ReleaseWatch::new();
        w.arm(Hand::Right);
        w.latch_press(Some(Hand::Right), [false, true]);
        assert_eq!(w.observe(Some(Hand::Right), [false, true]), None);
        // Tracking is lost: the watch stands down, and the masked grip reads open.
        w.disarm();
        assert_eq!(w.latch_press(Some(Hand::Right), [false; 2]), None);
        assert_eq!(
            w.observe(Some(Hand::Right), [false; 2]),
            None,
            "not dropped"
        );
        // The hand comes back and closes on the gun.
        assert_eq!(
            w.latch_press(Some(Hand::Right), [false, true]),
            Some(Hand::Right)
        );
        assert_eq!(w.armed(), Some(Hand::Right));
    }

    #[test]
    fn a_gun_that_changed_hands_disarms_the_watch() {
        let mut w = ReleaseWatch::new();
        w.arm(Hand::Right);
        assert_eq!(w.observe(Some(Hand::Left), [false; 2]), None);
        assert_eq!(w.armed(), None);
        w.arm(Hand::Right);
        assert_eq!(w.observe(None, [false; 2]), None);
        assert_eq!(w.armed(), None);
    }

    #[test]
    fn a_new_gun_under_a_held_grip_waits_for_a_fresh_press() {
        let mut w = ReleaseWatch::new();
        let held = [true, false];
        assert_eq!(w.latch_press(Some(Hand::Left), held), Some(Hand::Left));
        // Another gun comes into the hand while the grip stays closed.
        w.unarm();
        assert_eq!(w.latch_press(Some(Hand::Left), held), None);
        assert_eq!(w.observe(Some(Hand::Left), held), None);
        assert_eq!(
            w.observe(Some(Hand::Left), [false; 2]),
            None,
            "opening the grip does not let the new gun go"
        );
        w.latch_press(Some(Hand::Left), [false; 2]);
        assert_eq!(w.latch_press(Some(Hand::Left), held), Some(Hand::Left));
    }
}
