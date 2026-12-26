//! Putting a held grenade or C4 charge back by pressing it onto its chest pouch.
//!
//! A press counts when the hand holding the item enters its return volume from outside. Grenades
//! use their press's depth into the pouch; C4 uses its wider return volume (both in
//! [`PouchReturnTuning`](crate::controllers::weapons::hold::tuning::PouchReturnTuning)). An item
//! drawn inside that volume counts only after the hand has left it by the leave margin, so a draw
//! never puts its grenade straight back; after a press, accepted or refused, the hand has to leave
//! the same way before it can press again. The begin tick, which places the pouches, folds the
//! hands in ([`observe`]); the grenade's and the charge's own input ticks take the presses
//! ([`take_grenades`], [`take_charges`]) and decide whether the pouch takes the item.

use glam::Vec3;
use jc3gi::equipment::explosive::Explosive;
use jc3vr_core::game_ptr::GamePtr;
use jc3vr_input::frame::Hand;
use parking_lot::Mutex;
use serde::Deserialize;

use crate::controllers::{loadout::ItemId, weapons::hold::tuning::HOLSTERS};

/// How pressing an item onto a pouch is told from a hand passing by it.
#[derive(Debug, Copy, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PressTuning {
    /// How far outside the pouch the hand must go before it can press again. Larger keeps a hand
    /// resting near the pouch from pressing twice.
    pub(crate) leave_margin_m: f32,
    /// How far into the pouch the hand must go for a press.
    pub depth_m: f32,
    /// How far beyond the pouch's surface an item can still be put back. Does not widen taking one
    /// out.
    pub(crate) return_margin_m: f32,
    /// How far above the pouch an item can still be put back. Does not widen taking one out.
    ///
    /// The hand is measured to a segment rising this far from the pouch's centre rather than to the
    /// centre.
    pub rise_m: f32,
}

/// A pouch's volume in the cockpit frame.
#[derive(Debug, Copy, Clone, PartialEq)]
pub struct Pouch {
    pub centre: Vec3,
    pub radius: f32,
}

/// What the begin tick hands the presses.
pub(crate) struct Inputs {
    /// The grenade pouch, while the grenade throw is on and the body is placed.
    pub(crate) grenade_pouch: Option<Pouch>,
    /// The C4 pouch, likewise.
    pub(crate) charge_pouch: Option<Pouch>,
    /// The hands' grips in the cockpit frame, by [`Hand::index`].
    pub grips: [Option<Vec3>; 2],
    /// The grenade each hand holds that could go back: its pin is in.
    pub grenades: [Option<ItemId>; 2],
    /// The charge each hand holds that could go back.
    pub charges: [Option<GamePtr<Explosive>>; 2],
}

/// Fold one begin tick into each hand's presses.
pub(crate) fn observe(inputs: &Inputs) {
    let tuning = &HOLSTERS.get().pouch_return;
    let mut state = STATE.lock();
    for hand in Hand::BOTH {
        let i = hand.index();
        let grip = inputs.grips[i];
        if state.grenades[i].step(
            inputs.grenades[i],
            grip,
            inputs.grenade_pouch,
            &tuning.grenade,
        ) {
            state.pressed_grenades[i] = true;
        }
        if state.charges[i].step(inputs.charges[i], grip, inputs.charge_pouch, &tuning.c4) {
            state.pressed_charges[i] = true;
        }
    }
}

/// The hands that pressed a grenade onto its pouch since the last call, by [`Hand::index`].
pub(crate) fn take_grenades() -> [bool; 2] {
    std::mem::take(&mut STATE.lock().pressed_grenades)
}

/// The hands that pressed a charge onto its pouch since the last call, by [`Hand::index`].
pub(crate) fn take_charges() -> [bool; 2] {
    std::mem::take(&mut STATE.lock().pressed_charges)
}

/// Forget the hands' presses: the weapon handling stood down.
pub(crate) fn stand_down() {
    *STATE.lock() = State::new();
}

/// Where one hand's press onto one pouch is.
#[derive(Debug, Copy, Clone, PartialEq, Eq, Default)]
enum Stage {
    /// The hand is outside the pouch and may press.
    #[default]
    Outside,
    /// The hand came into the pouch without a press, or pressed; nothing happens until it leaves.
    Spent,
}

/// One hand's press detector for one pouch, over the identity `I` of the item the hand holds.
#[derive(Debug, Copy, Clone, PartialEq)]
struct Press<I> {
    stage: Stage,
    holding: Option<I>,
}

impl<I: Copy + PartialEq> Press<I> {
    const fn new() -> Self {
        Self {
            stage: Stage::Outside,
            holding: None,
        }
    }

    /// Fold in one tick: the item the hand holds that could go back, the hand's grip, and the pouch.
    /// True when the hand pressed the item onto the pouch.
    fn step(
        &mut self,
        holding: Option<I>,
        grip: Option<Vec3>,
        pouch: Option<Pouch>,
        tuning: &PressTuning,
    ) -> bool {
        let (Some(item), Some(grip), Some(pouch)) = (holding, grip, pouch) else {
            self.holding = None;
            return false;
        };
        // Measured to the press's reach, a segment rising from the pouch's centre, for both the
        // press and the leave, so a hand above the pouch is never out and in at once.
        let above = (grip.y - pouch.centre.y).clamp(0.0, tuning.rise_m.max(0.0));
        let distance = grip.distance(pouch.centre + Vec3::Y * above);
        if !distance.is_finite() || !pouch.radius.is_finite() {
            self.holding = None;
            return false;
        }
        let outside = distance > pouch.radius + tuning.leave_margin_m;
        if self.holding != Some(item) {
            self.holding = Some(item);
            self.stage = if outside {
                Stage::Outside
            } else {
                Stage::Spent
            };
            return false;
        }
        if outside {
            self.stage = Stage::Outside;
            return false;
        }
        let return_radius = pouch.radius + tuning.return_margin_m - tuning.depth_m;
        if self.stage == Stage::Outside && distance <= return_radius {
            self.stage = Stage::Spent;
            return true;
        }
        false
    }
}

struct State {
    grenades: [Press<ItemId>; 2],
    charges: [Press<GamePtr<Explosive>>; 2],
    pressed_grenades: [bool; 2],
    pressed_charges: [bool; 2],
}

impl State {
    const fn new() -> Self {
        Self {
            grenades: [Press::new(); 2],
            charges: [Press::new(); 2],
            pressed_grenades: [false; 2],
            pressed_charges: [false; 2],
        }
    }
}

static STATE: Mutex<State> = Mutex::new(State::new());

#[cfg(test)]
mod tests {
    use super::*;

    fn grenade_press() -> &'static PressTuning {
        &HOLSTERS.get().pouch_return.grenade
    }

    fn c4_return() -> &'static PressTuning {
        &HOLSTERS.get().pouch_return.c4
    }

    const POUCH: Pouch = Pouch {
        centre: Vec3::new(0.2, -0.3, -0.25),
        radius: 0.075,
    };

    fn at(distance: f32) -> Option<Vec3> {
        Some(POUCH.centre + Vec3::Z * -distance)
    }

    #[test]
    fn a_grenade_press_reaches_above_the_pouch_but_not_beside_it() {
        let high = |rise: f32| Some(POUCH.centre + Vec3::Y * rise);
        let mut press = Press::new();
        assert!(!press.step(Some(1), high(0.4), Some(POUCH), grenade_press()));
        // A hand stopping a few centimetres above the pouch's top still presses.
        assert!(press.step(
            Some(1),
            high(grenade_press().rise_m + 0.04),
            Some(POUCH),
            grenade_press()
        ));
        // Held there, it does not press again.
        assert!(!press.step(
            Some(1),
            high(grenade_press().rise_m + 0.04),
            Some(POUCH),
            grenade_press()
        ));
        // Beside the pouch, the reach is the sphere's.
        let mut beside = Press::new();
        assert!(!beside.step(Some(1), at(0.4), Some(POUCH), grenade_press()));
        assert!(!beside.step(Some(1), at(0.07), Some(POUCH), grenade_press()));
        // Below it, too.
        let mut below = Press::new();
        assert!(!below.step(Some(1), high(-0.4), Some(POUCH), grenade_press()));
        assert!(!below.step(Some(1), high(-0.07), Some(POUCH), grenade_press()));
    }

    #[test]
    fn a_press_from_outside_counts_once_until_the_hand_leaves() {
        let mut press = Press::new();
        assert!(!press.step(Some(1), at(0.3), Some(POUCH), grenade_press()));
        // Inside the surface but short of the depth.
        assert!(!press.step(Some(1), at(0.07), Some(POUCH), grenade_press()));
        assert!(press.step(Some(1), at(0.04), Some(POUCH), grenade_press()));
        assert!(!press.step(Some(1), at(0.0), Some(POUCH), grenade_press()));
        // Within the leave margin is not out.
        assert!(!press.step(Some(1), at(0.09), Some(POUCH), grenade_press()));
        assert!(!press.step(Some(1), at(0.04), Some(POUCH), grenade_press()));
        assert!(!press.step(Some(1), at(0.2), Some(POUCH), grenade_press()));
        assert!(press.step(Some(1), at(0.04), Some(POUCH), grenade_press()));
    }

    #[test]
    fn an_item_drawn_inside_the_pouch_waits_for_the_hand_to_leave() {
        let mut press = Press::new();
        assert!(!press.step(Some(7), at(0.0), Some(POUCH), grenade_press()));
        assert!(!press.step(Some(7), at(0.02), Some(POUCH), grenade_press()));
        assert!(!press.step(Some(7), at(0.3), Some(POUCH), grenade_press()));
        assert!(press.step(Some(7), at(0.0), Some(POUCH), grenade_press()));
    }

    #[test]
    fn c4_returns_near_the_surface_without_widening_grenade_returns() {
        let mut charge = Press::new();
        let mut grenade = Press::new();
        let near = POUCH.radius + c4_return().return_margin_m * 0.75;
        assert!(!charge.step(Some(1), at(0.3), Some(POUCH), c4_return()));
        assert!(!grenade.step(Some(1), at(0.3), Some(POUCH), grenade_press()));
        assert!(charge.step(Some(1), at(near), Some(POUCH), c4_return()));
        assert!(!charge.step(Some(1), at(near), Some(POUCH), c4_return()));
        assert!(!grenade.step(Some(1), at(near), Some(POUCH), grenade_press()));
        assert!(grenade.step(Some(1), at(0.04), Some(POUCH), grenade_press()));
    }

    #[test]
    fn c4_draws_and_identity_changes_inside_the_return_margin_need_to_leave() {
        let near = POUCH.radius + c4_return().return_margin_m * 0.75;
        let mut press = Press::new();
        assert!(!press.step(Some(1), at(near), Some(POUCH), c4_return()));
        assert!(!press.step(Some(1), at(0.0), Some(POUCH), c4_return()));
        assert!(!press.step(Some(1), at(0.3), Some(POUCH), c4_return()));
        assert!(!press.step(Some(2), at(near), Some(POUCH), c4_return()));
        assert!(!press.step(Some(2), at(0.0), Some(POUCH), c4_return()));
        assert!(!press.step(Some(2), at(0.3), Some(POUCH), c4_return()));
        assert!(press.step(Some(2), at(near), Some(POUCH), c4_return()));
    }

    #[test]
    fn an_unrelated_held_item_does_not_arm_a_charge_return() {
        let mut press = Press::<usize>::new();
        assert!(!press.step(None, at(0.3), Some(POUCH), c4_return()));
        assert!(!press.step(None, at(0.0), Some(POUCH), c4_return()));
        assert!(!press.step(Some(1), at(0.0), Some(POUCH), c4_return()));
        assert!(!press.step(Some(1), at(POUCH.radius + 0.05), Some(POUCH), c4_return()));
        assert!(!press.step(Some(1), at(0.0), Some(POUCH), c4_return()));
        assert!(!press.step(Some(1), at(0.3), Some(POUCH), c4_return()));
        assert!(press.step(Some(1), at(0.0), Some(POUCH), c4_return()));
    }

    #[test]
    fn a_new_item_or_a_lost_hand_starts_over() {
        let mut press = Press::new();
        assert!(!press.step(Some(1), at(0.3), Some(POUCH), grenade_press()));
        // Another item appears in the hand inside the pouch: no press until it leaves.
        assert!(!press.step(Some(2), at(0.0), Some(POUCH), grenade_press()));
        assert!(!press.step(Some(2), at(0.0), Some(POUCH), grenade_press()));
        // Nothing to put back, no grip, or no pouch: nothing counts.
        assert!(!press.step(None, at(0.0), Some(POUCH), grenade_press()));
        assert!(!press.step(Some(2), None, Some(POUCH), grenade_press()));
        assert!(!press.step(Some(2), at(0.0), None, grenade_press()));
        assert!(!press.step(Some(2), Some(Vec3::NAN), Some(POUCH), grenade_press()));
    }
}
