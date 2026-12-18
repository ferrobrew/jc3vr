//! The tether swing: a tether's first end, still on the wrist, stiffened into a swing when the
//! player jumps or falls holding the grapple button on it.
//!
//! Holding the grapple button fires the hook, and while the button stays held the line runs from
//! what the hook holds to the wrist ([`engine::tether_first_end`]); the button's release fires the
//! second end once the hold has passed the game's hold time, or reels along the line before it
//! ([`GrapplingHook::m_CachedDualTetherFire`]). With the grapple's `tether_swing` switch on and the
//! character in the air off a jump or a fall ([`ready`]), the grapple button stops reaching the
//! game ([`crate::controllers::grapple_button`]'s [`LockButton::Stiffen`]) and the conversion
//! begins ([`begin`]):
//!
//! - before each of the hook's pre-simulation updates the hold's dual tether fire is forgotten
//!   ([`before_pre_sim`]), so the game takes the release as a tap's and reels along the line, from
//!   the air through its in-air pre-reel;
//! - until the lock takes that reel, the reel's velocity detour carries the character on its own
//!   velocity under gravity ([`fall`]), so the reel never pulls it toward the hook;
//! - the lock's next tick that finds the hook reeling takes the line at the character's distance
//!   as a swing ([`Hold::Tether`]), with no take, and the lock's swing, release, and boost follow.
//!
//! The button's release before the lock takes the line lets go of it, and a conversion the game
//! does not answer within the tuning's `lock.tether.convert_ms` gives up.
//!
//! [`GrapplingHook::m_CachedDualTetherFire`]: jc3gi::equipment::grappling_hook::GrapplingHook::m_CachedDualTetherFire

use std::sync::atomic::{AtomicBool, Ordering};

use body_rig::math::constants::GRAVITY_MPS2;
use glam::Vec3;
use jc3gi::{
    character::character::Character, equipment::grappling_hook::GrapplingHook, types::math::Vector3,
};
use jc3vr_body::{
    controllers::{
        facts,
        mode::Detection,
        physics::{grapple_hook::local_hook, local_player::LocalPlayer},
    },
    hooks::input::air,
};
use jc3vr_core::{
    game_tick::GameTick,
    published::{Stamp, Window},
};
use parking_lot::Mutex;

use crate::{
    controllers::grapple_button::LockButton,
    grapple::{
        physical::{
            config::SwingTuning,
            lock::{
                LockTickInput, engine, handback,
                model::PumpSample,
                take::{self, Hold},
            },
            settings::GRAPPLE_CONFIG,
        },
        tuning::GRAPPLE,
    },
};

/// Whether the tether's first end can stiffen into a swing now: the switch is on, nothing holds
/// the line or converts it yet, the local player's hook holds a tether's first end on the wrist, and
/// the character is in the air off a jump or a fall.
pub(crate) fn ready(game: &GameTick<'_>, detection: &Detection) -> bool {
    if !GRAPPLE_CONFIG.query(|c| c.tether_swing) || facts::lock::holds() || pending() {
        return false;
    }
    let mut local_player = LocalPlayer::get(game);
    local_player
        .as_mut()
        .and_then(LocalPlayer::character_and_hook)
        .is_some_and(|(character, hook)| {
            // SAFETY: the local player's character and hook, in the game tick.
            unsafe {
                engine::tether_first_end(hook).is_some()
                    && engine::jumped_or_fell(character, detection)
            }
        })
}

/// Whether a conversion is under way: the game has been asked to reel along the line and the lock
/// has not taken it yet.
pub(super) fn pending() -> bool {
    PENDING.lock().is_some()
}

/// Begin the conversion: the grapple button stops reaching the game this tick.
pub(super) fn begin() {
    *PENDING.lock() = Some(Stamp::now());
    FORGET_FIRE.store(true, Ordering::Relaxed);
    tracing::info!(
        target: "grapple",
        "grapple lock: the tether's line stiffens into a swing; the game is asked to reel"
    );
}

/// Drop a conversion without acting on it: the bindings stand down, or the character is gone.
pub(super) fn cancel() {
    *PENDING.lock() = None;
    FORGET_FIRE.store(false, Ordering::Relaxed);
}

/// The lock's tick while a conversion is under way: take the line once the game reels along it,
/// let go of it on the button's release, or give up when the game does not answer. Returns whether
/// a conversion was under way, which the tick then leaves to it.
///
/// # Safety
///
/// The game thread, before the world update; `character` and `hook` are the local player's.
pub(super) unsafe fn tick(
    character: &mut Character,
    hook: &mut GrapplingHook,
    input: &LockTickInput,
    pump_sample: Option<PumpSample>,
    pump_tuning: SwingTuning,
) -> bool {
    let Some(since) = *PENDING.lock() else {
        return false;
    };
    // SAFETY: the caller's contract.
    let reeling = unsafe { engine::reeling_far_end(hook) }.is_some();
    if matches!(input.button, Some(LockButton::LetGo | LockButton::Tapped)) {
        cancel();
        if reeling {
            // SAFETY: as above.
            unsafe { let_go(character, hook) };
        }
        tracing::info!(
            target: "grapple",
            reeling,
            "grapple lock: the button let go before the tether's swing took the line"
        );
        return true;
    }
    if reeling {
        cancel();
        // SAFETY: as above.
        unsafe {
            take::start(
                character,
                hook,
                input,
                Hold::Tether,
                pump_sample,
                pump_tuning,
            )
        };
        return true;
    }
    let window = Window::from_millis(GRAPPLE.get().lock.tether.convert_ms);
    if !window.holds(Some(since), Stamp::now()) {
        cancel();
        tracing::info!(
            target: "grapple",
            first_end = unsafe { engine::tether_first_end(hook) }.is_some(),
            "grapple lock: the game did not reel along the tether's line; the swing gives up"
        );
    }
    true
}

/// Before `hook`'s pre-simulation update: while a conversion is under way and the hook is the
/// local player's, forget the dual tether fire the hold armed, so the button's release reels.
///
/// # Safety
///
/// `hook` must be null or live, in its pre-simulation update.
pub(crate) unsafe fn before_pre_sim(hook: *mut GrapplingHook) {
    if !FORGET_FIRE.load(Ordering::Relaxed) {
        return;
    }
    let local = unsafe { local_hook() }.map(std::ptr::from_mut);
    if local != Some(hook) {
        return;
    }
    // SAFETY: the local player's live hook, in its update.
    let Some(hook) = (unsafe { hook.as_mut() }) else {
        return;
    };
    if unsafe { engine::tether_first_end(hook) }.is_some() {
        unsafe { engine::forget_dual_tether_fire(hook) };
    } else {
        FORGET_FIRE.store(false, Ordering::Relaxed);
    }
}

/// The reel's velocity while a conversion is under way, before the lock takes the line: the
/// character's own velocity under gravity, written to `velocity`, so the reel never pulls it toward
/// the hook. Returns whether it did; a prediction step is left as it is.
///
/// # Safety
///
/// The reel task's own `velocity`, on the local player's character update that owns it.
pub(super) unsafe fn fall(velocity: *mut Vector3, dt: f32, is_simulating: bool) -> bool {
    if !pending() {
        return false;
    }
    if is_simulating {
        return true;
    }
    let Some(velocity) = (unsafe { velocity.as_mut() }) else {
        return false;
    };
    if dt.is_finite() && dt > 0.0 {
        let fallen = Vec3::from_array(velocity.data) - Vec3::Y * GRAVITY_MPS2 * dt;
        if fallen.is_finite() {
            velocity.data = fallen.to_array();
        }
    }
    true
}

/// Let go of the reel the game started, flying on with the character's velocity, as a lock's
/// release does.
///
/// # Safety
///
/// The game thread, before the world update; `character` and `hook` are the local player's.
unsafe fn let_go(character: &mut Character, hook: &mut GrapplingHook) {
    let velocity = Vec3::from(character.m_MeasuredWorldVelocity);
    unsafe { engine::let_go(hook) };
    if velocity.is_finite() {
        unsafe { engine::set_wanted_velocity(character, velocity) };
        handback::begin(velocity);
        air::carry_speed(velocity.length());
    }
}

/// When the conversion began, while it is under way: a leaf lock the lock's tick takes.
static PENDING: Mutex<Option<Stamp>> = Mutex::new(None);

/// Whether the hook's pre-simulation update forgets the dual tether fire: set at the conversion's
/// start, and cleared once the line is no longer a first end on the wrist or the conversion ends.
static FORGET_FIRE: AtomicBool = AtomicBool::new(false);
