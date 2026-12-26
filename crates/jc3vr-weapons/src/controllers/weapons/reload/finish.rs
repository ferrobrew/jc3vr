//! The second half of the reload's input tick, and the belt reload's offer it hands back once
//! weapon ownership settles.

use jc3gi::equipment::weapon::WeaponBase;
use jc3vr_body::controllers::{
    grab::GrabVolume,
    intent::{
        controls::ButtonControl,
        rows::{Control, Effect, Gesture, ModAction, Row},
    },
};
use jc3vr_core::{game_ptr::GamePtr, game_tick::GameTick};
use jc3vr_input::frame::Hand;

use crate::controllers::weapons::{
    capabilities::{GunHand, GunOwner},
    config::WeaponSettings,
    engine::reserve,
    reload::{STATE, engine, engine::Reading, fire_hold::FireHold, gate, tuning::Reload},
};

/// What the bindings hand the second half of the reload's input tick.
pub(crate) struct FinishInputs {
    /// The grab volume each hand grabbed this tick, by [`Hand::index`].
    pub grabs: [Option<GrabVolume>; 2],
    pub grips: [ButtonControl; 2],
    /// The reload action's press over the tick.
    pub reload_button: ButtonControl,
    /// Each hand's fire press for the gun it holds, over the tick, by [`Hand::index`]: in a
    /// vehicle seat a double tap of it on a dry gun drops the magazine.
    pub fire_presses: [ButtonControl; 2],
    /// The tick's length, real seconds: the player's taps, flicks, grips, and the rounds and the
    /// action in the player's hands.
    pub dt: f32,
    /// The tick's length, game seconds: a loose round carried as a body in the world.
    pub game_dt: f32,
}

/// The second half of the reload's input tick: eject, load, push, and work the action, and decide
/// which guns may fire. The copied finish facts are consumed after weapon ownership settles.
pub(crate) fn finish_tick(
    game: &GameTick<'_>,
    inputs: &FinishInputs,
    config: &WeaponSettings,
) -> FinishResult {
    let mut state = STATE.lock();
    let Some(tick) = state.tick else {
        state.stand_down();
        drop(state);
        gate::publish(None);
        return FinishResult {
            held: [None; 2],
            belt: None,
        };
    };
    let held = state.step(game, &tick, inputs, config);
    for hand in Hand::BOTH {
        let (before, after) = (state.status.fire_held[hand.index()], held[hand.index()]);
        if before != after {
            tracing::info!(
                target: "controllers",
                hand = ?hand,
                was = before.map_or("nothing", FireHold::label),
                now = after.map_or("nothing", FireHold::label),
                "reload: what holds the gun from firing changed"
            );
        }
    }
    state.status.fire_held = held;
    state.status.active = true;
    let belt = state.belt_finish(&tick);
    drop(state);
    let weapons = Hand::BOTH.map(|hand| tick.gun(hand).map(|(weapon, _)| weapon));
    gate::publish(Some(gate::Published {
        weapons: weapons.map(|w| w.map(|w| w.native)),
        self_cycling: weapons.map(|w| w.is_some()),
        held: held.map(|h| h.is_some()),
    }));
    FinishResult {
        held,
        belt: Some(belt),
    }
}

/// The reload's fire hold and copied post-step belt facts, not its persistent debug readout.
pub(crate) struct FinishResult {
    /// Why the reload keeps each hand's gun from firing, by [`Hand::index`].
    pub held: [Option<FireHold>; 2],
    belt: Option<BeltFinish>,
}

/// A same-input-tick offer of the belt reload motion: the dominant hand's gun, and with a gun in
/// each hand, each.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub struct BeltEligibility {
    sequence: u64,
    /// The hands offered the push, by [`Hand::index`].
    hands: [bool; 2],
    guns: [Option<GunOwner>; 2],
}

impl BeltEligibility {
    /// The offer, on input tick `sequence`, of the push to `hands` (by [`Hand::index`]) for
    /// `guns`.
    pub const fn new(sequence: u64, hands: [bool; 2], guns: [Option<GunOwner>; 2]) -> Self {
        Self {
            sequence,
            hands,
            guns,
        }
    }

    /// The row of `hand`'s push. Final claims and hand readiness can revoke the offer without
    /// another engine query.
    pub fn row(
        self,
        sequence: u64,
        hand: Hand,
        guns: [Option<GunOwner>; 2],
        ready: [bool; 2],
    ) -> Option<Row> {
        (self.sequence == sequence
            && self.hands[hand.index()]
            && self.guns == guns
            && ready[hand.index()])
        .then_some(Row {
            control: Control::Motion(hand),
            gesture: Gesture::Press,
            effect: Effect::Mod(ModAction::BeltReload),
        })
    }
}

/// The reload owner's final read, after all weapon actions, while matching gun claims prove life.
impl FinishResult {
    pub(crate) fn belt_eligibility(
        self,
        sequence: u64,
        config: &WeaponSettings,
        source_guns: [Option<GunOwner>; 2],
        guns: [Option<GunOwner>; 2],
    ) -> Option<BeltEligibility> {
        let finish = self.belt?;
        finish.eligibility_with(sequence, config, source_guns, guns, |address| {
            // SAFETY: the matching current firing grip or native pair owns this tick's weapon.
            let weapon = unsafe { &*address.as_ptr() };
            let reading = unsafe { engine::read(weapon) };
            if reading.exempt {
                return None;
            }
            Some((reading, unsafe { reserve(weapon) }))
        })
    }
}

#[derive(Debug, Copy, Clone)]
pub(super) struct BeltFinish {
    pub(super) sequence: Option<u64>,
    pub(super) dominant: Hand,
    /// Whether both hands hold guns of the tick, which offers each its own push.
    pub(super) dual: bool,
    /// Each hand's gun, by [`Hand::index`].
    pub(super) hands: [HandBelt; 2],
}

/// One hand's gun as the belt's offer reads it.
#[derive(Debug, Copy, Clone)]
pub(super) struct HandBelt {
    pub(super) weapon: Option<GamePtr<WeaponBase>>,
    pub(super) gate: BeltGate,
    pub(super) well: bool,
    pub(super) pouch: bool,
}

impl BeltFinish {
    pub(super) fn eligibility_with(
        self,
        sequence: u64,
        config: &WeaponSettings,
        source_guns: [Option<GunOwner>; 2],
        guns: [Option<GunOwner>; 2],
        mut read: impl FnMut(GamePtr<WeaponBase>) -> Option<(Reading, i32)>,
    ) -> Option<BeltEligibility> {
        if source_guns != guns
            || !config.weapons.reload.enabled
            || self.sequence != Some(sequence)
            || self.dominant != config.dominant
        {
            return None;
        }
        let reload = Reload::of(&config.weapons.reload);
        let hands = Hand::BOTH.map(|hand| {
            (hand == self.dominant || self.dual)
                && self.hand_eligible(hand, &reload, guns, &mut read)
        });
        hands
            .contains(&true)
            .then_some(BeltEligibility::new(sequence, hands, guns))
    }

    fn hand_eligible(
        &self,
        hand: Hand,
        reload: &Reload,
        guns: [Option<GunOwner>; 2],
        read: &mut impl FnMut(GamePtr<WeaponBase>) -> Option<(Reading, i32)>,
    ) -> bool {
        let belt = self.hands[hand.index()];
        let (Some(address), Some(current)) = (belt.weapon, guns[hand.index()]) else {
            return false;
        };
        if current.weapon != address
            || !matches!(current.role, GunHand::Grip | GunHand::NativePair(_))
            || !belt.well
            || !belt.pouch
        {
            return false;
        }
        let Some((reading, reserve)) = read(address) else {
            return false;
        };
        BeltGate {
            has_ammo: reading.unlimited || reserve > 0,
            can_belt: reading.out || reading.has_space(),
            ..belt.gate
        }
        .allows(reload)
    }
}

/// The exact non-motion gate shared by belt execution and its current offer.
#[derive(Debug, Copy, Clone)]
pub(super) struct BeltGate {
    pub(super) holding: bool,
    pub(super) extracting: bool,
    pub(super) blocked: bool,
    pub(super) since_draw_s: f32,
    pub(super) has_ammo: bool,
    pub(super) can_belt: bool,
}

impl BeltGate {
    pub(super) fn allows(self, reload: &Reload) -> bool {
        !self.holding
            && !self.extracting
            && !self.blocked
            && self.since_draw_s >= reload.belt.after_draw_s
            && self.has_ammo
            && self.can_belt
    }
}
