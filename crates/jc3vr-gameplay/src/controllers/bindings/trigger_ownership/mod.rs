//! Per-physical-hand gun trigger ownership and neutral transfer between gameplay consumers.

use jc3gi::input::input_action_map::Action;
use jc3vr_body::controllers::{
    intent::{
        controls::{ButtonControl, Controls},
        hold::{Desired, MapKind},
    },
    mode::{AirborneVariant, Mode},
};
use jc3vr_grapple::controllers::grapple_button::grapple_press;
use jc3vr_input::{
    frame::Hand,
    semantic::{
        SemanticSet,
        vocabulary::{ActionId, HelicopterAction, LandVehicleAction, OnFootAction, PlaneAction},
    },
};
use jc3vr_view::vr::input::semantic::bound::{Physical, PhysicalSet};
use jc3vr_weapons::controllers::weapons::capabilities::{GunHand, GunOwner};

use crate::controllers::bindings::{
    intents::{Intent, SemanticInput},
    tables::{
        declare::{TableCtx, declare},
        sink::{Axis, Press, Sink},
    },
};

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub(super) struct Owner {
    pub mode: Mode,
    pub gun: Option<GunOwner>,
}

impl Owner {
    /// The owner as it bears on the trigger: in a driver's seat the triggers are the pedals and a
    /// gun fires from its hand's vehicle weapon action, so a gun there claims no trigger.
    const fn of_trigger(self) -> Self {
        match self.mode {
            Mode::Vehicle(seat) if seat.driver => Self {
                mode: self.mode,
                gun: None,
            },
            _ => self,
        }
    }
}

#[derive(Debug, Copy, Clone, Default)]
pub(super) struct RawTrigger {
    pub button: ButtonControl,
    pub value: f32,
    pub usable: bool,
}

pub(super) struct TriggerOwnership {
    owners: [Option<Owner>; 2],
    awaiting_neutral: [bool; 2],
}

impl Default for TriggerOwnership {
    fn default() -> Self {
        Self::new()
    }
}

impl TriggerOwnership {
    pub const fn new() -> Self {
        Self {
            owners: [None; 2],
            awaiting_neutral: [true; 2],
        }
    }

    pub fn suspend(&mut self) {
        self.owners = [None; 2];
        self.awaiting_neutral = [true; 2];
    }

    /// A neutral sample rearms the following tick, never its own buffered edges.
    pub fn observe(
        &mut self,
        owners: [Owner; 2],
        raw: [RawTrigger; 2],
        deadzone: f32,
    ) -> [bool; 2] {
        let owners = owners.map(Owner::of_trigger);
        Hand::BOTH.map(|hand| {
            let i = hand.index();
            if self.owners[i] != Some(owners[i]) || !raw[i].usable {
                self.awaiting_neutral[i] = true;
                self.owners[i] = Some(owners[i]);
            }
            let blocked = self.awaiting_neutral[i] || !raw[i].usable;
            let button = raw[i].button;
            if raw[i].usable
                && !button.down
                && !button.pressed
                && !button.released
                && raw[i].value.is_finite()
                && raw[i].value <= deadzone
            {
                self.awaiting_neutral[i] = false;
            }
            blocked
        })
    }

    /// Mutations during weapon finish cannot transfer a press accepted for the old identity.
    pub(crate) fn after_finish(&mut self, owners: [Owner; 2]) -> [bool; 2] {
        let owners = owners.map(Owner::of_trigger);
        Hand::BOTH.map(|hand| {
            let i = hand.index();
            let changed = self.owners[i] != Some(owners[i]);
            if changed {
                self.owners[i] = Some(owners[i]);
                self.awaiting_neutral[i] = true;
            }
            changed
        })
    }
}

#[derive(Debug, Copy, Clone, PartialEq, Eq, Default)]
pub(super) enum SemanticKeep {
    #[default]
    None,
    NativePairFire,
}

#[derive(Debug, Copy, Clone, Default)]
pub(super) struct TriggerMask {
    pub reserved: bool,
    pub keep: SemanticKeep,
}

impl TriggerMask {
    pub(super) fn covers(self, mode: Mode, id: ActionId, bound: PhysicalSet) -> bool {
        self.reserved
            && !self.keep.retains(mode, id)
            && (bound.contains(Physical::Trigger) || bound == bound.with_unknown())
    }
}

pub(super) fn masks(owners: [Owner; 2], blocked: [bool; 2]) -> [TriggerMask; 2] {
    let owners = owners.map(Owner::of_trigger);
    Hand::BOTH.map(|hand| {
        let i = hand.index();
        TriggerMask {
            reserved: blocked[i] || owners[i].gun.is_some(),
            keep: if !blocked[i]
                && owners[i]
                    .gun
                    .is_some_and(|gun| matches!(gun.role, GunHand::NativePair(_)))
            {
                SemanticKeep::NativePairFire
            } else {
                SemanticKeep::None
            },
        }
    })
}

impl SemanticKeep {
    fn retains(self, mode: Mode, id: ActionId) -> bool {
        if self != Self::NativePairFire {
            return false;
        }
        let hand_fire = match mode {
            Mode::OnFoot(_)
            | Mode::Airborne(AirborneVariant::Falling | AirborneVariant::Parachute) => true,
            Mode::Vehicle(seat) => !seat.driver,
            Mode::Airborne(AirborneVariant::Wingsuit) | Mode::Ui => false,
        };
        hand_fire
            && match id.set {
                SemanticSet::OnFoot => [
                    OnFootAction::Fire.id(),
                    OnFootAction::FireOffHandPistol.id(),
                ]
                .contains(&id),
                SemanticSet::LandVehicle => [
                    LandVehicleAction::Fire.id(),
                    LandVehicleAction::FireOffHandPistol.id(),
                ]
                .contains(&id),
                SemanticSet::Helicopter => [
                    HelicopterAction::Fire.id(),
                    HelicopterAction::FireOffHandPistol.id(),
                ]
                .contains(&id),
                SemanticSet::Plane => {
                    [PlaneAction::Fire.id(), PlaneAction::FireOffHandPistol.id()].contains(&id)
                }
                SemanticSet::Global | SemanticSet::Wingsuit | SemanticSet::Menu => false,
            }
    }
}

/// Keep native-pair fire sampled from semantics; never synthesize it from a raw trigger.
pub(super) fn mask_routes(input: &mut SemanticInput, mode: Mode, masks: [TriggerMask; 2]) {
    for set in [&mut input.global, &mut input.mode] {
        for (index, action) in set.actions.iter_mut().enumerate() {
            let id = ActionId {
                set: set.set,
                index: index as u8,
            };
            for hand in Hand::BOTH {
                let i = hand.index();
                if masks[i].covers(mode, id, action.bound[i]) {
                    action.hands[i] = Intent::default();
                }
            }
        }
    }
}

pub(super) fn retain_fire(fire: [bool; 2], changed: [bool; 2]) -> [bool; 2] {
    Hand::BOTH.map(|hand| fire[hand.index()] && !changed[hand.index()])
}

/// Remove only engine targets declared from a newly changed trigger source before injection.
pub(super) fn suppress_changed_routes(
    desired: &mut Vec<Desired>,
    mode: Mode,
    controls: &Controls,
    input: &SemanticInput,
    changed: [bool; 2],
) {
    if !changed.contains(&true) {
        return;
    }
    let mut routes = ChangedRoutes {
        input,
        changed,
        actions: Vec::new(),
    };
    declare(&mut routes, mode, &TableCtx::of(controls));
    if let Some((inputs, actions)) = grapple_press(mode)
        && inputs.iter().any(|&id| routes.affected(id))
    {
        routes.actions.extend_from_slice(actions.fire);
        routes.actions.extend_from_slice(actions.release);
        routes.actions.push(Action::RETRACT_GRAPPLE);
    }
    desired.retain(|desired| {
        desired.target.map != MapKind::Player || !routes.actions.contains(&desired.target.action)
    });
}

struct ChangedRoutes<'a> {
    input: &'a SemanticInput,
    changed: [bool; 2],
    actions: Vec<Action>,
}

impl ChangedRoutes<'_> {
    fn affected(&self, id: ActionId) -> bool {
        self.input.get(id).is_some_and(|action| {
            Hand::BOTH.into_iter().any(|hand| {
                let bound = action.bound[hand.index()];
                self.changed[hand.index()]
                    && (bound.contains(Physical::Trigger) || bound == bound.with_unknown())
            })
        })
    }
}

impl Sink for ChangedRoutes<'_> {
    fn hold(&mut self, presses: &[Press], actions: &[Action]) {
        if presses
            .iter()
            .any(|press| press.input.action().is_some_and(|id| self.affected(id)))
        {
            self.actions.extend_from_slice(actions);
        }
    }
    fn click(&mut self, press: Press, action: Action) {
        self.hold(&[press], &[action]);
    }
    fn analog(&mut self, axis: Axis, action: Action) {
        if self.affected(axis.action()) {
            self.actions.push(action);
        }
    }
    fn axis(&mut self, axis: Axis, negative: Action, positive: Action) {
        if self.affected(axis.action()) {
            self.actions.extend([negative, positive]);
        }
    }
}

#[cfg(test)]
mod tests;
