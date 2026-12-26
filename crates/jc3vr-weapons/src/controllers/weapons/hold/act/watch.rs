//! One hand's grip watch: which weapon the table had in the hand at the last tick, and when the
//! grip lets it go ([`crate::controllers::weapons::hold::act::release_tick`]).

use jc3gi::equipment::weapon::WeaponBase;
use jc3vr_core::game_ptr::GamePtr;
use jc3vr_input::frame::Hand;

use crate::controllers::weapons::hold::{
    act::{GripReading, GripRelease},
    dock::ReleaseWatch,
};

/// One hand's grip watch: the weapon the table had in it at the last tick, and whether a grab put
/// it there.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(super) struct Watch {
    pub(super) release: ReleaseWatch,
    pub(super) weapon: Option<GamePtr<WeaponBase>>,
    /// A grab put the weapon in the hand, and the grip has not yet been seen holding it. It waits
    /// for the weapon to reach the table's hand.
    pub(super) pending: bool,
    pub(super) since_s: Option<f64>,
    /// The release stood down since the last tick ([`Self::stand_down`]).
    pub(super) resumed: bool,
    /// The weapon a grip held through a stand-down keeps, until the controller's grip opens.
    pub(super) held_through: Option<GamePtr<WeaponBase>>,
}

impl Watch {
    pub(super) const fn new() -> Self {
        Self {
            release: ReleaseWatch::new(),
            weapon: None,
            pending: false,
            since_s: None,
            resumed: false,
            held_through: None,
        }
    }

    /// Stand the release down: forget the intent and the weapon, and read the controller's grip
    /// afresh on the next tick ([`Self::observe`]).
    pub(super) fn stand_down(&mut self) {
        self.release.disarm();
        self.pending = false;
        self.weapon = None;
        self.since_s = None;
        self.resumed = true;
        self.held_through = None;
    }

    /// Fold in one input tick ([`release_tick`]): [`Self::observe_release`], after the first tick
    /// back from a stand-down has read the controller's grip as it is: a gun under a closed grip, or
    /// one not known, is kept until that grip reads open, and one under an open grip is stowed.
    pub(super) fn observe(
        &mut self,
        hand: Hand,
        weapon: Option<GamePtr<WeaponBase>>,
        reading: GripReading,
        action_hands: [bool; 2],
        now_s: Option<f64>,
    ) -> GripRelease {
        let GripReading { grips, physical } = reading;
        let i = hand.index();
        if std::mem::take(&mut self.resumed) && weapon.is_some() {
            // A grip not known keeps the gun until it reads open.
            if physical[i] != Some(false) {
                self.held_through = weapon;
            } else {
                self.weapon = weapon;
                self.since_s = now_s;
                self.release.unarm();
                self.release.latch_press(None, grips);
                return GripRelease::Stow;
            }
        }
        if let Some(through) = self.held_through {
            if weapon != Some(through) {
                self.held_through = None;
            } else if grips[i] {
                // The masked grip reads the hand again: the ordinary watch takes over.
                self.held_through = None;
                self.pending = true;
            } else if physical[i] == Some(false) {
                self.held_through = None;
                self.weapon = weapon;
                self.release.unarm();
                self.release.latch_press(None, grips);
                return GripRelease::LetGo;
            }
        }
        if self.observe_release(hand, weapon, grips, action_hands, now_s) {
            GripRelease::LetGo
        } else {
            GripRelease::Kept
        }
    }

    pub(super) fn observe_release(
        &mut self,
        hand: Hand,
        weapon: Option<GamePtr<WeaponBase>>,
        grips: [bool; 2],
        action_hands: [bool; 2],
        now_s: Option<f64>,
    ) -> bool {
        let holder = weapon.map(|_| hand);
        if weapon != self.weapon {
            self.weapon = weapon;
            self.since_s = now_s;
            self.release.unarm();
        }
        // A grab whose weapon has not reached the table's hand yet keeps waiting for it.
        if self.pending && weapon.is_some() {
            self.pending = false;
            if grips[hand.index()] {
                self.release.arm(hand);
            }
        }
        if self.release.latch_press(holder, grips).is_some() {
            self.since_s = now_s;
            tracing::info!(
                target: "controllers",
                hand = hand.label(),
                "hold: the grip closed on the gun in the hand, which it holds from now on"
            );
        }
        self.release.observe_action(holder, grips, action_hands) == Some(hand)
    }
}
