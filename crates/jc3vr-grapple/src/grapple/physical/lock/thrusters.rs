//! The swing's boost in the lock's tick: the turn stick read for bursts
//! ([`crate::grapple::physical::lock::boost`]), each burst handed to the swing's model through the
//! lock's state and played as the boost wingsuit's thrusters, their flame and sound
//! ([`engine::start_thruster`]), with a haptic pulse on both hands.
//!
//! The boost exists only with the boost wingsuit ([`Character::HasBoostWingsuit`]) and the
//! grapple's `swing_boost` switch on. While it does and the lock holds, the turn stick is the
//! boost's ([`owns_stick`]), and the bindings stop it turning.

use std::sync::atomic::{AtomicBool, Ordering};

use jc3gi::character::character::Character;
use jc3vr_body::controllers::{facts, haptics};
use jc3vr_core::published::Stamp;
use jc3vr_input::haptics::cues::Event;
use jc3vr_view::headpose;
use parking_lot::Mutex;

use crate::grapple::{
    physical::{
        lock::{
            LockTickInput, SHARED,
            boost::{Burst, push_direction},
            engine::{self, Thruster},
        },
        settings::GRAPPLE_CONFIG,
    },
    tuning::GRAPPLE,
};

/// Whether the swing's boost owns the turn stick: the lock holds, the switch is on, and the
/// character has the boost wingsuit. Safe from any thread.
#[inline]
pub fn owns_stick() -> bool {
    OWNS_STICK.load(Ordering::Relaxed) && facts::lock::holds()
}

/// Run the boost's part of the lock's tick while the lock holds: read the stick, and fire a burst.
///
/// # Safety
///
/// The game thread, before the world update; `character` is the live local player.
pub(super) unsafe fn tick(character: &mut Character, input: &LockTickInput) {
    let available =
        GRAPPLE_CONFIG.query(|c| c.swing_boost) && unsafe { character.HasBoostWingsuit() };
    OWNS_STICK.store(available, Ordering::Relaxed);
    let tuning = &GRAPPLE.get().lock.boost;
    let view = headpose::query().orientation;
    let (fresh, count, push) = {
        let mut shared = SHARED.lock();
        let Some(active) = shared.active.as_mut() else {
            return;
        };
        let fresh = active.boost_stick.rested();
        let stick = input.boost_stick.filter(|_| available);
        let Some(push) = active.boost_stick.step(stick, input.real_dt, tuning) else {
            return;
        };
        // The take's redirect sets the velocity outright until it ends, so a burst waits for it.
        if active.held.coasting() {
            return;
        }
        let Some(burst) =
            push_direction(push, view).and_then(|direction| Burst::new(direction, tuning))
        else {
            return;
        };
        active.burst = Some(burst);
        active.boosts += 1;
        let count = active.boosts;
        shared.status.boosts += 1;
        (fresh, count, push)
    };
    // SAFETY: the caller's contract.
    unsafe { settle(character, true) };
    // SAFETY: as above.
    let thruster = unsafe { engine::start_thruster(character) };
    if let Some(thruster) = thruster {
        *THRUSTER.lock() = Some((thruster, Stamp::now()));
    }
    haptics::play(input.hand, Event::SwingBoost);
    haptics::play(input.hand.other(), Event::SwingBoost);
    if fresh {
        tracing::info!(
            target: "grapple",
            stick = ?push,
            boosts = count,
            thrusters = thruster.is_some(),
            "grapple lock: the boost fires a burst"
        );
    } else {
        tracing::debug!(target: "grapple", boosts = count, "grapple lock: the boost repeats");
    }
}

/// Stop the last burst's thrusters once they have played the tuning's `lock.boost.effect_s`, or at
/// once with `now`. Runs on every lock tick, so a burst whose lock ended is stopped too.
///
/// # Safety
///
/// The game thread, before the world update; `character` is the live local player.
pub(super) unsafe fn settle(character: &mut Character, now: bool) {
    let effect_s = GRAPPLE.get().lock.boost.effect_s;
    let mut playing = THRUSTER.lock();
    let Some((thruster, at)) = *playing else {
        return;
    };
    if !now && at.elapsed().as_secs_f32() < effect_s {
        return;
    }
    *playing = None;
    drop(playing);
    // SAFETY: the caller's contract; a burst started on another character is left alone.
    unsafe { engine::stop_thruster(character, thruster) };
}

/// The boost no longer owns the stick: the lock ended or the bindings stand down.
pub(super) fn release_stick() {
    OWNS_STICK.store(false, Ordering::Relaxed);
}

static OWNS_STICK: AtomicBool = AtomicBool::new(false);

/// The burst whose thrusters play, and when they started: a leaf lock the lock's tick takes.
static THRUSTER: Mutex<Option<(Thruster, Stamp)>> = Mutex::new(None);
