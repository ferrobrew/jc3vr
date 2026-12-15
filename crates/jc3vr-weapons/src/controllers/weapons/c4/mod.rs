//! C4 by hand: the charge thrown from the chest pouch, and the detonation from the detonator held
//! in the hand, with the engine side on [`PlantedExplosiveWeapon`] and [`PlantedExplosive`].
//!
//! A grip press at the C4 pouch primes a charge in whichever hand grabbed it, and opening the
//! fingers ([`crate::controllers::weapons::opening`]) throws it with that hand's velocity; it
//! sticks where it lands. The game's own C4 weapon does the
//! work, driven directly rather than through its planting mode (which equips the weapon, aims a
//! placement ghost with the camera, and places the charge at the aimed surface with an animation):
//!
//! - Before the weapon's serial update, the stage asks it to prime
//!   ([`PlantedExplosiveWeapon::PrimeExplosive`]), which spawns the charge as the game's planting
//!   does. Priming moves the weapon to its wielding state; the state it had is put back, so the
//!   weapon still reads as holstered to everything else.
//! - While the charge is held, the weapon's attachment update places its in-hand model and its
//!   transform at the hand instead of the character's right-hand bone.
//! - Once the grip opens and the charge's physics body exists, the weapon makes it live
//!   ([`PlantedExplosiveWeapon::Fire_Projectile`]), which counts it among the placed charges, and
//!   the charge is then dropped from the hand ([`PlantedExplosive::DropExplosive`]): the path the
//!   game takes for a charge placed under the parachute, from the hand instead of the right-hand
//!   bone. Its body then takes the motion a gun's let-go gives a gun
//!   ([`crate::controllers::weapons::grenade::throw_release`]), linear and angular, through the
//!   same owned-body setter. The base explosive's collision handler sticks it to what it hits.
//!
//! The selected explosive is never touched: the throw does not need the C4 weapon selected or
//! equipped. A charge is refused while as many are placed as may be
//! ([`PlantedExplosiveWeapon::CanPlantExplosive`]), while the game does not allow planting
//! ([`Inventory::GetAnimationAllowsPlantingExplosives`]), and while the game's own planting holds
//! the weapon. When the throw stops acting, a held charge is taken back
//! ([`PlantedExplosiveWeapon::DespawnPrimedExplosive`]); priming consumes nothing, so nothing is
//! refunded. A held charge pressed back onto the pouch
//! ([`crate::controllers::weapons::pouch_return`]) is taken back the same way: a primed charge is
//! not yet among the placed ones, so it holds no place against the limit, the detonation does not
//! count it, and once removed nothing can detonate it.
//!
//! A charge already placed is taken back by closing a free hand on it ([`placed`]): it is swapped
//! for a primed charge in that hand, which is then held as one from the pouch is.
//!
//! The detonator is held in a hand like a gun and its trigger detonates ([`detonator`]): a grab at
//! the pouch with no charge left to give hands it over, and opening the hand puts it back on the
//! chest. The trigger of the hand holding a charge detonates the placed charges
//! too, the charge staying in the hand. A charge once thrown or stuck leaves its hand free: of the
//! C4, only a charge still held and the drawn detonator fill a hand. Detonation goes
//! through the game's own detonate input ([`WeaponInput::E_INPUT_DETONATE_EXPLOSIVES`]): a
//! detonator press with charges placed raises it for the weapon's serial update, which detonates
//! every placed charge as the game's own detonation does, until the weapon starts the detonation or
//! the request times out. The charges of a detonation that has started stay placed until they go
//! off (the detonate act schedules them partway through its animation and each then runs down its
//! own timer), and a press then has nothing new to detonate, so it buzzes rather than queueing a
//! second request that could catch a charge placed just after. The stick click's
//! `DETONATE_EXPLOSIVE` reaches the same input through the game's own hold rule.
//!
//! A held charge pressed onto a surface sticks there instead of being thrown ([`stick`]): it is
//! made live the same way, and placed just off the surface and pushed onto it, so that its own
//! collision sticks it. The surface the charge is coming to is marked where it would stick
//! ([`preview`]).
//!
//! The weapon wheel's explosives put the game in its planting mode, whose plant input the
//! controller layout leaves unbound. A free hand takes the charge instead ([`wheel`]): the
//! planting mode is left with the game's own holster ([`Character::HolsterWeapon`]), and once it
//! has ended the charge comes into that hand as one from the pouch does. A charge from the wheel
//! and one from the pouch are then the same charge.
//!
//! Every step is felt: a primed charge pulses its hand, a thrown one pulses the hand it leaves, a
//! grab the game refuses buzzes the grabbing hand (and is logged at info level), a detonator press
//! clicks both hands (or buzzes its own with nothing to detonate), and a detonation the weapon
//! starts, from either source, pulses both hands.
//!
//! [`Inventory::GetAnimationAllowsPlantingExplosives`]: jc3gi::character::inventory::Inventory::GetAnimationAllowsPlantingExplosives
//! [`Character::HolsterWeapon`]: jc3gi::character::character::Character::HolsterWeapon
//! [`placed`]: mod@placed

mod act;
pub mod detonator;
pub mod placed;
pub mod stage;
pub mod stick;
pub mod tuning;
mod weapon;
pub mod wheel;

use std::time::Instant;

use glam::Vec3;
use jc3gi::character::character::Character;
use jc3vr_body::controllers::{
    haptics, intent::controls::ButtonControl, physics::local_player::LocalPlayer,
};
use jc3vr_core::{game_tick::GameTick, published::EventLog};
use jc3vr_input::{
    frame::{Hand, Pose},
    haptics::cues::Event,
    motion,
};
use parking_lot::Mutex;
use re_utilities::hook_library::HookLibrary;

use crate::controllers::{
    loadout::{ObjectAddress, contents::HeldCharge, live},
    weapons::{
        c4::{
            act::Act,
            detonator::{Detonator, DetonatorStep},
            placed::PlacedState,
            stage::{InputEvent, Outcome, Stage},
            stick as stick_by_hand,
            stick::StickAt,
            tuning::{C4, C4Tuning, CHARGE_CENTRE_M},
            weapon::slot_c4,
            wheel::{WheelHands, WheelStep},
        },
        engine,
        grenade::{Release, throw_release},
        in_hand, pouch_return,
    },
};

/// The C4 handling's hooks, aggregated by [`crate::controllers::weapons::hook_library`].
pub(super) fn hook_library() -> HookLibrary {
    HookLibrary::new().with_hook_library(weapon::hook_library())
}

/// One reported step of a throw, for the debug UI.
#[derive(Debug, Copy, Clone, PartialEq)]
pub struct C4Event {
    pub hand: Option<Hand>,
    pub outcome: Outcome,
}

/// What asked for a detonation.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum DetonationSource {
    /// The detonator's trigger.
    Detonator,
    /// The game's own detonate input: the stick click's `DETONATE_EXPLOSIVE`, held.
    GameInput,
}

impl DetonationSource {
    pub const fn label(self) -> &'static str {
        match self {
            DetonationSource::Detonator => "detonator",
            DetonationSource::GameInput => "detonate button",
        }
    }
}

/// A detonation the weapon started, or a request it did not act on.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub struct Detonation {
    pub source: DetonationSource,
    /// Whether the weapon started it; `false` for a request that timed out.
    pub started: bool,
    /// How many charges were placed when it started or timed out.
    pub charges: i32,
}

/// The C4 handling's readout.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct C4Status {
    pub stage: Stage,
    /// Whether the C4 weapon's update ran for the local player since the payload loaded.
    pub weapon_seen: bool,
    /// The placed charges, and the most that may be placed, at the weapon's last update.
    pub charges: Option<(i32, i32)>,
    /// The game's permissions to plant and to detonate, at the weapon's last update.
    pub may_plant: bool,
    pub may_detonate: bool,
    /// Whether the weapon is in the game's own planting mode.
    pub planting_mode: bool,
    /// The last release's velocity relative to the character, world axes, metres per second.
    pub last_release: Option<Vec3>,
    pub primed: u64,
    pub thrown: u64,
    /// Charges pressed onto a surface by hand, of the thrown ones, and how many of those onto an
    /// object rather than the world's geometry.
    pub stuck: u64,
    pub stuck_on_objects: u64,
    /// Charges pressed back onto the pouch.
    pub returned: u64,
    /// Trigger presses of the hand holding a charge, each detonating the placed charges.
    pub held_presses: u64,
    /// The hand holding the detonator.
    pub detonator: Option<Hand>,
    /// Detonator presses, and of those the ones with nothing to detonate: no charges placed, or
    /// the last detonation's still going off.
    pub detonator_presses: u64,
    pub idle_presses: u64,
    /// Placed charges taken back into a hand.
    pub taken: u64,
    /// The most recent throw steps, newest last.
    pub events: EventLog<C4Event, 6>,
    /// Whether a detonation request waits for the weapon.
    pub detonation_pending: bool,
    /// Whether the last detonation's charges are still live: it started, and they have neither all
    /// gone off nor outlasted the tuning's
    /// [`in_flight_s`](crate::controllers::weapons::c4::tuning::DetonationTuning::in_flight_s).
    pub detonation_in_flight: bool,
    pub detonations: u64,
    pub last_detonation: Option<Detonation>,
}

pub fn status() -> C4Status {
    STATE.lock().status.clone()
}

/// Whether the C4 pouch has a charge to give: fewer charges are placed than may be, as the weapon's
/// last update read it, or it has not been read yet.
pub(crate) fn in_stock() -> bool {
    STATE.lock().in_stock()
}

/// Whether the C4 pouch has anything to give: a charge while any remain, and the detonator once
/// none do, unless a hand already holds it. A pouch with nothing to give is not offered.
pub(crate) fn pouch_offered() -> bool {
    let state = STATE.lock();
    state.in_stock() || state.detonator.hand().is_none()
}

/// The hand holding the detonator.
pub(crate) fn detonator_hand() -> Option<Hand> {
    STATE.lock().detonator.hand()
}

/// The placed charges at the weapon's last update, or `None` before it ran.
pub fn charges() -> Option<i32> {
    STATE.lock().status.charges.map(|(live, _)| live)
}

/// The placed charges and the most that may be placed at once, at the weapon's last update, or
/// `None` before it ran.
pub fn placed() -> Option<(i32, i32)> {
    STATE.lock().status.charges
}

/// Remove `owner`'s placed charges without detonating them, through the weapon's own removal
/// ([`PlantedExplosiveWeapon::RemoveAllExplosives`]), the one the game runs when a mission resets
/// or a character is disabled. A charge held in a hand is primed, not placed, so it stays. Returns
/// how many were removed, or `None` when `owner` has no C4 weapon.
///
/// # Safety
///
/// `owner` must be the live local player character, on the game thread before the world update.
pub(crate) unsafe fn remove_placed(owner: &mut Character) -> Option<i32> {
    let weapon = unsafe { slot_c4(owner) }?;
    let removed = unsafe { weapon.NumActiveExplosives() };
    unsafe { weapon.RemoveAllExplosives() };
    let (live, max) = unsafe { (weapon.NumActiveExplosives(), weapon.MaxActiveExplosives()) };
    STATE.lock().status.charges = Some((live, max));
    Some(removed - live)
}

/// The C4 throw that belongs to `hand`: its primed charge when one is in the hand.
pub(crate) fn charge_of(hand: Hand) -> Option<HeldCharge> {
    let state = STATE.lock();
    state.stage.hand().filter(|&owner| owner == hand)?;
    Some(
        match state.primed.filter(|_| state.stage.charge_in_hand()) {
            Some(charge) => HeldCharge::Primed(charge),
            None => HeldCharge::Asked,
        },
    )
}

/// The charge a hand holds, for the loadout table: the throw's primed charge in its hand.
pub(crate) fn held() -> Option<(Hand, usize)> {
    let state = STATE.lock();
    let hand = state
        .stage
        .hand()
        .filter(|_| state.stage.charge_in_hand())?;
    Some((hand, state.primed?))
}

/// The charge each hand holds that could go back into the pouch, by its address: a primed charge
/// the hand has not let go of.
pub fn returnable() -> [Option<usize>; 2] {
    let state = STATE.lock();
    let mut out = [None; 2];
    if let Stage::Held {
        hand,
        release: None,
    } = state.stage
    {
        out[hand.index()] = state.primed;
    }
    out
}

/// Pass the held charge from the other hand to `to`, as a held grenade or a gun is passed: the
/// loadout table moves the charge first, and the throw then belongs to `to`, reading its motion
/// from now. `false`, with nothing changed, when the other hand holds no charge or the table
/// refuses the move.
pub(crate) fn hand_over(to: Hand) -> bool {
    let Some((_, object)) = held().filter(|&(hand, _)| hand == to.other()) else {
        return false;
    };
    let Some(object) = ObjectAddress::from_address(object) else {
        return false;
    };
    if !live::hand_over(to, object) {
        return false;
    }
    let mut state = STATE.lock();
    state.stage = stage::on_input(state.stage, InputEvent::HandOver(to));
    state.held_since_s = motion::latest_time();
    state.preview = None;
    state.status.stage = state.stage;
    tracing::info!(target: "controllers", hand = to.label(), "c4: the charge passed to the other hand");
    true
}

/// The hands that threw or pressed on a charge since the last call, by [`Hand::index`].
pub(crate) fn take_thrown() -> [bool; 2] {
    std::mem::take(&mut STATE.lock().thrown)
}

/// The hand holding a charge that may be pressed onto a surface now, with the hand's grip in the
/// world: the charge is held, has been out of the pouch long enough, and the hand has not opened.
pub(crate) fn stick_candidate(tuning: &C4Tuning) -> Option<(Hand, Pose)> {
    let state = STATE.lock();
    let Stage::Held { hand, release } = state.stage else {
        return None;
    };
    let held_s = state.held_since?.elapsed().as_secs_f32();
    stick_by_hand::may_stick(held_s, release.is_some(), &tuning.stick)
        .then(|| state.grips[hand.index()].map(|grip| (hand, grip)))
        .flatten()
}

/// The surface the held charge is coming to, where it would stick if pressed on: the hand and the
/// contact, from the last aim update.
pub(crate) fn preview() -> Option<(Hand, stick_by_hand::Contact)> {
    STATE.lock().preview
}

/// Note whether the held charge is clear of every surface: a charge taken off a surface sticks to
/// none until it has been.
pub(crate) fn note_clearance(clear: bool) {
    if clear {
        STATE.lock().placed.from_surface = false;
    }
}

/// Note the surface the held charge is coming to.
pub(crate) fn publish_preview(preview: Option<(Hand, stick_by_hand::Contact)>) {
    STATE.lock().preview = preview;
}

/// Press the charge `hand` holds onto a surface: the next weapon update places it at `at` and
/// pushes it on, as a release that throws it would. Nothing happens if the hand no longer holds a
/// charge it has not let go of, or holds one taken off a surface that has not yet been clear of
/// every surface.
pub(crate) fn press(hand: Hand, at: StickAt) {
    let mut state = STATE.lock();
    if state.stage
        != (Stage::Held {
            hand,
            release: None,
        })
        || state.placed.from_surface
    {
        return;
    }
    state.stage = stage::on_input(
        state.stage,
        InputEvent::Release(
            hand,
            Release {
                velocity: at.push,
                angular: Vec3::ZERO,
            },
        ),
    );
    state.status.stage = state.stage;
    state.stick = Some(at);
    tracing::info!(target: "controllers", ?hand, on_object = at.on_object, "c4: pressed the charge onto a surface");
}

/// What the input tick hands the throw.
pub(super) struct TickInputs {
    /// Whether the throw may act this tick: the control mode lets the pouches give and take, and the
    /// hands are active.
    pub acting: bool,
    /// The hand that grabbed the C4 pouch this tick.
    pub(crate) pouch_grab: Option<Hand>,
    /// Each hand's trigger over the tick, indexed by [`Hand::index`]: the trigger of the hand holding
    /// a charge or the detonator detonates.
    pub triggers: [ButtonControl; 2],
    /// The hand that grabbed a placed charge this tick.
    pub(crate) placed_grab: Option<Hand>,
    /// The hands whose fingers opened this tick, indexed by [`Hand::index`].
    pub opened: [bool; 2],
    /// The hands holding nothing, by [`Hand::index`], for a charge from the weapon wheel.
    pub free: [bool; 2],
    /// The dominant hand, which takes a charge from the weapon wheel when it is free.
    pub dominant: Hand,
}

/// The input tick's half of the throw: fold the grab and the release into the stage.
pub(super) fn input_tick(game: &GameTick<'_>, inputs: &TickInputs, tuning: &C4Tuning) {
    if !inputs.acting {
        stand_down();
        // SAFETY: the game stage runs on the game thread before the world update.
        unsafe { detonator::release_model() };
        return;
    }
    let mut state = STATE.lock();
    let mut pulses = Vec::new();
    match state.detonator.step(inputs.opened, inputs.triggers) {
        Some(DetonatorStep::Detonate(hand)) => pulses.push(state.press_detonator(hand)),
        Some(DetonatorStep::Returned(hand)) => {
            tracing::info!(target: "controllers", hand = hand.label(), "c4: the detonator went back on the chest");
            pulses.push((hand, Event::PouchReturn));
        }
        None => {}
    }
    if let Some(hand) = inputs.pouch_grab {
        if state.in_stock() {
            state.stage = stage::on_input(state.stage, InputEvent::Grab(hand));
        } else {
            state.detonator.take(hand, inputs.triggers[hand.index()]);
            tracing::info!(target: "controllers", hand = hand.label(), "c4: no charge left in the pouch, so the detonator came out");
        }
    }
    // The trigger of the hand holding a charge detonates the placed charges at once, the charge
    // staying in the hand: the game's own detonate act shows the detonator in the hand while it
    // plays and puts it away. A hand opening on the same tick throws the charge instead.
    if let Stage::Held {
        hand,
        release: None,
    } = state.stage
        && inputs.triggers[hand.index()].pressed
        && !inputs.opened[hand.index()]
    {
        state.status.held_presses += 1;
        // Only the charges on the weapon's placed list count: whether the game's own count of its
        // live charges includes the one primed in the hand is unverified.
        if state.placed.charges.is_empty() {
            state.status.idle_presses += 1;
            tracing::info!(target: "controllers", hand = hand.label(), "c4: the trigger pressed on a held charge with none placed");
            pulses.push((hand, Event::DetonatorEmpty));
        } else {
            pulses.push(state.press_detonator(hand));
        }
    }
    if let Some(hand) = inputs.placed_grab
        && !state.grab_placed(hand)
    {
        tracing::info!(
            target: "controllers",
            hand = hand.label(),
            stage = state.stage.label(),
            "c4: the placed charge is not taken: the throw is busy, or the charge was not offered"
        );
    }
    let mut returned = None;
    for (hand, pressed) in Hand::BOTH.into_iter().zip(pouch_return::take_charges()) {
        let before = state.stage;
        if pressed {
            state.stage = stage::on_input(before, InputEvent::Return(hand));
        }
        if state.stage != before {
            state.status.returned += 1;
            state.preview = None;
            returned = Some(hand);
            tracing::info!(target: "controllers", hand = hand.label(), "c4: put the charge back into the pouch");
        }
    }
    let planting = state.status.planting_mode;
    let hands = WheelHands {
        free: inputs.free,
        dominant: inputs.dominant,
    };
    match state.step_wheel(hands, Instant::now()) {
        WheelStep::Leave(hand) => {
            drop(state);
            if let Some(mut owner) = LocalPlayer::get(game) {
                engine::holster(&mut owner);
            }
            tracing::info!(
                target: "controllers",
                hand = hand.label(),
                "c4: the weapon wheel's explosives leave the planting mode for a charge in the hand"
            );
            state = STATE.lock();
        }
        WheelStep::Take(_) | WheelStep::Wait => {}
        WheelStep::Drop => {
            tracing::info!(
                target: "controllers",
                planting,
                "c4: the weapon wheel's charge is not taken: no hand is free, or the planting mode did not end"
            );
        }
    }
    if let Some(hand) = state.stage.hand()
        && inputs.opened[hand.index()]
    {
        // Without a tracked sample of the throw, the charge is dropped where it is rather than kept
        // in a hand that has opened.
        let release = state.grips[hand.index()].map_or(Release::REST, |grip| {
            let point = in_hand::held_matrix(grip, hold_local(hand, tuning))
                .transform_point3(CHARGE_CENTRE_M);
            throw_release(
                hand,
                point,
                state.held_since_s.unwrap_or(f64::INFINITY),
                "c4",
                None,
            )
        });
        state.stage = stage::on_input(state.stage, InputEvent::Release(hand, release));
        state.status.last_release = Some(release.velocity);
        tracing::info!(
            target: "controllers",
            hand = hand.label(),
            speed_mps = release.velocity.length(),
            "c4: the fingers opened, and the charge leaves the hand"
        );
    }
    state.status.stage = state.stage;
    state.status.detonator = state.detonator.hand();
    let held = state
        .detonator_drawn_in()
        .and_then(|hand| state.grips[hand.index()].map(|grip| (hand, grip)));
    drop(state);
    detonator::place_model(game, held);
    pulses.extend(returned.map(|hand| (hand, Event::PouchReturn)));
    for (hand, event) in pulses {
        if event == Event::DetonatorPress {
            haptics::play_hands(Hand::BOTH, event);
        } else {
            haptics::play(hand, event);
        }
    }
}

/// Stop the throw: a held charge is taken back at the weapon's next update, a grab not yet served
/// is forgotten, and the detonator goes back on the chest. A detonation request stands: it was
/// asked for before the stop.
pub(crate) fn stand_down() {
    STATE.lock().stand_down();
}

/// Cancel only work owned by a hand whose input is unavailable, including a pending wheel charge.
pub fn input_unavailable(unavailable: [bool; 2]) {
    STATE.lock().input_unavailable(unavailable);
}

/// Note the controllers' grips in the world for the weapon's updates: where a held charge sits and
/// where a throw leaves from. `None` for a hand the aim update did not compose.
pub fn observe_hands(grips: [Option<Pose>; 2]) {
    let mut state = STATE.lock();
    state.grips = grips;
    // Without the hands, no surface is probed.
    if grips == [None; 2] {
        state.preview = None;
    }
}

/// A started detonation whose charges are still live.
#[derive(Debug, Copy, Clone, PartialEq)]
struct InFlight {
    /// The fewest charges live since it started: its own charges that have not gone off yet.
    lowest: i32,
    /// How long it has been in flight, seconds.
    elapsed_s: f32,
}

impl InFlight {
    /// A detonation that started with `live` charges placed, or `None` when there were none to set
    /// off.
    fn start(live: i32) -> Option<Self> {
        (live > 0).then_some(Self {
            lowest: live,
            elapsed_s: 0.0,
        })
    }

    /// The detonation after a weapon update that read `live` charges, `dt` seconds on: over once
    /// they have all gone off, once the count rises (a charge placed since is not part of it, and
    /// a press should set it off), or once it has outlasted the tuning's
    /// [`in_flight_s`](crate::controllers::weapons::c4::tuning::DetonationTuning::in_flight_s).
    fn step(self, live: i32, dt: f32) -> Option<Self> {
        let elapsed_s = self.elapsed_s + if dt.is_finite() { dt.max(0.0) } else { 0.0 };
        let in_flight_s = C4.get().detonation.in_flight_s;
        (live > 0 && live <= self.lowest && elapsed_s < in_flight_s).then_some(Self {
            lowest: live,
            elapsed_s,
        })
    }
}

/// A detonation request waiting for the weapon.
#[derive(Debug, Copy, Clone, PartialEq)]
struct PendingDetonation {
    source: DetonationSource,
    remaining_s: f32,
}

struct State {
    stage: Stage,
    /// The primed charge in the throw's hand, as the weapon's last update left it.
    primed: Option<usize>,
    /// The hands that threw or pressed on a charge since the last read, by [`Hand::index`].
    thrown: [bool; 2],
    status: C4Status,
    /// The controllers' grips in the world, from the last aim update.
    grips: [Option<Pose>; 2],
    detonation: Option<PendingDetonation>,
    /// Whether the weapon had started a detonation on its last update.
    was_detonating: bool,
    /// The started detonation whose charges are still live.
    in_flight: Option<InFlight>,
    /// When the held charge came out of the pouch.
    held_since: Option<Instant>,
    /// The same moment in display time, from which its throw reads the hand's motion.
    held_since_s: Option<f64>,
    /// Where a charge pressed onto a surface leaves from, until it is placed.
    stick: Option<StickAt>,
    /// The surface the held charge is coming to, with its hand.
    preview: Option<(Hand, stick_by_hand::Contact)>,
    /// The hand a charge from the weapon wheel is for, and when the planting mode was left for it.
    wheel: Option<WheelRequest>,
    /// The placed charges, and a take of one into a hand.
    placed: PlacedState,
    detonator: Detonator,
    /// The detonate act the last detonator press asked for, from the press until the act has played
    /// and the request is settled.
    act: Option<Act>,
}

#[derive(Clone, Copy)]
enum WheelRequest {
    Pending { hand: Hand, since: Instant },
    Cancelled,
}

impl State {
    fn in_stock(&self) -> bool {
        self.status.charges.is_none_or(|(live, max)| live < max)
    }

    /// The hand the one detonator is drawn in: the hand holding it, or while the game plays the
    /// detonate act for a press, the hand that pressed.
    fn detonator_drawn_in(&self) -> Option<Hand> {
        self.detonator
            .hand()
            .or_else(|| self.act.filter(|act| act.playing()).map(|act| act.hand))
    }

    /// A press of the detonator's trigger in `hand`: with charges placed and none already going
    /// off, ask the weapon to detonate them; otherwise nothing new can go off. Returns the pulse
    /// to play.
    fn press_detonator(&mut self, hand: Hand) -> (Hand, Event) {
        let charges = self.status.charges.map_or(0, |(live, _)| live).max(0);
        let in_flight = self.in_flight.is_some();
        self.status.detonator_presses += 1;
        // The game starts the detonate act only while its permission holds, which it withholds
        // while dead, ragdolling, staggered, or on a live wire; a request then expires unseen.
        if charges > 0 && !in_flight && !self.status.may_detonate {
            self.status.idle_presses += 1;
            tracing::info!(target: "controllers", charges, hand = hand.label(), "c4: the game does not allow detonating now");
            return (hand, Event::PouchRefused);
        }
        if charges > 0 && !in_flight {
            tracing::info!(target: "controllers", charges, hand = hand.label(), "c4: the detonator detonates");
            self.act = Some(Act::asked_by(hand));
            self.detonation = Some(PendingDetonation {
                source: DetonationSource::Detonator,
                remaining_s: C4.get().detonation.timeout_s,
            });
            self.status.detonation_pending = true;
            return (hand, Event::DetonatorPress);
        }
        self.status.idle_presses += 1;
        if in_flight {
            tracing::info!(target: "controllers", charges, "c4: the detonator pressed while the last detonation's charges are going off");
        } else {
            tracing::info!(target: "controllers", "c4: the detonator pressed with no charges placed");
        }
        (hand, Event::DetonatorEmpty)
    }

    fn stand_down(&mut self) {
        self.stage = stage::on_input(self.stage, InputEvent::StandDown);
        self.status.stage = self.stage;
        self.wheel = None;
        self.preview = None;
        self.detonator.put_back();
        self.status.detonator = None;
    }

    fn input_unavailable(&mut self, unavailable: [bool; 2]) {
        if self
            .stage
            .hand()
            .is_some_and(|hand| unavailable[hand.index()])
        {
            self.stage = stage::on_input(self.stage, InputEvent::StandDown);
            self.status.stage = self.stage;
            self.preview = None;
        }
        if matches!(self.wheel, Some(WheelRequest::Pending { hand, .. }) if unavailable[hand.index()])
        {
            self.wheel = Some(WheelRequest::Cancelled);
        }
        if self
            .detonator
            .hand()
            .is_some_and(|hand| unavailable[hand.index()])
        {
            self.detonator.put_back();
            self.status.detonator = None;
        }
    }

    fn step_wheel(&mut self, hands: WheelHands, now: Instant) -> WheelStep {
        let pending = match self.wheel {
            Some(WheelRequest::Cancelled) => {
                if !self.status.planting_mode {
                    self.wheel = None;
                }
                return WheelStep::Wait;
            }
            Some(WheelRequest::Pending { hand, since }) => {
                Some((hand, now.saturating_duration_since(since).as_secs_f32()))
            }
            None => None,
        };
        let step = wheel::step(
            self.status.planting_mode,
            self.stage,
            pending,
            hands,
            C4.get().wheel.leave_timeout_s,
        );
        match step {
            WheelStep::Leave(hand) => self.wheel = Some(WheelRequest::Pending { hand, since: now }),
            WheelStep::Take(hand) => {
                self.wheel = None;
                self.stage = stage::on_input(self.stage, InputEvent::Grab(hand));
            }
            WheelStep::Drop => self.wheel = None,
            WheelStep::Wait => {}
        }
        self.status.stage = self.stage;
        step
    }
}

#[cfg(test)]
mod input_tests;

static STATE: Mutex<State> = Mutex::new(State {
    stage: Stage::Idle,
    primed: None,
    thrown: [false; 2],
    status: C4Status {
        stage: Stage::Idle,
        weapon_seen: false,
        charges: None,
        may_plant: false,
        may_detonate: false,
        planting_mode: false,
        last_release: None,
        primed: 0,
        thrown: 0,
        stuck: 0,
        stuck_on_objects: 0,
        returned: 0,
        held_presses: 0,
        detonator: None,
        detonator_presses: 0,
        idle_presses: 0,
        taken: 0,
        events: EventLog::new(),
        detonation_pending: false,
        detonation_in_flight: false,
        detonations: 0,
        last_detonation: None,
    },
    grips: [None; 2],
    detonation: None,
    was_detonating: false,
    in_flight: None,
    held_since: None,
    held_since_s: None,
    stick: None,
    preview: None,
    wheel: None,
    placed: PlacedState::NEW,
    detonator: Detonator::NONE,
    act: None,
});

/// The held charge's in-hand model in `hand`'s grip frame.
pub(crate) fn hold_local(hand: Hand, tuning: &C4Tuning) -> Pose {
    tuning.hold.in_hand(hand)
}

#[cfg(test)]
mod tests;
