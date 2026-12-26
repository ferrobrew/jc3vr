//! The true reload: described in `docs/mod/input/reload.md`, with the engine side in
//! `docs/engine/gameplay/weapon-ammo-and-reload.md`.
//!
//! Under the controller scheme the game's own reloads of the weapons the mod reloads are stopped
//! ([`gate`]), and the player reloads by hand:
//!
//! - **Eject.** A tap of the reload button ejects the magazine of the driest gun in either hand
//!   (the dominant hand's on a tie), so a double tap ejects both ([`eject`]). The game drops the
//!   magazine as a prop from the gun, with the gun's velocity, and hides the magazine part. The
//!   magazine keeps the rounds left in it as an object in the world, to be picked up and seated
//!   again ([`loose`]).
//! - **Load.** The free hand takes a round from the universal pouch on the belt (a magazine, a
//!   shell, a rocket, or a pod, whatever the gun takes) and pushes it into the gun's well
//!   ([`insert`]). The well is the gun's own, from the wells table ([`wells`]), carried to the
//!   hand through the gun's measured placement ([`frames`]). A seated magazine reloads through the
//!   game's own reload, so the reserve, unlimited ammunition, the upgrades, and the HUD all follow
//!   the game's rules; a shell adds one round. A fresh magazine seats only once the well is empty.
//! - **Knock.** The fresh magazine in the hand, struck against the one still in the gun, knocks
//!   that one out through the eject's drop, with an impulse from the strike ([`knock`]).
//! - **Belt.** Pushing a gun's well down onto the pouch reloads it in one hand, swapping a magazine
//!   still in it, and works its action ([`belt`]).
//! - **Chamber.** A seated magazine chambers its first round, and the bolt and the pump cycle
//!   themselves ([`chamber`]). The code for an action worked by hand, a part that follows the
//!   hand through its travel ([`travel`]) drawn on a separate slide part or on the gun's own
//!   skeleton ([`render`], [`bones`]), stays, though no plan reaches it.
//! - **Two weapons.** With a gun in each hand, the reload acts on each hand's gun at once, each
//!   with its own weapon's plan, magazine, and chamber. With both hands full, no hand is free to
//!   take a round, so the reload button ejects and the belt push loads.
//!
//! What the reload remembers of a weapon, its chambers and its action, outlives the weapon's time
//! in the hands ([`records`]).
//!
//! What a weapon loads and how is its plan ([`plan`]). The minigun, the mounted guns, and the
//! special weapons keep the game's reload. With the reload off, every weapon does. A weapon armed
//! in a hand that keeps the game's reload is refilled through it once empty ([`native`]), since the
//! game's reload only reloads the wielded weapon.

mod action;
mod ammo;
mod begin;
pub mod belt;
mod bones;
mod casings;
pub mod chamber;
pub mod config;
mod cylinders;
mod deferred;
pub mod eject;
mod engine;
#[cfg(test)]
mod engine_tests;
mod extraction;
mod finish;
pub mod fire_hold;
pub mod frames;
pub(super) mod gate;
mod guide;
pub use guide::MEASURED;
mod infinite;
pub mod insert;
pub(crate) mod knock;
mod knocking;
pub mod loose;
pub(super) mod native;
pub mod plan;
mod pouch;
mod records;
mod render;
mod retained;
mod revolver;
pub(crate) mod serial;
pub mod shutdown;
mod steps;
pub mod travel;
pub mod tuning;
pub mod wells;
pub(crate) mod zones;

pub(crate) use ammo::protected_rounds;
pub use begin::pouch_note;
pub(super) use begin::{
    BeginInputs, StockedPouch, begin_tick, belt_marks, loose_models, stocked_pouch,
};
pub(crate) use begin::{BeltSpeedloader, belt_speedloaders};
pub use finish::BeltEligibility;
pub(super) use finish::{FinishInputs, FinishResult, finish_tick};
use glam::Vec3;
use jc3gi::equipment::weapon::WeaponBase;
use jc3vr_body::controllers::{
    body::rig::frames::Frames,
    grab::{GrabVolume, GripTarget},
    hands::pose::CockpitHand,
};
use jc3vr_core::{game_ptr::GamePtr, published::EventLog};
use jc3vr_input::frame::{Hand, Pose};
use parking_lot::Mutex;
use re_utilities::hook_library::HookLibrary;

use crate::controllers::weapons::{
    dual_wield::single::magazine::Dealt,
    inventory::engine::strong_to,
    reload::{
        belt::{BeltPush, PushStage},
        chamber::Chamber,
        eject::{DoubleTapDetector, TapDetector},
        engine::Reading,
        extraction::{DetachRequest, PendingDetach, Pull},
        fire_hold::FireHold,
        frames::GunFrame,
        insert::{Insertion, InsertionSource, ReadyCue, Well},
        knock::Knocks,
        plan::ReloadPlan,
        records::{RecordKey, Records, gun_entry},
        travel::ActionTravel,
        tuning::Reload,
    },
};

/// The reload's hooks, aggregated by [`crate::controllers::weapons::hook_library`].
pub(crate) fn hook_library() -> HookLibrary {
    engine::hook_library()
        .with_hook_library(loose::hook_library())
        .with_hook_library(bones::hook_library())
}

/// The reload's readout.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ReloadStatus {
    /// Whether the last input tick reloaded a weapon by hand.
    pub active: bool,
    /// The weapon of each hand's gun, by [`Hand::index`]; the game's dual-wield pair's is in both
    /// hands.
    pub weapons: [Option<WeaponReadout>; 2],
    pub insertion: Insertion,
    /// The hand holding a round, and the gun's hand it is for.
    pub insert_hands: Option<(Hand, Hand)>,
    /// Where the top of the round in a hand last was, in the cockpit frame: the point that enters
    /// the well first. It counts only while [`insert_hands`](Self::insert_hands) has a hand.
    pub round_top: Option<Vec3>,
    /// Each gun hand's belt push, by [`Hand::index`].
    pub belt: [PushStage; 2],
    /// Why each hand's gun may not fire, by [`Hand::index`].
    pub fire_held: [Option<FireHold>; 2],
    pub counts: ReloadCounts,
    /// Native serial magazine execution and the most recent refusal.
    pub serial: serial::SerialStatus,
    /// The most recent reload events, newest last.
    pub events: EventLog<String, 8>,
}

/// A hand's gun and its weapon as the last input tick saw them.
#[derive(Debug, Copy, Clone, PartialEq)]
pub struct WeaponReadout {
    /// The native weapon object, which tells the game's dual-wield pair's two readouts for one
    /// weapon.
    pub native: GamePtr<WeaponBase>,
    pub name_hash: u32,
    pub plan: ReloadPlan,
    /// Whether the plan's well came from the wells table.
    pub from_table: bool,
    pub magazine: i32,
    pub capacity: i32,
    pub reserve: i32,
    pub unlimited: bool,
    /// The game's magazine-out flag.
    pub out: bool,
    /// Whether the gun's well holds a round that has to leave before a fresh one seats.
    pub occupied: bool,
    /// The hand's gun's chamber.
    pub chamber: Chamber,
    /// The hand's gun's action on its travel.
    pub action: Option<ActionTravel>,
}

/// The reload's counters since the payload loaded.
#[derive(Debug, Copy, Clone, PartialEq, Eq, Default)]
pub struct ReloadCounts {
    pub ejects: u64,
    pub seats: u64,
    /// Magazines knocked out by a held one.
    pub knocks: u64,
    pub belt_reloads: u64,
    /// Slides caught at the rear.
    pub lock_backs: u64,
    pub empty_pouch: u64,
    /// Reload starts of the game's that the stop refused.
    pub refused: u64,
}

/// The hands the reload works mechanically, by [`Hand::index`]: a hand whose gun it holds from
/// firing, or that holds a round for a gun.
pub fn mechanical_hands() -> [bool; 2] {
    let state = STATE.lock();
    Hand::BOTH.map(|hand| {
        state.status.fire_held[hand.index()].is_some()
            || state
                .status
                .insert_hands
                .is_some_and(|(a, b)| a == hand || b == hand)
    })
}

pub fn status() -> ReloadStatus {
    let mut status = STATE.lock().status.clone();
    status.counts.refused = gate::refused();
    status.serial = serial::status();
    status
}

/// The hands participating in the current physical action, before ordinary release routing.
pub(super) fn action_hands() -> [bool; 2] {
    let mut state = STATE.lock();
    let Some(tick) = state.tick else {
        return [false; 2];
    };
    let working = Hand::BOTH.into_iter().any(|hand| {
        tick.gun(hand).is_some_and(|(weapon, gun)| {
            state.records.get(weapon.key).travels[gun.entry()].holds_release(weapon.plan.action)
        })
    });
    [working; 2]
}

/// The gun hands whose gun's action the other, free hand holds by its handle, by [`Hand::index`]:
/// a hand holding the slide or the bolt of the gun in the other hand. A pump is left out, since a
/// hand on a pump holds the foregrip, and the brace decides what its holding hand's release does.
pub(super) fn action_held_by_other() -> [bool; 2] {
    let mut state = STATE.lock();
    let Some(tick) = state.tick else {
        return [false; 2];
    };
    let free = state.free;
    Hand::BOTH.map(|hand| {
        free == Some(hand.other())
            && tick.gun(hand).is_some_and(|(weapon, gun)| {
                weapon.plan.action != chamber::ActionKind::Pump
                    && state.records.get(weapon.key).travels[gun.entry()]
                        .grip
                        .is_some()
            })
    })
}

/// Resolve direct magazine intent before ordinary nearest-target selection. An existing action
/// or foregrip remains held; an unheld brace or transfer cannot steal a magazine grip. A gun waiting
/// on its action offers its handle first ([`chamber::prefer_waiting_action`]).
pub(super) fn prioritize_extraction(targets: &mut Vec<GripTarget>, grips: [Option<Vec3>; 2]) {
    let waiting = {
        let mut state = STATE.lock();
        state.tick.map_or([false; 2], |tick| {
            Hand::BOTH.map(|worker| {
                tick.gun(worker.other()).is_some_and(|(weapon, gun)| {
                    steps::chambering(&weapon.plan)
                        && weapon.plan.action != chamber::ActionKind::Pump
                        && !weapon.reading.out
                        && weapon.reading.magazine_rounds() > 0
                        && state.records.get(weapon.key).chambers[gun.entry()] == Chamber::Empty
                })
            })
        })
    };
    chamber::prefer_waiting_action(targets, grips, waiting);
    let (pulling, action) = {
        let mut state = STATE.lock();
        let action = state.tick.and_then(|tick| {
            Hand::BOTH.into_iter().find_map(|hand| {
                let (weapon, gun) = tick.gun(hand)?;
                (weapon.plan.action != chamber::ActionKind::Pump
                    && state.records.get(weapon.key).travels[gun.entry()]
                        .grip
                        .is_some())
                .then_some(hand.other())
            })
        });
        (state.extraction_hand(), action)
    };
    if let Some(hand) = action {
        for target in targets
            .iter_mut()
            .filter(|t| t.volume == GrabVolume::WeaponAction && t.hand == Some(hand))
        {
            *target = target.held(hand);
        }
        targets.retain(|t| !t.for_hand(hand) || t.volume == GrabVolume::WeaponAction);
    }
    if let Some(hand) = pulling {
        for target in targets
            .iter_mut()
            .filter(|t| t.volume == GrabVolume::InsertedMagazine && t.hand == Some(hand))
        {
            *target = target.held(hand);
        }
        targets.retain(|t| !t.for_hand(hand) || t.volume == GrabVolume::InsertedMagazine);
    }
    extraction::prioritize(targets, grips);
}

/// Play the refusal's click, the dry-fire sound of the first gun of the weapon at `address`, for a
/// refusal that is not a gun's own (a full pouch). Returns whether it played.
///
/// # Safety
///
/// The game thread before the world update; the weapon is the local player's.
pub(crate) unsafe fn refusal_click(address: GamePtr<WeaponBase>) -> bool {
    unsafe { engine::play_refuse_sound(address, 0) }.is_some()
}

/// Cancel only physical magazine manipulation on a mode boundary. Other weapon holds remain.
/// The resumed input path must observe neutral grips before accepting a fresh magazine claim.
pub(crate) fn cancel_extraction_on_standdown() {
    let mut state = STATE.lock();
    state.cancel_extraction();
    state.cancel_ejects();
}

/// Stop acting: drop any round in hand, forget the tick, and hand the weapons back to the game.
pub(super) fn stand_down() {
    STATE.lock().stand_down();
    gate::publish(None);
    native::stand_down();
    render::clear();
    // SAFETY: the weapon handling stands down in the game stage, on the game thread before the
    // world update.
    unsafe { casings::release() };
}

/// The hand holding the gun, the well's mouth and the capture radius its round catches at, and
/// whether the well already holds a round, while the other hand holds a round for it.
pub(super) fn well(config: &Reload) -> Option<(Hand, Vec3, f32, bool)> {
    let state = STATE.lock();
    let (_, gun_hand) = state.status.insert_hands?;
    let tick = state.tick.as_ref()?;
    let (weapon, gun) = tick.gun(gun_hand)?;
    let well = gun.well?;
    Some((
        gun_hand,
        well.mouth,
        config.for_plan(&weapon.plan).capture_radius_m,
        weapon.occupied(),
    ))
}

/// The hand holding a round or pulling an inserted magazine, for occupancy and the overlay.
pub(super) fn holding_hand() -> Option<Hand> {
    let state = STATE.lock();
    state
        .status
        .insert_hands
        .map(|(hand, _)| hand)
        .or_else(|| state.extraction_hand())
}

/// The matrix to push for `part` of the weapon at `weapon` in place of `matrix`, from the late
/// update of the held gun's parts on the render thread: a slide held back or worked, or a magazine
/// part in the hand. `None` leaves the part as it is.
pub(crate) fn adjust_part(
    part: &jc3gi::equipment::weapon::ModelAttachementWeaponComponent,
    weapon: GamePtr<WeaponBase>,
    matrix: glam::Mat4,
    dtf: f32,
) -> Option<glam::Mat4> {
    render::adjust(part, weapon, matrix, dtf)
}

/// Place the casings a revolver's dumped cylinder drops for the frame being drawn.
///
/// # Safety
///
/// The game thread, outside the world update.
#[inline]
pub unsafe fn render_frame() {
    unsafe { casings::render_frame() };
}

/// The world matrix of the pouch magazine in the hand for the weapon at `weapon`, drawn with an
/// instance of its spare magazine model, at the render interpolation fraction `dtf`: the same
/// place the gun's own round part would be drawn in the hand.
pub(crate) fn held_round_matrix(weapon: GamePtr<WeaponBase>, dtf: f32) -> Option<glam::Mat4> {
    render::held_round_matrix(weapon, dtf)
}

/// A shot of `weapon` from `hand` that left `magazine` rounds, from the per-shot seam on the
/// weapon's thread.
pub(super) fn on_shot(weapon: GamePtr<WeaponBase>, hand: Hand, magazine: i32) {
    let total = if gate::tracks(weapon, hand) {
        let total = ammo::on_shot(weapon, hand.index(), magazine).unwrap_or(magazine);
        // SAFETY: the per-shot caller keeps this weapon live on its native update thread.
        unsafe { infinite::after_shot(weapon, total) }
    } else {
        magazine
    };
    if total != magazine {
        // SAFETY: the per-shot caller keeps this weapon live on its native update thread.
        unsafe { engine::set_shot_ammo(weapon, total) };
    }
    gate::on_shot(weapon, hand, total);
}

/// Whether the gun of `weapon` in `hand` is held from firing, from the ammunition check on the
/// weapon's thread.
pub(super) fn holds_fire(weapon: GamePtr<WeaponBase>, hand: Hand) -> bool {
    gate::holds_fire(weapon, hand)
        || (gate::tracks(weapon, hand) && ammo::holds_fire(weapon, hand.index()))
}

/// Preserve each chamber when an observed native pair is dealt to two single pistols.
///
/// # Safety
///
/// Both weapons must be live and owned on the input thread at the pair's native ammo allocation.
pub(crate) unsafe fn split_pair(pair: &WeaponBase, twin: &WeaponBase, tuned: i32) -> Option<Dealt> {
    let owner = unsafe { strong_to(twin) }?;
    ammo::split_pair(
        GamePtr::from_ref(pair),
        GamePtr::from_ref(twin),
        owner,
        twin.m_User[1] as usize,
        ammo::NativeAmmo {
            total: pair.m_MagazineAmmo,
            out: pair.m_WeaponIsWithoutMagazine,
        },
        tuned,
    )
}

/// Release native ammunition identities before the spawn system resets its objects.
pub(crate) fn on_pre_reset() {
    guide::clear();
    STATE.lock().records.on_pre_reset();
    ammo::on_pre_reset();
}

/// The native ammo check may see a magazine-less weapon as loaded only for a live owned chamber.
pub(super) fn chamber_without_magazine(weapon: GamePtr<WeaponBase>, hand: Hand) -> bool {
    gate::tracks(weapon, hand)
        && !holds_fire(weapon, hand)
        && ammo::active_snapshot(weapon).is_some_and(|ammo| ammo.out && ammo.chamber_rounds() > 0)
}

/// One input tick's view of the hands' guns.
#[derive(Debug, Copy, Clone, PartialEq)]
struct Tick {
    sequence: Option<u64>,
    /// The weapons the reload acts on, in the order of [`BeginInputs::weapons`]. A weapon the
    /// reload leaves to the game is not among them.
    weapons: [Option<WeaponTick>; 2],
    /// The dominant hand, whose gun a tap ejects when both guns are equally dry.
    dominant: Hand,
    /// Each hand's gun, by [`Hand::index`].
    guns: [Option<GunTick>; 2],
    /// The tick's hands, as tracked.
    hands: [Option<CockpitHand>; 2],
    world_scale: f32,
}

impl Tick {
    /// `hand`'s gun and the weapon it belongs to.
    fn gun(&self, hand: Hand) -> Option<(&WeaponTick, &GunTick)> {
        let gun = self.guns[hand.index()].as_ref()?;
        Some((self.weapons.get(gun.weapon)?.as_ref()?, gun))
    }

    /// The tick's weapon whose native object is `native`.
    fn weapon(&self, native: GamePtr<WeaponBase>) -> Option<&WeaponTick> {
        self.weapons.iter().flatten().find(|w| w.native == native)
    }

    /// The hands holding a gun of the tick's weapons, by [`Hand::index`].
    fn gun_hands(&self) -> [bool; 2] {
        self.guns.map(|g| g.is_some())
    }
}

/// One weapon of the tick.
#[derive(Debug, Copy, Clone, PartialEq)]
struct WeaponTick {
    /// The native weapon object.
    native: GamePtr<WeaponBase>,
    /// Whether this tick's observation adopted the active ammo partition.
    ammo_owned: bool,
    /// The weapon's record.
    key: RecordKey,
    plan: ReloadPlan,
    /// A revolver's cylinder that swings out on its crane, for a revolver whose skeleton has one.
    cylinder: Option<cylinders::CylinderTick>,
    from_table: bool,
    reading: Reading,
    reserve: i32,
}

impl WeaponTick {
    /// Whether a round for the weapon can be taken from the pouch.
    fn has_ammo(&self) -> bool {
        self.reading.unlimited || self.reserve > 0
    }

    /// Whether the gun's well holds a round that has to leave before a fresh one seats: a magazine
    /// still in, but for a one-round launcher's spent round (the UPU-210's empty cartridge, the
    /// Hydra's empty pod), which the fresh one replaces as it seats. A revolver's cylinder never
    /// does: a speedloader pushed onto it loads it whole, and the game's reload returns the rounds
    /// it held to the reserve.
    fn occupied(&self) -> bool {
        if let Some(cylinder) = self.cylinder {
            return !cylinder.takes_speedloader;
        }
        self.plan.load.well_occupied(self.reading.out)
            && !(self.plan.spent_round_replaced && self.reading.magazine_rounds() <= 0)
    }

    /// Whether a round seating now replaces a one-round launcher's spent round, whose count is
    /// discarded rather than returned to the reserve.
    fn replaces_spent(&self) -> bool {
        self.plan.spent_round_replaced && !self.occupied()
    }

    /// Whether the gun shows its round part on its own with no round in the hand: as its load
    /// does ([`LoadKind::part_shown`]), and for a one-round launcher only while it holds a round.
    ///
    /// [`LoadKind::part_shown`]: crate::controllers::weapons::reload::plan::LoadKind::part_shown
    fn part_shown(&self) -> bool {
        if self.plan.spent_round_replaced {
            !self.reading.out && self.reading.magazine_rounds() > 0
        } else {
            self.plan
                .load
                .part_shown(self.reading.out, self.reading.magazine)
        }
    }
}

/// One gun of the tick.
#[derive(Debug, Copy, Clone, PartialEq)]
struct GunTick {
    /// The weapon it belongs to, as an index into [`Tick::weapons`].
    weapon: usize,
    /// The gun's index within its weapon.
    index: usize,
    magazine: Option<serial::Identity>,
    /// Whether the gun is partway through a burst ([`engine::bursting`]).
    bursting: bool,
    wrist: Pose,
    frame: Option<GunFrame>,
    well: Option<Well>,
    /// The action's handle and the gun's rearward axis.
    handle: Option<(Vec3, Vec3)>,
}

impl GunTick {
    /// The gun's entry in its weapon's record.
    fn entry(&self) -> usize {
        gun_entry(self.index)
    }
}

struct State {
    status: ReloadStatus,
    tick: Option<Tick>,
    /// The belt pouch each gun hand's gun is pushed onto, by [`Hand::index`], cockpit frame.
    pouches: [Option<Vec3>; 2],
    /// The speedloader on each gun hand's belt pouch, by [`Hand::index`].
    speedloaders: [Option<BeltSpeedloader>; 2],
    /// Each gun hand's revolver cylinder, by [`Hand::index`], for a revolver whose skeleton
    /// carries its crane.
    cylinders: [Option<revolver::Cylinder>; 2],
    /// The belt pouches marked as ready for a push on the last tick, by gun hand.
    belt_rings: [Option<Vec3>; 2],
    /// The pouch on the tick it has a round to give.
    stocked_pouch: Option<StockedPouch>,
    /// Why the pouch is not a grab target this tick.
    pouch_refusal: Option<pouch::PouchRefusal>,
    free: Option<Hand>,
    /// The magazines in the world that fit the tick's gun, within reach.
    loose_seen: Vec<loose::Sighting>,
    /// The tick's transforms between the cockpit frame and the world, while a magazine is wanted.
    frames: Option<Frames>,
    /// The remembered weapons.
    records: Records,
    /// Each gun hand's measured gun relative to its wrist, and the weapon it belongs to.
    measured: [Option<(GamePtr<WeaponBase>, Pose)>; 2],
    extraction: Pull,
    pending_detach: Option<PendingDetach>,
    pending_ejects: [Option<DetachRequest>; 2],
    detach_generation: u64,
    extraction_blocks_belt: [bool; 2],
    extraction_needs_neutral: [bool; 2],
    insertion_source: InsertionSource,
    ready_cue: ReadyCue,
    tap: TapDetector,
    /// Each gun hand's fire press double tap, the seated magazine release, by [`Hand::index`].
    fire_taps: [DoubleTapDetector; 2],
    belts: [BeltPush; 2],
    /// Each hand's grip on the last tick, for its velocity.
    last_grips: [Option<Vec3>; 2],
    /// The weapon of each hand's gun as of the last tick, by [`Hand::index`], and the seconds since
    /// either changed.
    drawn: Option<[Option<GamePtr<WeaponBase>>; 2]>,
    since_draw_s: f32,
    /// The tactical knock's tip, strikes, and pending impulse.
    knocks: Knocks,
}

static STATE: Mutex<State> = Mutex::new(State {
    status: ReloadStatus {
        active: false,
        weapons: [None; 2],
        insertion: Insertion::new(),
        insert_hands: None,
        round_top: None,
        belt: [PushStage::Outside; 2],
        fire_held: [None; 2],
        counts: ReloadCounts {
            ejects: 0,
            seats: 0,
            knocks: 0,
            belt_reloads: 0,
            lock_backs: 0,
            empty_pouch: 0,
            refused: 0,
        },
        serial: serial::SerialStatus::new(),
        events: EventLog::new(),
    },
    tick: None,
    pouches: [None; 2],
    speedloaders: [None; 2],
    cylinders: [None; 2],
    belt_rings: [None; 2],
    stocked_pouch: None,
    pouch_refusal: None,
    free: None,
    loose_seen: Vec::new(),
    frames: None,
    records: Records::new(),
    measured: [None; 2],
    extraction: Pull::new(),
    pending_detach: None,
    pending_ejects: [None; 2],
    detach_generation: 0,
    extraction_blocks_belt: [false; 2],
    extraction_needs_neutral: [false; 2],
    insertion_source: InsertionSource::Pouch,
    ready_cue: ReadyCue::new(),
    tap: TapDetector::new(),
    fire_taps: [DoubleTapDetector::new(); 2],
    belts: [BeltPush::new(); 2],
    last_grips: [None; 2],
    drawn: None,
    since_draw_s: 0.0,
    knocks: Knocks::new(),
});
