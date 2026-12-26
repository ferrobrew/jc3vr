//! The hands' moves at the sockets, and letting go of a held weapon: the table takes each move,
//! the reconcile makes the game follow, and this keeps what the move looks like across input
//! ticks ([`crate::controllers::weapons::hold::dock`] has the pure parts).
//!
//! - A draw off a socket ([`draw`]) is a draw for the loadout table at once; the gun then slides
//!   from where it sat on the socket into the hand. Its pose on the socket's bone is measured at
//!   each draw and kept per weapon and socket, so that a dock can slide it back to where it sits.
//! - A dock onto a socket ([`dock`]) slides the gun from the hand onto the socket first, and the
//!   table takes the dock when the slide ends, so the gun stays in the hand (and held back from
//!   firing) while it slides. A gun never drawn off that socket docks at once, without the slide.
//! - An attracted dock ([`attract`]) is a dock a release made from outside the socket's reach: the
//!   gun travels onto the socket over a time set by the distance, toward where it sat at its last
//!   draw, or with no draw, toward where its grip goes there.
//! - A dock of the wielded weapon that arrives while the character's animation forbids holstering
//!   (a run's start or stop) keeps the gun on the socket, held from firing, and the table takes the
//!   dock once the animation allows it ([`dock::arrival`]). A gun never drawn off that socket
//!   slides to where its grip goes there to wait. Only a fresh grip press, which takes the gun
//!   back, or the gun leaving the hand ends the wait.
//!
//! [`dock::arrival`]: crate::controllers::weapons::hold::dock::arrival
//! - A let-go ([`let_go`]) drops the weapon with the motion the body's one release gives what a
//!   hand lets go of ([`release`]), and tells the table.
//!
//! Each hand has its own slide and its own grip watch, so the two hands draw, dock, and let go at
//! once. The rigid grip reads a hand's slide in the placement detour ([`snap_view`]) to place the
//! gun's attach bone between the socket and the hand.

mod moves;
#[cfg(test)]
mod release_tests;
mod watch;

use glam::Vec3;
use jc3gi::equipment::weapon::WeaponBase;
use jc3vr_body::controllers::{
    held::{SnapStart, SnapView},
    intent,
    physics::tuning::PHYSICS,
    telemetry,
};
use jc3vr_core::{game_ptr::GamePtr, game_tick::GameTick};
use jc3vr_input::{
    frame::{Hand, Pose},
    motion,
};
use jc3vr_view::recorder::{events, events::EventKind};
use parking_lot::Mutex;

use crate::controllers::{
    loadout::{Socket, grab, live},
    weapons::{
        engine::slot_of,
        hold,
        hold::{
            act::{
                moves::{
                    draw_off, drop_from, finish_dock, gun_sound, holster_gate, provisional_offset,
                    start_dock, waiting_offset,
                },
                watch::Watch,
            },
            dock,
            dock::{
                Arrival, DockWait, DrawRearm, HolsterGate, ReleaseIntent, Snap, SnapFrom, SnapKind,
                draw_blocked,
            },
            equip::{DockRefusal, Thrown},
            layout,
            release_diagnostics::{ReleaseRecord, ReleaseStatus},
            tuning::HOLD,
        },
        inventory::sockets,
        sounds::GunSound,
    },
};

/// The moves' readout.
#[derive(Debug, Copy, Clone, PartialEq, Default)]
pub struct DockStatus {
    /// Each hand's snap under way, and which way it moves the gun, by [`Hand::index`].
    pub snapping: [Option<SnapKind>; 2],
    /// Whether each hand's grip holds its gun, by [`Hand::index`].
    pub grip_holds: [bool; 2],
    pub draws: u64,
    pub docks: u64,
    pub drops: u64,
    /// The last requested speed, metres per second, when the native setter returned success.
    pub last_throw_mps: Option<f32>,
    /// Only the latest release attempt is retained; all native identifiers are copied values.
    pub releases: ReleaseStatus,
}

pub fn status() -> DockStatus {
    let state = STATE.lock();
    DockStatus {
        snapping: state.snaps.map(|s| s.map(|(snap, _)| snap.kind)),
        grip_holds: state.watches.map(|w| w.release.armed().is_some()),
        ..state.status
    }
}

/// Draw the weapon on `socket` into `hand`, sliding it off the socket over `snap_s` seconds.
pub(crate) fn draw(
    game: &GameTick<'_>,
    hand: Hand,
    socket: Socket,
    snap_s: f32,
) -> Result<(), DockRefusal> {
    if draw_blocked(docking()[hand.index()], false) || !draw_ready(hand) {
        return Err(DockRefusal::NotDone);
    }
    let result = draw_off(game, hand, socket);
    let mut state = STATE.lock();
    match result {
        Ok(seat) => {
            state.status.draws += 1;
            state.intents[hand.index()] = None;
            state.slide_out(seat, hand, snap_s);
            state.watches[hand.index()].pending = true;
            drop(state);
            // SAFETY: the hand holds the drawn weapon, and its slot or the carry set keeps it
            // alive; the game thread, before the world update.
            unsafe { gun_sound(seat.weapon, GunSound::Draw) };
            tracing::info!(
                target: "controllers",
                hand = hand.label(),
                socket = socket.label(),
                "hold: drew the weapon off the {} into the {} hand",
                socket.label(),
                hand.label()
            );
            Ok(())
        }
        Err(refusal) => {
            drop(state);
            hold::refused(refusal);
            Err(refusal)
        }
    }
}

/// Dock the weapon `hand` holds on `socket`, sliding it there over `snap_s` seconds first when its
/// pose there is known.
pub(crate) fn dock(
    game: &GameTick<'_>,
    hand: Hand,
    socket: Socket,
    snap_s: f32,
) -> Result<(), DockRefusal> {
    let object = start_dock(game, hand, socket).inspect_err(|&refusal| hold::refused(refusal))?;
    dock_started(game, hand, socket, object, snap_s)
}

/// [`dock`] the weapon at `object`, which [`start_dock`] found `hand` can dock on `socket`. A
/// weapon never drawn off that socket docks at once, unless the animation forbids holstering it
/// now: it then slides to where its grip goes on the socket and waits there ([`waiting_offset`]).
fn dock_started(
    game: &GameTick<'_>,
    hand: Hand,
    socket: Socket,
    object: GamePtr<WeaponBase>,
    snap_s: f32,
) -> Result<(), DockRefusal> {
    let mut state = STATE.lock();
    state.watches[hand.index()].release.disarm();
    state.watches[hand.index()].since_s = None;
    if state.slide_back(object, socket, hand, snap_s) {
        return Ok(());
    }
    drop(state);
    if matches!(holster_gate(game, object), HolsterGate::Closed { .. })
        // SAFETY: the table holds the weapon in the hand, and a slot or the carry set keeps it
        // alive.
        && let Some(offset) = unsafe { waiting_offset(game, object, socket) }
        && STATE
            .lock()
            .slide_onto(object, socket, hand, offset, snap_s)
    {
        return Ok(());
    }
    finish_dock(game, hand, socket, object)
}

/// Dock the weapon `hand` let go of on `socket`, whose attraction caught it outside the socket's
/// reach ([`crate::controllers::weapons::docks::attract`]): the gun travels from the hand onto the
/// socket over `travel_s` seconds, and the table takes the dock when it arrives. A gun with no
/// pose there from a draw travels to `toward` (where its grip goes, in the world) at the
/// orientation it left the hand with, and takes the socket's own placement on arrival.
pub(crate) fn attract(
    game: &GameTick<'_>,
    hand: Hand,
    socket: Socket,
    toward: Vec3,
    travel_s: f32,
) -> Result<(), DockRefusal> {
    let result = start_dock(game, hand, socket);
    let object = match result {
        Ok(object) => object,
        Err(refusal) => {
            hold::refused(refusal);
            return Err(refusal);
        }
    };
    // SAFETY: the table holds the weapon in the hand, and a slot or the carry set keeps it alive.
    let provisional = unsafe { provisional_offset(game, object, socket, toward) };
    let mut state = STATE.lock();
    state.watches[hand.index()].release.disarm();
    state.watches[hand.index()].since_s = None;
    if state.slide_back(object, socket, hand, travel_s)
        || provisional
            .is_some_and(|offset| state.slide_onto(object, socket, hand, offset, travel_s))
    {
        return Ok(());
    }
    drop(state);
    finish_dock(game, hand, socket, object)
}

/// Let the weapon `hand` holds fall, with the hand's motion capped at `max_speed_mps`.
pub(crate) fn let_go(
    game: &GameTick<'_>,
    hand: Hand,
    max_speed_mps: f32,
) -> Result<Thrown, DockRefusal> {
    let mut diagnostic = ReleaseRecord::new(hand, max_speed_mps);
    let result = drop_from(game, hand, max_speed_mps, &mut diagnostic);
    diagnostic.refusal = result.as_ref().err().copied();
    let mut state = STATE.lock();
    state.status.releases.record(diagnostic);
    let release = state.status.releases.latest;
    if let Some(record) = release {
        events::note_with(|| EventKind::GunRelease(Box::new(record.event())));
        if let Some(thrown) = record.thrown() {
            telemetry::note_throw(thrown);
        }
    }
    match result {
        Ok(thrown) => {
            state.intents[hand.index()] = None;
            state.status.drops += 1;
            state.status.last_throw_mps = thrown.set.then(|| thrown.linear.length());
            drop(state);
            tracing::info!(
                target: "controllers",
                hand = hand.label(),
                speed_mps = thrown.linear.length(),
                set_by_the_mod = thrown.set,
                release = ?release,
                "hold: let go of the weapon in the {} hand",
                hand.label()
            );
            Ok(thrown)
        }
        Err(refusal) => {
            drop(state);
            hold::refused(refusal);
            Err(refusal)
        }
    }
}

/// Whether the weapon at `object` docks on a socket at all: any weapon with a slot, the heavy
/// weapons too, which the inventory keeps beyond the slots.
///
/// # Safety
///
/// `object` must be a live weapon, on the game thread before the world update.
pub(crate) unsafe fn dockable(object: GamePtr<WeaponBase>) -> bool {
    // SAFETY: forwarded from the caller.
    unsafe { slot_of(&*object.as_ptr()) }.is_some()
}

/// Slide the gun of `weapon` in `hand` into the hand from `from`, its pose in the world before the
/// hand took it, over `snap_s` seconds. Nothing slides for a zero or bad time.
pub(crate) fn slide_in(weapon: GamePtr<WeaponBase>, hand: Hand, from: Pose, snap_s: f32) {
    if !(snap_s.is_finite() && snap_s > 0.0) {
        return;
    }
    STATE.lock().start_snap(
        hand,
        Snap::new(SnapKind::Draw, weapon, hand, SnapFrom::World(from), snap_s),
        Finish::Nothing,
    );
}

/// `hand` took the gun by a grab: with the grip holding guns, its grip holds this one once it is
/// seen held.
pub(crate) fn arm(hand: Hand) {
    let mut state = STATE.lock();
    state.intents[hand.index()] = None;
    state.watches[hand.index()].pending = true;
}

pub(crate) fn pending_release(hand: Hand) -> Option<ReleaseIntent> {
    STATE.lock().intents[hand.index()]
}

pub(crate) fn intend_release(hand: Hand, weapon: GamePtr<WeaponBase>, socket: Option<Socket>) {
    let mut state = STATE.lock();
    if state.intents[hand.index()].is_none_or(|intent| intent.weapon != weapon) {
        state.intents[hand.index()] = Some(ReleaseIntent::new(weapon, socket));
    }
}

/// End the release of `hand`'s weapon with the weapon kept in the hand: a dock the animation holds
/// back that has no place on the socket to wait at. The grip holds the weapon again once it closes
/// on it ([`ReleaseWatch::latch_press`]), rather than the release letting it fall.
///
/// [`ReleaseWatch::latch_press`]: crate::controllers::weapons::hold::dock::ReleaseWatch::latch_press
pub(crate) fn keep_in_hand(hand: Hand) {
    STATE.lock().intents[hand.index()] = None;
}

pub(crate) fn retry_release(hand: Hand, closed: bool, near: bool, dt: f32) -> bool {
    let mut state = STATE.lock();
    // A dock under way carries the weapon onto the intended socket whatever the hand does next.
    let intended = state.intents[hand.index()].and_then(|intent| intent.socket);
    let committed = state.snaps[hand.index()].is_some_and(|(snap, finish)| {
        snap.kind == SnapKind::Holster
            && intended.is_some_and(|socket| finish == Finish::Dock(socket))
    });
    let Some(intent) = &mut state.intents[hand.index()] else {
        return false;
    };
    if !intent.step(live::in_hand(hand), closed, near, committed, dt) {
        if closed {
            state.call_off(hand, "the grip closed on the gun again");
        }
        state.intents[hand.index()] = None;
        return false;
    }
    if intent.socket.is_none()
        && state.snaps[hand.index()].is_some_and(|(snap, _)| snap.kind == SnapKind::Holster)
    {
        state.call_off(hand, "the release no longer docks it");
    }
    state.snaps[hand.index()].is_none()
}

/// Fold in one input tick of the grips, by [`Hand::index`]: returns, by hand, whether the hand's
/// grip opened on the weapon the table has in it: one it took by a grab, or one it closed on after
/// it came into the hand some other way ([`ReleaseWatch::latch_press`]).
///
/// On the first tick after the release stood down ([`cancel_releases`], [`clear`]), a hand still
/// holding a gun reads its controller's grip as it is ([`physical_grips`]), since `grips` stays
/// open for a grip held through the stand-down until the hand opens: closed, the hand keeps the
/// gun until the grip opens, and then lets go of it; open, it puts the gun back on a socket of the
/// body ([`stow`]), lets it fall when none takes it, and keeps it when one would but cannot now
/// ([`StowFallback`]). The hold ends with the grip, even when the grip opened while the release
/// stood down (the debug panel, the pause menu, a tracking loss).
pub(crate) fn release_tick(
    game: &GameTick<'_>,
    grips: [bool; 2],
    action_hands: [bool; 2],
) -> [bool; 2] {
    let held = Hand::BOTH.map(live::in_hand);
    let now_s = motion::latest_time();
    let physical = physical_grips();
    let outcomes = {
        let mut state = STATE.lock();
        Hand::BOTH.map(|hand| {
            state.watches[hand.index()].observe(
                hand,
                held[hand.index()],
                GripReading { grips, physical },
                action_hands,
                now_s,
            )
        })
    };
    Hand::BOTH.map(|hand| match outcomes[hand.index()] {
        GripRelease::Kept => false,
        GripRelease::LetGo => true,
        GripRelease::Stow => {
            let stowed = stow(game, hand);
            match stowed.map_err(stow_fallback) {
                Ok(socket) => tracing::info!(
                    target: "controllers",
                    hand = hand.label(),
                    socket = socket.label(),
                    "hold: the {} hand's grip opened while the release stood down; its weapon went back on the {}",
                    hand.label(),
                    socket.label()
                ),
                Err((refusal, StowFallback::Fall)) => {
                    tracing::info!(
                        target: "controllers",
                        hand = hand.label(),
                        %refusal,
                        "hold: the {} hand's grip opened while the release stood down, and no socket takes its weapon; it falls",
                        hand.label()
                    );
                    // A refusal is logged by the let-go.
                    if let Some(object) = live::in_hand(hand) {
                        intend_release(hand, object, None);
                    }
                    let _ = let_go(game, hand, PHYSICS.get().release.max_hand_mps);
                }
                Err((refusal, StowFallback::Keep)) => tracing::info!(
                    target: "controllers",
                    hand = hand.label(),
                    %refusal,
                    "hold: the {} hand's grip opened while the release stood down; its weapon waits briefly for the socket, then retries the drop",
                    hand.label()
                ),
            }
            false
        }
    })
}

/// Cancel grip-release intent while its input route is inactive, without stopping snap motion.
/// The next [`release_tick`] reads each hand's grip afresh.
pub(crate) fn cancel_releases() {
    let mut state = STATE.lock();
    state.intents = [None; 2];
    state.watches.iter_mut().for_each(Watch::stand_down);
}

/// Whether each controller's grip holds its hand's gun on the latest frame, by [`Hand::index`],
/// unmasked by the bindings' wait for a returning hand's controls to rest
/// ([`intent::grip_holds_now`]); `None` for a grip not known.
fn physical_grips() -> [Option<bool>; 2] {
    Hand::BOTH.map(intent::grip_holds_now)
}

/// Whether each controller's grip is pressed on the latest frame, by [`Hand::index`]
/// ([`intent::grip_pressed_now`]); `None` for a grip not known. A release in progress (a dock's
/// slide or an attracted weapon's travel) is called off only by a press: on a force-sensing grip
/// the fingers stay round the handle for a few frames after the press lets go, and reading those
/// as a hold would call off every release made with a slow-opening hand, dropping the weapon.
pub(crate) fn pressed_grips() -> [Option<bool>; 2] {
    Hand::BOTH.map(intent::grip_pressed_now)
}

/// One tick's grips, by [`Hand::index`].
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
struct GripReading {
    /// The grips as a hold reads them, masked for a returning hand until its controls rest.
    grips: [bool; 2],
    /// The controllers' grips as they are, `None` where not known ([`physical_grips`]).
    physical: [Option<bool>; 2],
}

/// Put the gun `hand` holds back on a socket of the body that takes it: the one it was last drawn
/// off when that one is free ([`stow_socket`]), sliding there as a dock does. Returns the socket.
fn stow(game: &GameTick<'_>, hand: Hand) -> Result<Socket, DockRefusal> {
    let snapshot = live::snapshot_now().ok_or(DockRefusal::NoTable)?;
    let object = live::in_hand(hand).ok_or(DockRefusal::NothingHeld)?;
    let remembered = STATE
        .lock()
        .offsets
        .iter()
        .rev()
        .find(|(weapon, _, _)| *weapon == object)
        .map(|&(_, socket, _)| socket);
    let socket = stow_socket(remembered, |socket| grab::fits(&snapshot, hand, socket))
        .ok_or(DockRefusal::DoesNotFit)?;
    // The refusals are the caller's to log.
    intend_release(hand, object, Some(socket));
    let object = start_dock(game, hand, socket)?;
    dock_started(game, hand, socket, object, HOLD.get().hold.snap_s)?;
    Ok(socket)
}

/// The socket a stowed gun goes back on: `remembered`, the one it was last drawn off, when it
/// `fits`, else the first socket that does.
fn stow_socket(remembered: Option<Socket>, fits: impl Fn(Socket) -> bool) -> Option<Socket> {
    remembered
        .filter(|&socket| fits(socket))
        .or_else(|| Socket::ALL.into_iter().find(|&socket| fits(socket)))
}

/// What becomes of a gun whose stow was refused for `refusal`.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
enum StowFallback {
    /// No socket of the body takes it: it falls.
    Fall,
    /// A socket would take it but cannot now (the animation forbids holstering, and the socket has
    /// no place to hold the gun until it allows it), or there is nothing to stow: the hand keeps
    /// it, and the grip holds it again once it closes on it ([`ReleaseWatch::latch_press`]).
    Keep,
}

/// How a refused stow ends ([`StowFallback`]), with the refusal.
fn stow_fallback(refusal: DockRefusal) -> (DockRefusal, StowFallback) {
    let fallback = match refusal {
        DockRefusal::DoesNotFit => StowFallback::Fall,
        _ => StowFallback::Keep,
    };
    (refusal, fallback)
}

/// What one tick of a hand's grip does to the gun the hand holds.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
enum GripRelease {
    /// The hand keeps it.
    Kept,
    /// The grip opened on it: it is let go of, docking on a socket under the hand.
    LetGo,
    /// The grip opened while the release stood down: it goes back on a socket of the body.
    Stow,
}

/// Which hands' guns a dock's snap is moving onto their sockets, which holds them back from firing,
/// by [`Hand::index`].
pub fn docking() -> [bool; 2] {
    STATE.lock().snaps.map(|s| {
        s.is_some_and(|(snap, finish)| snap.kind == SnapKind::Holster && finish != Finish::Nothing)
    })
}

/// The snap of `weapon`'s gun in `hand`, for the rigid grip.
pub fn snap_view(weapon: GamePtr<WeaponBase>, hand: Hand) -> Option<SnapView> {
    let (snap, _) = STATE.lock().snaps[hand.index()]?;
    if snap.weapon != weapon {
        return None;
    }
    let start = match snap.from {
        SnapFrom::Dock { bone, offset } => SnapStart::Dock {
            dock: layout::dock_bone(bone)?,
            offset,
        },
        SnapFrom::World(pose) => SnapStart::World(pose),
    };
    Some(SnapView {
        start,
        toward_hand: snap.toward_hand(),
    })
}

pub(crate) fn draw_ready(hand: Hand) -> bool {
    !STATE.lock().draw_rearm.blocked(hand)
}

/// Whether a grip press took `hand`'s gun back from a dock on this tick: the press is the hand's,
/// not a grab of the socket the gun was on its way to, so it neither docks nor draws there again.
pub(crate) fn recalled(hand: Hand) -> bool {
    STATE.lock().recalled[hand.index()]
}

/// Advance each hand's snap by `dt` seconds: a dock whose slide has arrived docks the weapon, or
/// keeps it on the socket while the animation forbids holstering ([`dock::arrival`]), and a snap
/// whose weapon left its hand is dropped.
pub(crate) fn tick(game: &GameTick<'_>, dt: f32) {
    {
        let mut state = STATE.lock();
        state.docked_this_tick.clear();
        state.recalled = [false; 2];
    }
    STATE.lock().draw_rearm.observe(physical_grips());
    let pressed = pressed_grips();
    for hand in Hand::BOTH {
        let arrived = {
            let mut state = STATE.lock();
            if let Some(intent) = state.intents[hand.index()] {
                let pressed = pressed[hand.index()] == Some(true);
                if live::in_hand(hand) != Some(intent.weapon) || pressed {
                    state.intents[hand.index()] = None;
                    if pressed && state.snaps[hand.index()].is_some() {
                        state.recalled[hand.index()] = true;
                        state.call_off(hand, "a grip press took the gun back");
                    } else {
                        state.call_off(hand, "the gun left the hand");
                    }
                }
            }
            let Some((snap, finish)) = &mut state.snaps[hand.index()] else {
                continue;
            };
            if live::in_hand(hand) != Some(snap.weapon) {
                state.call_off(hand, "the gun left the hand");
                continue;
            }
            snap.advance(dt);
            if !snap.done() {
                continue;
            }
            let arrived = (*snap, *finish);
            if arrived.1 == Finish::Nothing {
                state.snaps[hand.index()] = None;
            }
            arrived
        };
        if let (snap, Finish::Dock(socket)) = arrived {
            arrive(game, hand, socket, snap.weapon, dt);
        }
    }
}

/// A dock's slide of `weapon` from `hand` onto `socket` has arrived: the table takes the dock, or,
/// while the animation forbids holstering, the gun stays on the socket and waits. The wait is said
/// once when it begins, with the body's state, and once when it ends, with how long it took.
fn arrive(game: &GameTick<'_>, hand: Hand, socket: Socket, weapon: GamePtr<WeaponBase>, dt: f32) {
    let gate = holster_gate(game, weapon);
    let arrival = dock::arrival(&mut STATE.lock().waits[hand.index()], gate, dt);
    match arrival {
        Arrival::Wait { began: false } => {}
        Arrival::Wait { began: true } => {
            let HolsterGate::Closed { rule_state } = gate else {
                return;
            };
            tracing::info!(
                target: "controllers",
                hand = hand.label(),
                socket = socket.label(),
                rule_state = %state_label(rule_state),
                "hold: the animation forbids holstering; the {} holds the weapon from the {} hand until it allows it",
                socket.label(),
                hand.label()
            );
        }
        Arrival::Dock { waited } => {
            STATE.lock().snaps[hand.index()] = None;
            let docked = finish_dock(game, hand, socket, weapon);
            if let Some(wait) = waited {
                let HolsterGate::Open { rule_state } = gate else {
                    return;
                };
                tracing::info!(
                    target: "controllers",
                    hand = hand.label(),
                    socket = socket.label(),
                    waited_s = wait.waited_s(),
                    rule_state = %state_label(wait.rule_state),
                    allowed_in = %state_label(rule_state),
                    docked = docked.is_ok(),
                    "hold: the {} waited {:.2} s for the animation to allow holstering the weapon from the {} hand",
                    socket.label(),
                    wait.waited_s(),
                    hand.label()
                );
            }
        }
    }
}

/// A body rule state for the log: its name's hash, which the tracking recording's body-state events
/// name.
fn state_label(rule_state: Option<u32>) -> String {
    rule_state.map_or_else(|| "none".to_owned(), |state| format!("{state:#010x}"))
}

/// Stop the snaps and the grip watches. The next [`release_tick`] reads each hand's grip afresh,
/// as after [`cancel_releases`].
pub(crate) fn clear() {
    let mut state = STATE.lock();
    for hand in Hand::BOTH {
        state.call_off(hand, "the weapon handling stood down");
    }
    state.intents = [None; 2];
    state.recalled = [false; 2];
    state.draw_rearm = DrawRearm::new();
    state.watches.iter_mut().for_each(Watch::stand_down);
}

/// The most weapons' poses on their sockets kept.
const MAX_OFFSETS: usize = 8;

/// What the end of a snap does.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
enum Finish {
    /// Dock the weapon on this socket.
    Dock(Socket),
    /// Nothing: a draw's or a take's snap.
    Nothing,
}

/// Where a drawn weapon sat on its socket.
#[derive(Debug, Copy, Clone, PartialEq)]
struct Seat {
    weapon: GamePtr<WeaponBase>,
    socket: Socket,
    /// The first gun's pose on the socket's bone, in the skeleton's model space.
    offset: Option<Pose>,
}

struct State {
    /// Each hand's snap and what its end does, by [`Hand::index`].
    snaps: [Option<(Snap, Finish)>; 2],
    /// Each hand's dock that has arrived on its socket and waits for the animation to allow
    /// holstering, by [`Hand::index`]; its snap stays in [`Self::snaps`], arrived.
    waits: [Option<DockWait>; 2],
    /// Each hand whose dock a grip press called off on this tick, by [`Hand::index`] ([`recalled`]).
    recalled: [bool; 2],
    /// Each weapon's gun pose on a socket's bone, from its last draw off it: weapon, socket, pose.
    offsets: Vec<(GamePtr<WeaponBase>, Socket, Pose)>,
    watches: [Watch; 2],
    intents: [Option<ReleaseIntent>; 2],
    docked_this_tick: Vec<GamePtr<WeaponBase>>,
    draw_rearm: DrawRearm,
    status: DockStatus,
}

impl State {
    /// Start `hand`'s snap, ending whatever snap it had.
    fn start_snap(&mut self, hand: Hand, snap: Snap, finish: Finish) {
        self.call_off(hand, "another move took the hand");
        self.snaps[hand.index()] = Some((snap, finish));
    }

    /// End `hand`'s snap before its end, for `why`, saying so when it was a dock waiting for the
    /// animation.
    fn call_off(&mut self, hand: Hand, why: &str) {
        let snap = self.snaps[hand.index()].take();
        let Some(wait) = self.waits[hand.index()].take() else {
            return;
        };
        let socket = match snap {
            Some((_, Finish::Dock(socket))) => socket.label(),
            _ => "socket",
        };
        tracing::info!(
            target: "controllers",
            hand = hand.label(),
            socket,
            waited_s = wait.waited_s(),
            rule_state = %state_label(wait.rule_state),
            why,
            "hold: the {socket} stopped holding the weapon from the {} hand for the animation: {why}",
            hand.label()
        );
    }

    /// Start a draw's snap of `seat`'s gun off its socket into `hand`, remembering how it sat there
    /// for its dock.
    fn slide_out(&mut self, seat: Seat, hand: Hand, snap_s: f32) {
        let Some(offset) = seat.offset else {
            return;
        };
        self.remember(seat.weapon, seat.socket, offset);
        if snap_s > 0.0 {
            self.start_snap(
                hand,
                Snap::new(
                    SnapKind::Draw,
                    seat.weapon,
                    hand,
                    SnapFrom::Dock {
                        bone: sockets::bone(seat.socket) as u32,
                        offset,
                    },
                    snap_s,
                ),
                Finish::Nothing,
            );
        }
    }

    /// Start a dock's snap of `weapon`'s gun from `hand` onto `socket`, when the gun's pose there
    /// is known. Returns whether it started.
    fn slide_back(
        &mut self,
        weapon: GamePtr<WeaponBase>,
        socket: Socket,
        hand: Hand,
        snap_s: f32,
    ) -> bool {
        let Some(offset) = self.offset_of(weapon, socket).filter(|_| snap_s > 0.0) else {
            return false;
        };
        self.start_snap(
            hand,
            Snap::new(
                SnapKind::Holster,
                weapon,
                hand,
                SnapFrom::Dock {
                    bone: sockets::bone(socket) as u32,
                    offset,
                },
                snap_s,
            ),
            Finish::Dock(socket),
        );
        true
    }

    /// Start a dock's snap of `weapon`'s gun from `hand` onto `socket` toward `offset` on the
    /// socket's bone, a pose not measured from a draw and so not remembered. Returns whether it
    /// started.
    fn slide_onto(
        &mut self,
        weapon: GamePtr<WeaponBase>,
        socket: Socket,
        hand: Hand,
        offset: Pose,
        snap_s: f32,
    ) -> bool {
        if snap_s.is_nan() || snap_s <= 0.0 {
            return false;
        }
        self.start_snap(
            hand,
            Snap::new(
                SnapKind::Holster,
                weapon,
                hand,
                SnapFrom::Dock {
                    bone: sockets::bone(socket) as u32,
                    offset,
                },
                snap_s,
            ),
            Finish::Dock(socket),
        );
        true
    }

    fn remember(&mut self, weapon: GamePtr<WeaponBase>, socket: Socket, offset: Pose) {
        self.offsets
            .retain(|&(w, s, _)| !(w == weapon && s == socket));
        if self.offsets.len() >= MAX_OFFSETS {
            self.offsets.remove(0);
        }
        self.offsets.push((weapon, socket, offset));
    }

    fn offset_of(&self, weapon: GamePtr<WeaponBase>, socket: Socket) -> Option<Pose> {
        self.offsets
            .iter()
            .find(|&&(w, s, _)| w == weapon && s == socket)
            .map(|&(_, _, offset)| offset)
    }
}

static STATE: Mutex<State> = Mutex::new(State {
    snaps: [None; 2],
    waits: [None; 2],
    recalled: [false; 2],
    offsets: Vec::new(),
    watches: [Watch::new(); 2],
    intents: [None; 2],
    docked_this_tick: Vec::new(),
    draw_rearm: DrawRearm::new(),
    status: DockStatus {
        snapping: [None; 2],
        grip_holds: [false; 2],
        draws: 0,
        docks: 0,
        drops: 0,
        last_throw_mps: None,
        releases: ReleaseStatus::EMPTY,
    },
});
