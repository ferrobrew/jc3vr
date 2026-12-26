//! The lock: while the reel carries the character toward the hook, holding the grapple button
//! holds the line's length, and the character swings from it. The mod side is in
//! `docs/mod/grapple/grapple.md` ("The lock"), the engine side in "The reel's motion" and
//! "The reel's endings" in `docs/engine/gameplay/grapple-pipeline.md`.
//!
//! The lock stays inside the game's reel: the reel task keeps running, with its animation, its
//! turn toward the line, and the grapple comfort hold, while the reel's velocity detour
//! ([`crate::grapple::physical::reel`]) hands the reel the lock's velocity instead of the game's
//! ([`drive`]): the character's own velocity under gravity, which the reel's carries none of, with
//! the shared rope's pull from the hook's point ([`model::swing`]). The rope's relative motion is
//! measured against the hook's point's own velocity, so a lock onto a moving vehicle holds the
//! character at its offset from it. The reel's arrival and stuck check are held off while the
//! lock holds ([`hooks`]).
//!
//! The target feels the line's pull back: the rope shares its tension by inverse mass with the
//! body behind the hook's point, and the impulse it gave that body over the reel's ticks is applied
//! to it on the next input tick ([`lock_tick`]). A static target takes nothing, and a character is
//! never locked onto.
//!
//! On take ([`take`]), the lock probes the ground under the arc it would swing ([`clearance`]) and
//! redirects a fast approach into the tangent of an arc under the hook ([`redirect`]), closing in
//! first where the ground leaves room only for a shorter line. A swing no line clears, or one so
//! close to the hook that the turn would brake too hard, is refused and the reel carries on. The
//! held length follows the rider in until the redirect or coast ends, and a coast's line is taken in
//! to the length that clears the ground. During the swing, damping across the line reduces the arc
//! relative to the hook.
//!
//! The grapple button's gestures ([`crate::controllers::grapple_button`]) say what the
//! player asks ([`LockButton`]), and [`lock_tick`] acts on them after the bindings' tables step:
//!
//! - pulling the grapple hand back takes line in ([`model::TakeIn`]), as does pulling back the free
//!   hand holding the line ahead of it ([`crate::grapple::line_grab`]);
//! - a quick release unlocks and resumes the reel, firing nothing: a fire onto the attached line
//!   can release it;
//! - a release after a longer hold lets go of the line, and the character flies on with the swing's
//!   velocity, captured before the retract and given back to the proxy through the reel's cancel
//!   ([`handback`]);
//! - a yank resumes the reel.
//!
//! The lock also ends when the character lands or a hand takes hold of a ledge or a wall (the line let
//! go of, as a plain reel's is then; [`climb::caught_from_line`]), when the line overstretches
//! or the hook's target is gone (the line breaks), and when the reel ends by itself.
//!
//! With the boost wingsuit, the turn stick boosts the swing in bursts of the suit's thrusters
//! ([`boost`], [`thrusters`]). A tether's first end, still on the wrist, stiffens into a swing when
//! the player jumps or falls holding the button on it ([`tether`]).
//!
//! The hang: a reel whose arrival would put the character in the game's upside-down ceiling
//! attach, which holds the body inverted against the surface, takes the lock instead
//! ([`hooks`]), with no press: the line pays out to a short length and the character hangs below
//! the hook, upright and swinging, the grapple hand pumping the swing and the other hand free. Any
//! release of the button, and a yank, let go of a hang, so the reel never resumes into the ceiling.

mod boost;
mod clearance;
mod engine;
mod handback;
mod hooks;
mod model;
mod redirect;
mod take;
#[cfg(test)]
mod tests;
mod tether;
mod thrusters;

use std::{
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};

use glam::{Vec2, Vec3};
use jc3gi::{
    character::character::Character,
    equipment::{
        grapple_point_proxy::{AttachmentObjectInfo, GrapplePointProxy},
        grappling_hook::GrapplingHook,
    },
    physics::PhysicsGameObject,
    types::{math::Vector3, shared_ptr::SharedPtr},
};
use jc3vr_body::{
    controllers::{
        facts, haptics,
        physics::{bodies, local_player::LocalPlayer, rig::RigSample},
    },
    hooks::input::air,
};
use jc3vr_core::{
    game_ptr::GamePtr,
    game_tick::GameTick,
    published::{Stamp, Window},
};
use jc3vr_input::{
    frame::{self, Hand},
    haptics::cues::{Event, Sustain},
};
use jc3vr_physical::controllers::physical_hands::climb;
use jc3vr_view::{headpose::xr, vr::VR_CONFIG};
use parking_lot::Mutex;
use re_utilities::hook_library::HookLibrary;
pub(crate) use tether::{before_pre_sim as tether_before_pre_sim, ready as tether_ready};
pub use thrusters::owns_stick as boost_owns_stick;

use crate::{
    controllers::{grapple_button::LockButton, yank::HandLine},
    grapple::{
        physical::{
            config::SwingTuning,
            lock::{
                boost::{BoostStick, Burst},
                model::{FreeHand, Held, Pump, PumpSample, RedirectEvent, SwingInput, TakeIn},
                redirect::swing_facing,
                take::Hold,
            },
        },
        rope,
        rope::RopeFault,
        tuning::GRAPPLE,
    },
};

/// The lock's hooks, aggregated by [`crate::grapple::physical::hook_library`].
pub(super) fn hook_library() -> HookLibrary {
    hooks::hook_library()
}

/// Why a lock ended.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum LockEnd {
    /// A quick release: the reel resumes.
    Tapped,
    /// The button let go of the line.
    Released,
    /// A yank: the reel resumes.
    Yanked,
    /// The character landed: the line is let go of.
    Landed,
    /// A hand took hold of the world: the line is let go of, and the hands climb.
    Caught,
    /// The line broke.
    Broke(BreakCause),
    /// The reel ended by itself, or the lock was switched off.
    ReelEnded,
    /// Y under a helicopter: the reel resumes into the game's hang below the airframe, which
    /// enters it.
    Entering,
}

impl LockEnd {
    pub const fn label(self) -> &'static str {
        match self {
            LockEnd::Tapped => "tapped",
            LockEnd::Released => "released",
            LockEnd::Yanked => "yanked",
            LockEnd::Landed => "landed",
            LockEnd::Caught => "a hand caught a hold",
            LockEnd::Broke(BreakCause::Stretched) => "broke: overstretched",
            LockEnd::Broke(BreakCause::TargetGone) => "broke: target gone",
            LockEnd::Broke(BreakCause::Invalid) => "broke: bad sample",
            LockEnd::ReelEnded => "reel ended",
            LockEnd::Entering => "entering the helicopter",
        }
    }

    /// Whether the line is let go of: the character flies on.
    const fn lets_go(self) -> bool {
        matches!(
            self,
            LockEnd::Released | LockEnd::Landed | LockEnd::Caught | LockEnd::Broke(_)
        )
    }

    /// Whether the ending hands the character its swing velocity back. A button release and a
    /// line break do; a landing does not, since the game's own landing takes the character from
    /// there, and nor does a hand's hold, which has stopped him.
    const fn restores_velocity(self) -> bool {
        matches!(self, LockEnd::Released | LockEnd::Broke(_))
    }
}

/// Why the line broke.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum BreakCause {
    /// The character went farther past the held length than the line stretches.
    Stretched,
    /// The hook's target is gone: destroyed, freed, or no longer attached.
    TargetGone,
    /// A sample the swing needs was not finite.
    Invalid,
}

/// What the lock holds onto.
#[derive(Debug, Copy, Clone, PartialEq)]
pub struct LockTarget {
    /// What the far end is attached to, as the game names it.
    pub kind: &'static str,
    /// The body's mass, or `None` for a target the line does not move.
    pub mass_kg: Option<f32>,
}

/// The lock's readout.
#[derive(Debug, Copy, Clone, PartialEq, Default)]
pub struct LockStatus {
    pub locked: bool,
    /// Whether the held length is still following the rider in, during a redirect or a coast.
    pub braking: bool,
    /// Whether the lock is a hang below a ceiling attach rather than a swing the button took.
    pub hanging: bool,
    /// Whether the free hand holds the line ahead of the grapple hand.
    pub free_hand: bool,
    /// The held length, metres.
    pub length_m: f32,
    /// The longest line whose arc clears the ground under the hook, metres, as the take found it,
    /// or `None` where nothing limits it.
    pub clear_m: Option<f32>,
    /// How far the character is past the held length, metres: negative while slack.
    pub stretch_m: f32,
    /// The line's tension and its strength, newtons.
    pub tension_n: f32,
    pub max_tension_n: f32,
    pub target: Option<LockTarget>,
    /// The hook's point and its speed, and the character's position, world space.
    pub hook: Vec3,
    pub hook_speed_mps: f32,
    pub rider: Vec3,
    /// Locks taken and lines broken since the payload loaded.
    pub locks: u64,
    pub breaks: u64,
    /// The boost's bursts, and the tethers' lines stiffened into swings, since the payload loaded.
    pub boosts: u64,
    pub tether_swings: u64,
    pub last_end: Option<LockEnd>,
}

impl LockStatus {
    /// The tension as a share of the line's strength, `0..=1`.
    pub fn share(&self) -> f32 {
        rope::tension_share(self.tension_n, self.max_tension_n)
    }
}

/// The lock's readout. Safe from any thread: it takes only a leaf lock.
#[inline]
pub fn status() -> LockStatus {
    SHARED.lock().status
}

/// Whether the lock hangs the character below a helicopter, where Y enters it.
#[inline]
pub fn hangs_under_helicopter() -> bool {
    facts::lock::holds()
        && SHARED
            .lock()
            .active
            .is_some_and(|active| active.under_helicopter)
}

/// Whether Y under a helicopter has just pointed the resumed reel at its door side.
#[inline]
pub fn entering_helicopter() -> bool {
    HANG_GATE.lock().entering.is_some_and(|at| {
        Window::from_millis(GRAPPLE.get().lock.entering_ms).holds(at, Stamp::now())
    })
}

/// Whether the lock could take hold now: the local player's hook reels in along an attached line to
/// something other than a character.
pub(crate) fn lockable(game: &GameTick<'_>) -> bool {
    LocalPlayer::get(game)
        .as_mut()
        .and_then(LocalPlayer::character_and_hook)
        .is_some_and(|(_, hook)| {
            // SAFETY: the local player's hook, in the game tick.
            unsafe { engine::reeling_far_end(hook) }
                .is_some_and(|proxy| engine::lockable_kind(proxy.m_AttachmentObjectInfo))
        })
}

/// What the bindings hand the lock's tick.
pub struct LockTickInput {
    /// What the grapple button asks of the lock this tick.
    pub button: Option<LockButton>,
    /// The reel task carries the character toward the hook: the lock may take hold. Before it, in
    /// the reel's wind-up, nothing drives the character, and a press only arms the lock.
    pub carries: bool,
    /// The physical grapple's yank fired this tick: the lock's one source of it, whatever the
    /// button's gesture is doing.
    pub yank: bool,
    /// The jump was pressed this tick: a way off the line, as from any hang.
    pub jump: bool,
    /// Y was pressed this tick: under a helicopter, the way into it.
    pub enter: bool,
    /// The grapple hand's grip and aim, in the cockpit frame, or `None` while untracked.
    pub line: Option<HandLine>,
    /// The free hand's grip in the cockpit frame, with the line's direction there as its aim, while
    /// it holds the line ([`crate::grapple::line_grab::lock_hand`]), or `None`.
    pub free_hand: Option<HandLine>,
    /// The wingsuit or the parachute is out: a release's velocity is theirs to carry on.
    pub deployed: bool,
    /// The tick's length, real seconds: the hand's take-in.
    pub real_dt: f32,
    pub hand: Hand,
    /// The turn stick, the stick of the hand that does not hold the grapple, +X right and +Y
    /// forward past its deadzone, or `None` while that hand is masked: the boost's.
    pub boost_stick: Option<Vec2>,
}

/// Run the lock's part of the input tick, after the bindings' tables have stepped: apply the
/// target's reaction, take the lock, end it, or take line in.
pub fn lock_tick(game: &GameTick<'_>, input: &LockTickInput) {
    HANG_GATE.lock().ticked = Some(Stamp::now());
    let (pending, fault) = {
        let mut shared = SHARED.lock();
        (shared.pending.take(), shared.fault.take())
    };
    if let Some(Reaction {
        body,
        owner,
        impulse,
        at,
    }) = pending
        && let Err(error) = unsafe { bodies::shove(body, owner, impulse, at) }
    {
        tracing::debug!(target: "grapple", %error, "grapple lock: the reaction found no body");
    }
    let wants = arm(input.button);
    let (pump_sample, pump_tuning) = pump_sample(input);
    let mut local_player = LocalPlayer::get(game);
    let Some((character, hook)) = local_player
        .as_mut()
        .and_then(LocalPlayer::character_and_hook)
    else {
        end(None, LockEnd::ReelEnded, "no local player", input.hand);
        return;
    };
    // SAFETY: the game thread before the world update, the local player's character and hook.
    unsafe { handback::tick(character, hook, input.deployed) };
    // SAFETY: as above.
    unsafe { thrusters::settle(character, false) };
    // A reel that ends with the character in the air carries its speed into the fall's and the
    // wingsuit's speed cap; the speed is the character's on the reel's last carrying tick.
    {
        let mut reel = REEL_SPEED.lock();
        if input.carries {
            let measured = Vec3::from(character.m_MeasuredWorldVelocity);
            *reel = measured.is_finite().then(|| measured.length());
        } else if let Some(speed) = reel.take()
            && !unsafe { engine::supported(character) }
        {
            air::carry_speed(speed);
        }
    }
    // SAFETY: as above.
    if unsafe { caught(character, hook, input) } {
        return;
    }
    // SAFETY: as above.
    if unsafe { tether::tick(character, hook, input, pump_sample, pump_tuning) } {
        return;
    }
    if !facts::lock::holds() {
        if input.button == Some(LockButton::Stiffen) {
            tether::begin();
            return;
        }
        if !input.carries {
            hooks::forget_motion();
        }
        let hang = HANG_GATE
            .lock()
            .wanted
            .take()
            .filter(|&at| {
                Window::from_millis(GRAPPLE.get().lock.hang_wanted_ms).holds(at, Stamp::now())
            })
            .is_some();
        let kind = if hang {
            Some(Hold::Hang)
        } else if wants && input.carries {
            Some(Hold::Swing)
        } else {
            None
        };
        if let Some(kind) = kind {
            SHARED.lock().armed = false;
            unsafe { take::start(character, hook, input, kind, pump_sample, pump_tuning) };
        }
        return;
    }
    match unsafe { ending(character, hook, input, fault) } {
        Some(why) => {
            if why == LockEnd::Entering {
                HANG_GATE.lock().entering = Some(Stamp::now());
                // The reel is pointed at the nearest door side, so it pulls Rico up onto the skid
                // rather than into the stunt hang.
                let pull = unsafe { engine::pull_to_door_side(character, hook) };
                tracing::info!(
                    target: "grapple",
                    ?pull,
                    "grapple lock: Y below a helicopter: the reel pulls up to the door"
                );
            }
            end(
                Some((character, hook)),
                why,
                ended_by(input, why),
                input.hand,
            )
        }
        None => {
            let lock = &GRAPPLE.get().lock;
            let (share, free_held) = {
                let mut shared = SHARED.lock();
                let Some(active) = shared.active.as_mut() else {
                    return;
                };
                let (free_taken, changed) =
                    active
                        .free
                        .step(input.real_dt, input.free_hand, lock.reel_in_mps);
                let free_held = active.free.held();
                if changed {
                    tracing::info!(
                        target: "grapple",
                        length_m = active.held.rope.length_m,
                        "grapple lock: the free hand {} the line",
                        if free_held { "took hold of" } else { "let go of" }
                    );
                    if !free_held {
                        haptics::sustain(input.hand.other(), Sustain::GrappleTension, 0.0);
                    }
                }
                let taken = active
                    .take_in
                    .step(input.real_dt, input.line, lock.reel_in_mps)
                    + free_taken;
                active.pump.sample(pump_sample, input.real_dt, &pump_tuning);
                active.pump_tuning = pump_tuning;
                active.pump_at = Stamp::now();
                active.held.take_in(taken, input.real_dt, lock);
                let length_m = active.held.rope.length_m;
                let braking = active.held.coasting();
                shared.status.length_m = length_m;
                shared.status.braking = braking;
                shared.status.free_hand = free_held;
                (shared.status.share(), free_held)
            };
            haptics::sustain(input.hand, Sustain::GrappleTension, share);
            if free_held {
                haptics::sustain(input.hand.other(), Sustain::GrappleTension, share);
            }
            // SAFETY: the game thread before the world update, the local player's character.
            unsafe { thrusters::tick(character, input) };
        }
    }
}

/// Let go of the line when a hand has taken hold of the world while it carried the character
/// ([`climb::caught_from_line`]), or while he hangs on the wall it brought him to: the hands hold him
/// from here. Returns whether one has, which leaves the lock and a tether's conversion nothing to do.
///
/// # Safety
///
/// The game thread before the world update; `character` and `hook` must be the local player's.
unsafe fn caught(
    character: &mut Character,
    hook: &mut GrapplingHook,
    input: &LockTickInput,
) -> bool {
    // SAFETY: the caller's contract.
    if climb::caught_from_wall() && unsafe { engine::leave_wall(character, hook) } {
        // The act stays queued until the character's state takes it, and is told of once.
        if !LEAVING_WALL.swap(true, Ordering::Relaxed) {
            haptics::play(input.hand, Event::LineRelease);
            tracing::info!(
                target: "grapple",
                "grapple: a hand caught a hold from the wall attach, which lets go"
            );
        }
        return true;
    }
    LEAVING_WALL.store(false, Ordering::Relaxed);
    if !climb::caught_from_line() {
        return false;
    }
    SHARED.lock().armed = false;
    REEL_SPEED.lock().take();
    tether::cancel();
    let why = LockEnd::Caught;
    if facts::lock::holds() {
        end(
            Some((character, hook)),
            why,
            ended_by(input, why),
            input.hand,
        );
    } else if unsafe { engine::attached_far_end(hook) }.is_some() {
        // SAFETY: the caller's contract.
        unsafe { engine::let_go(hook) };
        haptics::play(input.hand, Event::LineRelease);
        tracing::info!(
            target: "grapple",
            "grapple: a hand caught a hold on the way in, and the line lets go"
        );
    }
    true
}

/// Let go of the lock without touching the line: the bindings stand down.
pub(crate) fn stand_down() {
    hooks::forget_motion();
    handback::cancel();
    tether::cancel();
    thrusters::release_stick();
    let mut shared = SHARED.lock();
    shared.armed = false;
    if shared.active.take().is_some() {
        shared.status.locked = false;
        shared.status.free_hand = false;
        shared.status.last_end = Some(LockEnd::ReelEnded);
        facts::lock::publish(false);
        tracing::info!(target: "grapple", "grapple lock: the bindings stand down");
    }
}

/// The reel's velocity while the lock holds: advance the swing from the character's velocity and
/// write it to `velocity`, returning whether the lock drove it. A prediction step
/// (`is_simulating`) is left as it is while the lock holds.
///
/// # Safety
///
/// The reel task's own arguments, on the character update that owns them.
pub(crate) unsafe fn drive(
    character: *mut Character,
    hook: *const SharedPtr<GrapplingHook>,
    velocity: *mut Vector3,
    current_position: *const Vector3,
    dt: f32,
    is_simulating: bool,
) -> bool {
    let Some(character) = (unsafe { character.as_ref() }).filter(|c| c.m_IsLocalCharacter) else {
        return false;
    };
    if !facts::lock::holds() {
        // SAFETY: the caller's contract.
        return unsafe { tether::fall(velocity, dt, is_simulating) };
    }
    if is_simulating {
        return true;
    }
    let (Some(hook), Some(velocity_out), Some(position)) = (
        unsafe { hook.as_ref() }.and_then(|h| unsafe { h.px.as_ref() }),
        unsafe { velocity.as_mut() },
        unsafe { current_position.as_ref() },
    ) else {
        return false;
    };
    let Some(mut active) = SHARED.lock().active else {
        return false;
    };
    let proxy = unsafe { engine::reeling_far_end(hook) }
        .filter(|proxy| GamePtr::from_ref(*proxy) == active.proxy);
    let Some((hook_point, hook_velocity)) = proxy.and_then(|p| unsafe { engine::point(p) }) else {
        SHARED.lock().fault = Some(BreakCause::TargetGone);
        return false;
    };
    let lock = &GRAPPLE.get().lock;
    let rider = Vec3::from_array(position.data);
    let target_inverse_mass = active
        .target
        .map_or(0.0, |t| t.inverse_mass * lock.reaction);
    if !Window::from_millis(lock.pump.stale_ms).holds(active.pump_at, Stamp::now()) {
        active.pump.expire();
    }
    let pump_velocity = active.pump.take(
        dt,
        rider - hook_point,
        active.held.rope.length_m,
        &active.pump_tuning,
    );
    let boost_velocity = active.burst.as_mut().map_or(Vec3::ZERO, |burst| {
        burst.take(dt, rider - hook_point, &lock.boost)
    });
    active.burst = active.burst.filter(|burst| !burst.spent());
    if let Some(stored) = SHARED.lock().active.as_mut() {
        stored.pump = active.pump;
        stored.burst = active.burst;
    }
    let swung = model::swing(
        &mut active.held,
        SwingInput {
            rider,
            rider_velocity: Vec3::from_array(velocity_out.data) + pump_velocity + boost_velocity,
            rider_mass_kg: active.rider_mass_kg,
            hook: hook_point,
            hook_velocity,
            target_inverse_mass,
            facing: hooks::character_forward(character),
            dt,
        },
        lock,
    );
    let mut shared = SHARED.lock();
    let out = match swung {
        Ok(out) => out,
        Err(fault) => {
            shared.fault = Some(match fault {
                RopeFault::Stretched => BreakCause::Stretched,
                RopeFault::Invalid => BreakCause::Invalid,
            });
            return false;
        }
    };
    let Some(stored) = shared.active.as_mut() else {
        return false;
    };
    stored.held = active.held;
    velocity_out.data = out.velocity.to_array();
    shared.last_velocity = Some(out.velocity);
    if let Some(target) = active.target.filter(|_| target_inverse_mass > 0.0) {
        let pending = shared.pending.get_or_insert(Reaction {
            body: target.body,
            owner: target.owner,
            impulse: Vec3::ZERO,
            at: hook_point,
        });
        pending.impulse += out.target_impulse * lock.reaction;
        pending.at = hook_point;
    }
    let status = &mut shared.status;
    status.braking = active.held.coasting();
    status.length_m = active.held.rope.length_m;
    status.stretch_m = out.stretch_m;
    status.tension_n = out.tension_n;
    status.max_tension_n = out.max_tension_n;
    status.hook = hook_point;
    status.hook_speed_mps = hook_velocity.length();
    status.rider = rider;
    drop(shared);
    if let Some(event) = out.redirect {
        log_redirect(event, rider, hook_point);
    }
    true
}

fn log_redirect(event: RedirectEvent, rider: Vec3, hook: Vec3) {
    match event {
        RedirectEvent::Approach { start_m, then } => tracing::info!(
            target: "grapple",
            distance_m = rider.distance(hook),
            start_m,
            radius_m = then.radius_m,
            from_mps = then.from_mps,
            to_mps = then.to_mps,
            "grapple lock: the entry closes in before it swings, to clear the ground"
        ),
        RedirectEvent::Planned(plan) => tracing::info!(
            target: "grapple",
            heading = ?plan.heading,
            from_mps = plan.from_mps,
            to_mps = plan.to_mps,
            duration_s = plan.duration_s,
            turn_deg = plan.turn_rad.to_degrees(),
            radius_m = plan.radius_m,
            "grapple lock: the entry redirects into a swing"
        ),
        RedirectEvent::Done {
            speed_mps,
            reached_tangent,
        } => tracing::info!(
            target: "grapple",
            speed_mps,
            reached_tangent,
            distance_m = rider.distance(hook),
            "grapple lock: the redirect ends"
        ),
    }
}

fn held_direction() -> Option<Vec3> {
    let shared = SHARED.lock();
    let heading = shared.active.as_ref()?.held.heading()?;
    let status = &shared.status;
    let tuning = &GRAPPLE.get().lock.swing;
    Some(swing_facing(
        heading,
        status.rider,
        status.hook,
        tuning.pitch_share,
        tuning.pitch_max_deg.to_radians(),
    ))
}

fn pump_sample(input: &LockTickInput) -> (Option<PumpSample>, SwingTuning) {
    let scale = VR_CONFIG.lock().world_scale;
    let tuning = GRAPPLE.get().physical.swing;
    let fresh = frame::with_latest(|frame| {
        frame.focused
            && frame.published_at.elapsed()
                <= Duration::from_millis(GRAPPLE.get().lock.pump.frame_stale_ms)
            && frame.hand(input.hand).active
            && frame.hand(input.hand).grip.is_tracked()
    })
    .unwrap_or(false);
    let sample = if fresh {
        input
            .line
            .zip(xr::cockpit_pose())
            .map(|(line, head)| PumpSample {
                hand: line.grip,
                head: head.position,
                rig: RigSample::now(),
                world_scale: scale,
            })
    } else {
        None
    };
    (sample, tuning)
}

/// Whether the button asks the lock to take hold this tick ([`model::armed`]).
fn arm(button: Option<LockButton>) -> bool {
    let mut shared = SHARED.lock();
    shared.armed = model::armed(shared.armed, button);
    shared.armed
}

/// The lock's last velocity for the character, for a reel tick that skipped its motion.
fn last_velocity() -> Option<Vec3> {
    SHARED.lock().last_velocity
}

/// Ask the lock's next tick to hang the character below the hook: the reel's arrival would have
/// put it in the game's upside-down ceiling attach.
fn want_hang() {
    HANG_GATE.lock().wanted = Some(Stamp::now());
}

/// Whether a hang can take the place of the reel's arrival: the lock's tick runs (it does not while
/// the bindings stand idle, such as under the gamepad scheme), and it has not just refused a hang.
/// Otherwise the arrival held off would only arrive again on every reel tick, with nothing to end
/// the reel.
fn hang_takes_over() -> bool {
    let lock = &GRAPPLE.get().lock;
    let now = Stamp::now();
    let gate = HANG_GATE.lock();
    Window::from_millis(lock.hang_wanted_ms).holds(gate.ticked, now)
        && !Window::from_millis(lock.hang_refused_ms).holds(gate.refused, now)
}

/// Why the lock ends this tick, if it does.
///
/// # Safety
///
/// The game thread, before the world update.
unsafe fn ending(
    character: &Character,
    hook: &GrapplingHook,
    input: &LockTickInput,
    fault: Option<BreakCause>,
) -> Option<LockEnd> {
    let active = SHARED.lock().active?;
    // A hang's reel would only arrive at the ceiling again: every way out of it lets go.
    match input.button {
        Some(LockButton::Tapped) if active.hang => return Some(LockEnd::Released),
        Some(LockButton::Tapped) => return Some(LockEnd::Tapped),
        Some(LockButton::LetGo) => return Some(LockEnd::Released),
        _ if input.yank && active.hang => return Some(LockEnd::Released),
        _ if input.yank => return Some(LockEnd::Yanked),
        _ if input.jump => return Some(LockEnd::Released),
        _ if input.enter && active.under_helicopter => return Some(LockEnd::Entering),
        _ => {}
    }
    let Some(proxy) = (unsafe { engine::attached_far_end(hook) }) else {
        return Some(LockEnd::ReelEnded);
    };
    if GamePtr::from_ref(proxy) != active.proxy || !unsafe { proxy.IsOk() } {
        return Some(LockEnd::Broke(BreakCause::TargetGone));
    }
    if let Some(fault) = fault {
        return Some(LockEnd::Broke(fault));
    }
    if let Some(target) = active.target
        && unsafe { engine::far_body(proxy) }.is_none_or(|(body, _, _)| body != target.body)
    {
        return Some(LockEnd::Broke(BreakCause::TargetGone));
    }
    // A held swing holds for as long as the button does, across the ground too: touching down
    // drags Rico along on the line rather than letting go of it. A hang's floor below its ceiling
    // ends it.
    let supported = unsafe { engine::supported(character) };
    if supported && active.airborne && active.hang {
        return Some(LockEnd::Landed);
    }
    let mut shared = SHARED.lock();
    let last_mps = shared.last_velocity.map(Vec3::length);
    let length_m = shared.status.length_m;
    if let Some(active) = shared.active.as_mut() {
        let touched = supported && !active.grounded && active.airborne;
        active.grounded = supported;
        active.airborne |= !supported;
        if touched {
            drop(shared);
            tracing::info!(
                target: "grapple",
                speed_mps = ?last_mps,
                measured_mps = Vec3::from(character.m_MeasuredWorldVelocity).length(),
                length_m,
                "grapple lock: the rider touched down"
            );
        }
    }
    None
}

/// End the lock for `why`, letting go of the line through `hook` when it does. A release or a
/// break hands the character the swing's last velocity, before the retract and again through the
/// reel's cancel after it ([`handback`]): the retract detaches the wire, and the cancel stops the
/// character.
fn end(
    mut local: Option<(&mut Character, &mut GrapplingHook)>,
    why: LockEnd,
    by: &'static str,
    hand: Hand,
) {
    hooks::forget_motion();
    thrusters::release_stick();
    if let Some((character, _)) = local.as_mut() {
        // SAFETY: the game thread before the world update, the local player's live character.
        unsafe { thrusters::settle(character, true) };
    }
    if local.is_none() {
        // The character the captured velocity belonged to is gone; never hand it to a later one,
        // even when the lock already ended.
        handback::cancel();
    }
    let (status, last_velocity, free_held, boosts) = {
        let mut shared = SHARED.lock();
        let Some(active) = shared.active.take() else {
            return;
        };
        shared.pending = None;
        shared.fault = None;
        let last_velocity = shared.last_velocity.take();
        shared.status.locked = false;
        shared.status.braking = false;
        shared.status.hanging = false;
        shared.status.free_hand = false;
        shared.status.tension_n = 0.0;
        shared.status.last_end = Some(why);
        if matches!(why, LockEnd::Broke(_)) {
            shared.status.breaks += 1;
        }
        (
            shared.status,
            last_velocity,
            active.free.held(),
            active.boosts,
        )
    };
    facts::lock::publish(false);
    if why.lets_go()
        && let Some((character, hook)) = local
    {
        let velocity = if why.restores_velocity() {
            // The swing's own last velocity is what the reel handed the character. The wanted
            // velocity read back from the character reads near zero while the lock drives the
            // reel, so a release that took it would stop the character dead in the air.
            // SAFETY: the game thread before the world update, the local player's live character.
            last_velocity.or_else(|| unsafe { engine::wanted_velocity(character) })
        } else {
            None
        };
        // SAFETY: the game thread before the world update, the local player's live hook.
        unsafe { engine::let_go(hook) };
        if let Some(velocity) = velocity {
            // SAFETY: as above; the character is the local player's.
            unsafe { engine::set_wanted_velocity(character, velocity) };
            // The reel's cancel runs on its next update and stops the character; the handback
            // gives the velocity back to the proxy through it.
            handback::begin(velocity);
            air::carry_speed(velocity.length());
        }
    }
    tracing::info!(
        target: "grapple",
        why = why.label(),
        by,
        length_m = status.length_m,
        stretch_m = status.stretch_m,
        boosts,
        "grapple lock: the lock ends"
    );
    haptics::sustain(hand, Sustain::GrappleTension, 0.0);
    if free_held {
        haptics::sustain(hand.other(), Sustain::GrappleTension, 0.0);
    }
    match why {
        LockEnd::Broke(_) => haptics::play(hand, Event::LineSnap),
        LockEnd::Released | LockEnd::Landed | LockEnd::Caught => {
            haptics::play(hand, Event::LineRelease)
        }
        LockEnd::Tapped | LockEnd::Yanked | LockEnd::ReelEnded | LockEnd::Entering => {}
    }
}

/// What ended the lock this tick, for the log: the input that asked, in the order
/// [`ending`] reads them, or the line's own ending.
fn ended_by(input: &LockTickInput, why: LockEnd) -> &'static str {
    match why {
        LockEnd::Released | LockEnd::Tapped | LockEnd::Yanked => match input.button {
            Some(LockButton::Tapped | LockButton::LetGo) => "the grapple button",
            _ if input.yank => "a yank",
            _ if input.jump => "the jump",
            _ => "the line",
        },
        LockEnd::Entering => "the use button",
        LockEnd::Landed => "the landing",
        LockEnd::Caught => "the hand",
        LockEnd::Broke(_) => "the line",
        LockEnd::ReelEnded => "the reel",
    }
}

/// What the far end is attached to, as the readout names it.
const fn kind_label(kind: AttachmentObjectInfo) -> &'static str {
    match kind {
        AttachmentObjectInfo::AOI_Vehicle => "vehicle",
        AttachmentObjectInfo::AOI_Static => "static",
        AttachmentObjectInfo::AOI_Generic => "object",
        AttachmentObjectInfo::AOI_Character => "character",
        AttachmentObjectInfo::AOI_Invalid => "invalid",
    }
}

/// The lock while it holds the line.
#[derive(Copy, Clone)]
struct Active {
    held: Held,
    /// The far end's proxy the lock took hold through: another proxy is another line.
    proxy: GamePtr<GrapplePointProxy>,
    rider_mass_kg: f32,
    /// The dynamic body behind the hook's point, or `None` for one the line does not move.
    target: Option<TargetBody>,
    take_in: TakeIn,
    free: FreeHand,
    pump: Pump,
    pump_tuning: SwingTuning,
    pump_at: Stamp,
    /// The turn stick, read for the boost's bursts, and the burst under way.
    boost_stick: BoostStick,
    burst: Option<Burst>,
    /// The boost's bursts on this lock.
    boosts: u32,
    /// Whether the character has left the ground since the lock took hold.
    airborne: bool,
    /// Whether the character stood on the ground on the last tick.
    grounded: bool,
    /// Whether the lock is a hang below a ceiling attach.
    hang: bool,
    /// Whether the hang is below a helicopter, whose hang entry the reel would have arrived at.
    under_helicopter: bool,
}

/// The dynamic body behind the hook's point.
#[derive(Debug, Copy, Clone, PartialEq)]
struct TargetBody {
    body: u32,
    owner: GamePtr<PhysicsGameObject>,
    inverse_mass: f32,
}

/// The line's impulse on the target over the reel ticks since the last input tick.
#[derive(Debug, Copy, Clone, PartialEq)]
struct Reaction {
    body: u32,
    owner: GamePtr<PhysicsGameObject>,
    impulse: Vec3,
    at: Vec3,
}

struct Shared {
    active: Option<Active>,
    status: LockStatus,
    pending: Option<Reaction>,
    fault: Option<BreakCause>,
    last_velocity: Option<Vec3>,
    /// A press is held that has not yet taken the lock or been refused.
    armed: bool,
}

/// A leaf lock: nothing else is taken while it is held. The input tick and the reel task both run
/// on the game thread, so it is never contended in play.
static SHARED: Mutex<Shared> = Mutex::new(Shared {
    active: None,
    status: LockStatus {
        locked: false,
        braking: false,
        hanging: false,
        free_hand: false,
        length_m: 0.0,
        clear_m: None,
        stretch_m: 0.0,
        tension_n: 0.0,
        max_tension_n: 0.0,
        target: None,
        hook: Vec3::ZERO,
        hook_speed_mps: 0.0,
        rider: Vec3::ZERO,
        locks: 0,
        breaks: 0,
        boosts: 0,
        tether_swings: 0,
        last_end: None,
    },
    pending: None,
    fault: None,
    last_velocity: None,
    armed: false,
});

/// Whether the release from the wall a reel ended at is queued ([`caught`]).
static LEAVING_WALL: AtomicBool = AtomicBool::new(false);

/// The character's speed on the reel's last carrying tick, until the reel ends.
static REEL_SPEED: Mutex<Option<f32>> = Mutex::new(None);

/// When the reel's arrival last asked for a hang ([`want_hang`]), when the lock last ticked, and
/// when it last refused a hang ([`hang_takes_over`]): a leaf lock the arrival's detours and the
/// input tick take in turn.
static HANG_GATE: Mutex<HangGate> = Mutex::new(HangGate {
    wanted: None,
    ticked: None,
    refused: None,
    entering: None,
});

struct HangGate {
    wanted: Option<Stamp>,
    ticked: Option<Stamp>,
    refused: Option<Stamp>,
    /// When Y under a helicopter let the reel resume into the game's hang.
    entering: Option<Stamp>,
}
