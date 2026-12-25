//! The grapple snatch: the empty grapple hand pulls a thing out of reach into itself. The design is
//! in `docs/mod/grapple/snatch.md`, the engine side in "Weapons and the grapple" in
//! `docs/engine/gameplay/grapple-pipeline.md`.
//!
//! The grapple's aim sees weapons lying in the world through a patch scoped to the grapple's pass
//! of the aim ray ([`jc3vr_body::controllers::aim::grapple_weapons`]), which also publishes what
//! the aim hit, and the steal notes the guns in characters' hands and holsters out to the snatch's
//! range ([`jc3vr_weapons::controllers::weapons::hold::steal`]). On each input tick:
//!
//! 1. [`targets`] offers the grip one remote target ([`GrabVolume::Snatch`], ranked
//!    [`Tier::Remote`](jc3vr_body::controllers::grab::Tier::Remote), taken only when nothing at all
//!    is in reach) for the empty grapple hand on foot, with the hook free and the grapple button up
//!    ([`target`]): the weapon, loose object, or car door under the grapple's aim, or the weapon or
//!    loose object lying in the world or gun in a character's hands or holster nearest the aim's
//!    line within its cone and in sight.
//! 2. [`finish_tick`] acts on the grip's grab of it, which arms the snatch on that target. A yank
//!    of the hand back along its aim at the grip edge while the grip is held fires it
//!    ([`ArmedLine`], [`pull`]): a gun on a character is first let go of, with the steal's drop and
//!    stagger; then the game's hook flies to the target as a ghost wire through the custom fire
//!    ([`engine::fire`]). Once it bites a weapon or an object, the line yanks the body toward its
//!    receiver, the free, empty hand nearest the target's incoming path ([`catch::receiver`]),
//!    through the hold solve, pulling at the hook's point so the body spins, then over the final
//!    approach slows and pulls at the body's centre, and a couple of ticks out goes slack: the body
//!    flies on by its momentum, and when a hand's grip closes on it within the hand's catch zone,
//!    or a moment after it passed ([`catch::CatchWatch`]), that hand has caught it, the wire is
//!    ended, and the weapon is taken into that hand through the loadout table, as a pickup is, or
//!    the object handed to the hand's ordinary hold. A heavy target's centre cannot come as near
//!    the palm, so its catch zone widens and the line asks less speed of it
//!    ([`rules::HeavyCatch`]). The grapple hand, whose grip holds the line, catches only as the
//!    receiver. While the line is out the other free hand's grip is held for the catch: it takes
//!    nothing else and drives no game action ([`reserved_hands`]). A body no hand is where it
//!    arrives flies past or hits the player and drops. Once the hook holds a door, the door comes
//!    open and swings outward, and the wire is ended. Opening the grip at any point cancels: in
//!    flight the line comes away and the target keeps its momentum. A stall, a line run out, a
//!    missed hook, a missed catch, or a refused take fails the snatch and leaves the target in the
//!    world. The grapple's own sounds and effects play throughout ([`juice`]).
//!
//! The snatch's runtime state (armed, freeing, hook out, pulling) lives here alone; where a weapon
//! ends up is the loadout table's. Ordinary targets have a strong reference from the fire to the
//! end. A pooled C4 charge uses a weak handle and allocation identity instead ([`charge`]). The
//! snatch holds the grapple button back from the game while its line is out, and ends its own wire
//! on every exit and stand-down.
//!
//! A loose object too heavy for a hand to carry, up to the swing's ceiling, is never pulled in:
//! once the hook bites, the held line swings it ([`sling`]), a stiff, tension-only spring-damper
//! from the grapple hand whose strength scales with the target's mass, and which the other hand can
//! brace at the grapple hand's wrist, or take hold of ahead of it to pull and swing the target by
//! ([`brace`], [`crate::grapple::line_grab`]). Holding B after arming swings a weapon or a light
//! object the same way until B releases. [`sling_hooks`] keeps the native device endpoint on the
//! tracked forearm and excludes the owned wire's native constraint and tension path while the line
//! swings. Grip release writes no target velocity. [`hooks`] keeps ordinary grapple taps and holds
//! working on aimed weapons.

mod acquisition;
mod arrival;
mod brace;
pub mod catch;
mod charge;
pub mod config;
mod engine;
mod hooks;
mod juice;
pub mod landing;
mod latch;
mod moment;
mod prearm;
mod pull;
mod readout;
mod refusal;
pub mod rules;
mod sling;
mod sling_hooks;
mod state;
mod target;

use glam::Vec3;
use jc3vr_body::controllers::{
    aim::grapple_weapons,
    body_frame,
    facts::{line, seat},
    grab::{GrabVolume, GripTarget, Mark, MarkAt, Provided, latch::GripLatch},
    haptics,
    intent::{controls::ButtonControl, hold::Desired},
    mode::{Detection, Mode, VehicleClass},
    physics::local_player::LocalPlayer,
};
use jc3vr_core::game_tick::GameTick;
use jc3vr_input::{frame::Hand, haptics::cues::Event};
use jc3vr_physical::controllers::physical_hands;
use jc3vr_weapons::controllers::weapons::hold::steal;
use re_utilities::hook_library::HookLibrary;

pub use crate::controllers::snatch::{
    config::SNATCH,
    readout::{SnatchStatus, SwingReadout, TargetReadout},
    refusal::Refusal,
};
use crate::controllers::{
    grapple_button::grapple_press,
    snatch::{
        config::SnatchSettings,
        rules::PropHandling,
        state::{Phase, STATE},
        target::{Offer, OfferKind},
    },
    yank::HandLine,
};

/// The snatch's hooks, enabled by the payload's composition.
pub fn hook_library() -> HookLibrary {
    hooks::hook_library()
        .with_hook_library(sling_hooks::hook_library())
        .with_hook_library(juice::hook_library())
}

#[inline]
pub fn available_in(game: &GameTick<'_>, detection: &Detection) -> bool {
    if detection.traversal.is_some() {
        return false;
    }
    match detection.mode {
        Mode::OnFoot(_) => true,
        Mode::Vehicle(seat) if seat.class == VehicleClass::Car => LocalPlayer::get(game)
            // SAFETY: the local player, in the game tick.
            .is_some_and(|player| unsafe { seat::rides_in_seat(player.character()) }),
        _ => false,
    }
}

/// Whether the snatch may claim a fresh press of the grapple button: only while it holds a gripped
/// remote target, armed, or with the hook out to it or its line pulling it in, so that a press
/// after the yank holds the line (the swing) as a press before it does. A heavy object swings
/// without it, and the claimed press does nothing to it, rather than firing the game's grapple from
/// under the snatch.
#[inline]
pub fn can_claim_button() -> bool {
    matches!(
        STATE.lock().phase,
        Phase::Armed { .. } | Phase::HookOut { .. } | Phase::Pulling { .. }
    )
}

/// What the snatch's current phase tells the player the controls do, for the controls summary.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub struct Hint {
    /// The grapple hand.
    pub hand: Hand,
    /// Whether the line swings the target.
    pub swinging: bool,
    /// Whether B acts on the target: it swings a weapon or a light object, and releasing it brings
    /// one swung to the hand. A heavy object swings without it and never comes to the hand.
    pub modifier: bool,
}

/// The snatch's current instruction, while it has one.
pub fn hint() -> Option<Hint> {
    let state = STATE.lock();
    match state.phase {
        Phase::Armed {
            hand, ref offer, ..
        } => Some(Hint {
            hand,
            swinging: false,
            modifier: !heavy(offer),
        }),
        Phase::Pulling {
            hand,
            rope: Some(_),
            ref target,
            ..
        } => Some(Hint {
            hand,
            swinging: true,
            modifier: !target.kind.tethered(),
        }),
        _ => None,
    }
}

/// Whether `offer` is an object too heavy to come to the hand, which the line swings.
const fn heavy(offer: &Offer) -> bool {
    matches!(
        offer.kind,
        OfferKind::Prop {
            handling: PropHandling::Swing,
            ..
        } | OfferKind::Ragdoll { .. }
    )
}

/// The hook's point on the target the snatch's line swings from `hand`, world space, as the last
/// tick left it: the far end of the line the free hand may take hold of
/// ([`crate::grapple::line_grab`]).
pub(crate) fn swinging_far_end(hand: Hand) -> Option<Vec3> {
    let state = STATE.lock();
    match state.phase {
        Phase::Pulling {
            hand: swinging,
            rope: Some(_),
            ..
        } if swinging == hand => state.status.swing.map(|swing| swing.centre),
        _ => None,
    }
}

/// The hands whose grips the snatch holds for its catch, by [`Hand::index`]: while its line is out,
/// the free, empty hand other than the grapple hand. A press of such a grip closes the hand on
/// nothing, ready to catch, rather than taking what is in reach or driving the game action bound to
/// it.
pub fn reserved_hands() -> [bool; 2] {
    let Some(hand) = STATE.lock().phase.in_flight() else {
        return [false; 2];
    };
    let free = physical_hands::free_hands();
    let props = physical_hands::held_props();
    Hand::BOTH.map(|h| h != hand && free[h.index()] && props[h.index()].is_none())
}

/// The hand other than the grapple hand that caught the snatch's target on the last tick, with the
/// grab its grip now holds the target by, as the grapple hand's grip holds a snatched target.
#[inline]
pub fn take_other_catch() -> Option<(Hand, GrabVolume)> {
    STATE.lock().other_catch.take()
}

/// What the bindings hand [`targets`].
pub struct OfferInput<'a> {
    /// The grapple hand.
    pub hand: Hand,
    pub detection: &'a Detection,
    /// Whether the grapple button is held.
    pub button_held: bool,
    /// The grapple hand's grip after input filtering.
    pub grip: ButtonControl,
    /// The tick's length, real seconds: how long the grapple hand's aim keeps a target.
    pub dt: f32,
}

/// The remote target for the grapple hand's grip this tick, if there is one.
pub fn targets(game: &GameTick<'_>, input: &OfferInput) -> Provided {
    grapple_weapons::set_enabled(true);
    steal::widen_notice(SNATCH.get().range_m);
    let mut state = STATE.lock();
    state.status.live = true;
    if !matches!(state.phase, Phase::Idle) {
        state.prearm.clear();
        return Provided::default();
    }
    if let Err(why) = target::offerable(game, input) {
        state.prearm.clear();
        state.status.target = None;
        state.status.unoffered = Some(why);
        return Provided::default();
    }
    state.status.unoffered = None;
    state.status.aimed_mass_kg = unsafe { target::aimed_mass() };
    let grapple = body_frame::aim().grapple;
    let current = grapple
        .as_ref()
        .and_then(|grapple| unsafe { target::choose(&grapple.ray) });
    let Some(offer) = state
        .prearm
        .observe(current, input.grip, input.dt, |offer| {
            grapple
                .as_ref()
                .is_some_and(|grapple| unsafe { target::refresh(offer, &grapple.ray) })
        })
    else {
        state.status.target = None;
        return Provided::default();
    };
    let readout = TargetReadout {
        kind: offer.kind.label(),
        distance_m: offer.distance,
        mass_kg: match offer.kind {
            OfferKind::Prop { mass_kg, .. } | OfferKind::Ragdoll { mass_kg, .. } => Some(mass_kg),
            _ => None,
        },
    };
    let target = GripTarget::measured(
        GrabVolume::Snatch(offer.kind.remote()),
        input.hand,
        offer.distance,
        Mark::ring(MarkAt::World(offer.point), MARK_SIZE_M),
    )
    // SAFETY: the game tick, before the world update.
    .of_models(unsafe { offer.kind.models() });
    let mut notes: [Vec<String>; 2] = Default::default();
    notes[input.hand.index()].push(format!(
        "snatch: {} at {:.1} m",
        offer.kind.label(),
        offer.distance
    ));
    state.status.target = Some(readout);
    Provided {
        targets: vec![target],
        notes,
    }
}

/// The grapple button's hold, split between its two readers: the ordinary grapple's while the
/// press is not the snatch's, and the snatch's modifier while it is.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub struct ButtonHolds {
    pub ordinary: bool,
    pub modifier: bool,
}

impl ButtonHolds {
    pub fn routed(held: bool, owned: bool) -> Self {
        Self {
            ordinary: held && !owned,
            modifier: held && owned,
        }
    }
}

/// What the bindings hand [`finish_tick`].
pub struct FinishInput<'a> {
    /// The grapple hand.
    pub hand: Hand,
    /// The grabs the grips took this tick that the snatch acts on, by [`Hand::index`].
    pub grabs: [Option<GrabVolume>; 2],
    /// The grips, by [`Hand::index`].
    pub grips: [ButtonControl; 2],
    /// What each grip is latched on after the tables, by [`Hand::index`]: a hand catches only with
    /// its grip closed on nothing or on the snatch.
    pub latches: [GripLatch; 2],
    /// The grapple hand's grip and aim, or `None` while the hand is untracked.
    pub line: Option<HandLine>,
    /// The grapple button's hold as the ordinary grapple sees it ([`ButtonHolds::ordinary`]).
    pub ordinary_button_held: bool,
    /// The grapple button's hold while the snatch claimed the press ([`ButtonHolds::modifier`]).
    pub modifier_held: bool,
    pub detection: &'a Detection,
    /// The tick's length, game seconds: the wire's flight and the free target's wait.
    pub dt: f32,
    /// The tick's length, real seconds: the hand's yank.
    pub real_dt: f32,
    pub config: &'a SnatchSettings,
}

/// Act on the tick's grab of a remote target, step the snatch, and hold the grapple button back
/// from the game while its line is out.
pub fn finish_tick(game: &GameTick<'_>, input: &FinishInput, desired: &mut Vec<Desired>) {
    hooks::publish(true, input.ordinary_button_held);
    if let Some(weak) = hooks::take_toss() {
        match pull::toss(game, &weak) {
            Ok(()) => {
                haptics::play(input.hand, Event::GrappleAttach);
                STATE.lock().status.tosses += 1;
                tracing::info!(target: "controllers", "snatch: tossed a weapon to the player's feet");
            }
            Err(refusal) => {
                tracing::info!(target: "controllers", %refusal, "snatch: the tap's toss did not happen");
            }
        }
    }
    let mut state = STATE.lock();
    if let Some(watch) = &mut state.watch
        && !unsafe { watch.tick() }
    {
        state.watch = None;
    }
    let (from, hand) = (state.phase.label(), state.phase.hand());
    unsafe { state.step(game, input) };
    let to = state.phase.label();
    let hand = hand.or(state.phase.hand());
    state.moment.note(hand, from, to);
    match (&state.phase, state.status.swing) {
        _ if !input.config.overlay.markers => latch::clear(),
        (Phase::Armed { hand, offer, .. }, _) => latch::submit(*hand, offer.point),
        (Phase::Pulling { hand, .. }, Some(swing)) => latch::submit_line(*hand, &swing),
        _ => latch::clear(),
    }
    let line_out = state.phase.in_flight().is_some();
    line::publish(line_out);
    state.status.phase = state.phase.label();
    drop(state);
    if line_out && let Some((_, actions)) = grapple_press(input.detection.mode) {
        desired.retain(|d| !actions.fire.contains(&d.target.action));
    }
}

/// Stand the snatch down: end its line, let go of its target, turn the grapple's weapon aim and
/// button hooks off, drop a weapon a tap reeled in before it could be tossed, and narrow the
/// characters' gun notice back to reach. Called from the input tick whenever the bindings stand
/// down.
pub fn stand_down() {
    hooks::publish(false, false);
    hooks::take_toss();
    grapple_weapons::set_enabled(false);
    steal::widen_notice(0.0);
    latch::clear();
    let mut state = STATE.lock();
    if !matches!(state.phase, Phase::Idle) {
        tracing::info!(target: "controllers", phase = state.phase.label(), "snatch: stood down");
        let (from, hand) = (state.phase.label(), state.phase.hand());
        state
            .moment
            .ended("stood down", "the bindings stood down".to_owned());
        state.moment.note(hand, from, Phase::Idle.label());
    }
    // SAFETY: the game stage runs on the game thread before the world update.
    unsafe { state.phase.end_line() };
    state.phase = Phase::Idle;
    line::publish(false);
    state.prearm.clear();
    state.other_catch = None;
    state.status.live = false;
    state.status.phase = Phase::Idle.label();
    state.status.target = None;
    state.status.swing = None;
}

/// The latest readout. Safe from any thread: it takes only a leaf lock.
pub fn status() -> SnatchStatus {
    STATE.lock().status.clone()
}

/// The marker's diameter on a remote target, metres.
const MARK_SIZE_M: f32 = 0.3;
