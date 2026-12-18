//! The lock's take: the line held on the reel under way, or a refusal. A swing's take probes the
//! ground under the arc it would swing ([`crate::grapple::physical::lock::clearance`]) and plans the
//! redirect against it ([`assess`]): a swing whose arc no line clears is refused, as is one so
//! close to the hook for its speed that the turn would brake harder than the tuning's
//! `lock.swing.redirect_max_brake_g`. Either way the reel carries on. A tether's line stiffened
//! into a swing is never refused, since the game has already turned its button into a reel: its
//! line is taken in to the length that clears the ground instead.

use std::num::NonZeroUsize;

use body_rig::math::constants::GRAVITY_MPS2;
use glam::Vec3;
use jc3gi::{
    character::character::Character,
    equipment::{grapple_point_proxy::GrapplePointProxy, grappling_hook::GrapplingHook},
};
use jc3vr_body::controllers::{facts, haptics, physics::characters::character_position};
use jc3vr_core::published::Stamp;
use jc3vr_input::haptics::cues::Event;

use crate::grapple::{
    physical::{
        config::{LockTuning, SwingTuning},
        lock::{
            Active, HANG_GATE, LockStatus, LockTarget, LockTickInput, SHARED, TargetBody,
            boost::BoostStick,
            clearance::{self, ArcPlane},
            engine, hooks, kind_label,
            model::{
                FreeHand, Held, Pump, PumpSample, TakeIn, coast_stopping_mps2, redirect_input,
            },
            redirect::{Redirect, swing_heading},
        },
    },
    rope::held_floor,
    tuning::GRAPPLE,
};

/// How the lock took hold.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub(super) enum Hold {
    /// The button took the line during the reel.
    Swing,
    /// The reel's arrival would have attached the character upside down to a ceiling.
    Hang,
    /// A tether's first end, still on the wrist, stiffened into a swing as the character jumped or
    /// fell holding it, on the reel the game started in its place.
    Tether,
}

/// The ground under a swing's arc at the take.
#[derive(Debug, Copy, Clone, PartialEq, Default)]
pub(super) struct Ground {
    /// The rider's height over the ground under them, metres.
    pub(super) height_m: Option<f32>,
    /// The longest line whose arc clears the ground, metres, or `None` where nothing limits it.
    pub(super) clear_m: Option<f32>,
    /// How far the arc on the whole line bottoms out over the ground under the hook, metres:
    /// negative under it.
    pub(super) bottom_m: Option<f32>,
}

/// Why a swing is refused.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(crate) enum Refusal {
    /// No line clears the ground: `clear_m` is shorter than the least swing.
    NoRoom { clear_m: f32 },
    /// The turn into the swing would brake at `brake_mps2`.
    TooClose { brake_mps2: f32 },
}

impl Refusal {
    const fn label(self) -> &'static str {
        match self {
            Refusal::NoRoom { .. } => "the ground leaves no room to swing under the hook",
            Refusal::TooClose { .. } => "too close to the hook to swing at this speed",
        }
    }
}

/// Whether a swing taken with the rider at `offset` from the hook, moving at `relative` against it,
/// with `clear_m` the longest line clear of the ground, may hold: the redirect it would plan, or
/// none for a coast, or why it is refused.
pub(crate) fn assess(
    offset: Vec3,
    relative: Vec3,
    facing: Vec3,
    dt: f32,
    clear_m: Option<f32>,
    config: &LockTuning,
) -> Result<Option<Redirect>, Refusal> {
    let least = config
        .swing
        .redirect_min_radius_m
        .max(held_floor(config.min_length_m));
    if let Some(clear_m) = clear_m
        && (clear_m.is_nan() || clear_m < least)
    {
        return Err(Refusal::NoRoom { clear_m });
    }
    let Some(direction) = offset.try_normalize() else {
        return Ok(None);
    };
    let closing = -relative.dot(direction);
    if closing.is_nan() || closing < config.swing.redirect_min_mps || closing <= 0.0 {
        return Ok(None);
    }
    let most = config.swing.redirect_max_brake_g * GRAVITY_MPS2;
    let input = redirect_input(offset, relative, facing, dt, clear_m, config);
    let Some(planned) = Redirect::plan(&input) else {
        // A rush too near the hook to turn coasts in, braked along the line.
        let across = (relative + direction * closing).length();
        if let Some(brake_mps2) = coast_stopping_mps2(offset.length(), -closing, across, config)
            && brake_mps2 > most
        {
            return Err(Refusal::TooClose { brake_mps2 });
        }
        return Ok(None);
    };
    let redirect = *planned.redirect();
    let brake_mps2 = redirect.brake_mps2();
    if brake_mps2 > most {
        return Err(Refusal::TooClose { brake_mps2 });
    }
    Ok(Some(redirect))
}

/// Take the lock on the reel under way, or refuse it.
///
/// # Safety
///
/// The game thread, before the world update.
pub(super) unsafe fn start(
    character: &Character,
    hook: &GrapplingHook,
    input: &LockTickInput,
    hold: Hold,
    pump_sample: Option<PumpSample>,
    pump_tuning: SwingTuning,
) {
    let refuse = |why: &str| {
        if hold == Hold::Hang {
            HANG_GATE.lock().refused = Some(Stamp::now());
        }
        tracing::info!(target: "grapple", why, "grapple lock: refused");
    };
    let Some(proxy) = (unsafe { engine::reeling_far_end(hook) }) else {
        return refuse("the hook does not reel along an attached line");
    };
    let kind = proxy.m_AttachmentObjectInfo;
    if !engine::lockable_kind(kind) {
        return refuse("the line holds a character");
    }
    let Some((hook_point, hook_velocity)) = (unsafe { engine::point(proxy) }) else {
        return refuse("the hook's point is gone");
    };
    let Some(rider_mass_kg) = (unsafe { engine::rider_mass_kg(character) }) else {
        return refuse("the character's mass could not be read");
    };
    let rider = character_position(character);
    let lock = &GRAPPLE.get().lock;
    let relative = Vec3::from(character.m_MeasuredWorldVelocity) - hook_velocity;
    let facing = hooks::character_forward(character);
    let ground = match hold {
        // SAFETY: the caller's contract; the proxy is the live far end.
        Hold::Swing | Hold::Tether => unsafe {
            probe(proxy, hook_point, rider, relative, facing, lock)
        },
        Hold::Hang => Ground::default(),
    };
    if hold == Hold::Swing
        && let Err(refusal) = assess(
            rider - hook_point,
            relative,
            facing,
            input.real_dt,
            ground.clear_m,
            lock,
        )
    {
        let (clear_m, brake_g) = match refusal {
            Refusal::NoRoom { clear_m } => (Some(clear_m), None),
            Refusal::TooClose { brake_mps2 } => (ground.clear_m, Some(brake_mps2 / GRAVITY_MPS2)),
        };
        tracing::info!(
            target: "grapple",
            why = refusal.label(),
            distance_m = rider.distance(hook_point),
            speed_mps = relative.length(),
            height_m = ?ground.height_m,
            clear_m = ?clear_m,
            bottom_m = ?ground.bottom_m,
            brake_g = ?brake_g,
            "grapple lock: refused; the reel carries on"
        );
        return;
    }
    let held = match hold {
        Hold::Swing => Held::new(hook_point, rider, lock).map(|held| held.clearing(ground.clear_m)),
        Hold::Hang => Held::hang(hook_point, rider, lock.hang_length_m, lock),
        Hold::Tether => {
            Held::tether(hook_point, rider, lock).map(|held| held.clearing(ground.clear_m))
        }
    };
    let Some(held) = held else {
        return refuse("the line's length is not finite");
    };
    let target = unsafe { engine::far_body(proxy) }.and_then(|(body, owner, state)| {
        let mass_kg = state.mass_kg?;
        Some(TargetBody {
            body,
            owner,
            inverse_mass: 1.0 / mass_kg,
        })
    });
    let Some(proxy_id) = NonZeroUsize::new(std::ptr::from_ref(proxy) as usize) else {
        return;
    };
    let mut pump = Pump::default();
    pump.sample(pump_sample, input.real_dt, &pump_tuning);
    let mut take_in = TakeIn::default();
    take_in.step(input.real_dt, input.line, lock.reel_in_mps);
    let lock_target = LockTarget {
        kind: kind_label(kind),
        mass_kg: target.map(|t| 1.0 / t.inverse_mass),
    };
    {
        let mut shared = SHARED.lock();
        shared.active = Some(Active {
            held,
            proxy: proxy_id,
            rider_mass_kg,
            target,
            take_in,
            free: FreeHand::default(),
            pump,
            pump_tuning,
            pump_at: Stamp::now(),
            boost_stick: BoostStick::default(),
            burst: None,
            boosts: 0,
            airborne: false,
            grounded: false,
            hang: hold == Hold::Hang,
            under_helicopter: hold == Hold::Hang
                && unsafe { engine::reeling_to_helicopter_hang(hook) },
        });
        shared.fault = None;
        shared.pending = None;
        shared.last_velocity = None;
        let locks = shared.status.locks + 1;
        let tether_swings = shared.status.tether_swings + u64::from(hold == Hold::Tether);
        shared.status = LockStatus {
            locked: true,
            braking: held.coasting(),
            hanging: hold == Hold::Hang,
            free_hand: false,
            length_m: held.rope.length_m,
            clear_m: ground.clear_m,
            target: Some(lock_target),
            hook: hook_point,
            rider,
            locks,
            tether_swings,
            ..shared.status
        };
    }
    facts::lock::publish(true);
    tracing::info!(
        target: "grapple",
        length_m = held.rope.length_m,
        kind = lock_target.kind,
        target_mass_kg = ?lock_target.mass_kg,
        rider_mass_kg,
        hang = hold == Hold::Hang,
        tether = hold == Hold::Tether,
        height_m = ?ground.height_m,
        clear_m = ?ground.clear_m,
        bottom_m = ?ground.bottom_m,
        "grapple lock: the line locks"
    );
    haptics::play(input.hand, Event::LineLock);
}

/// Read the ground under the arc a swing from `hook` would take with the rider at `rider` moving at
/// `relative` against the hook.
///
/// # Safety
///
/// The game thread outside the physics step; `proxy` is the line's live far end.
unsafe fn probe(
    proxy: &GrapplePointProxy,
    hook: Vec3,
    rider: Vec3,
    relative: Vec3,
    facing: Vec3,
    config: &LockTuning,
) -> Ground {
    let Some(plane) = swing_heading(relative, facing, config.level_min)
        .and_then(|heading| ArcPlane::new(hook, rider, heading))
    else {
        return Ground::default();
    };
    let tuning = &config.clearance;
    let columns = plane.columns(tuning.columns as usize, tuning.far_share);
    let from_y = rider.y.min(hook.y) + tuning.lift_m;
    // Down past the deepest point of the arc on the whole line, and the clearance under it.
    let depth_m = from_y - (hook.y - plane.radius_m) + tuning.clearance_m + tuning.lift_m;
    // SAFETY: the caller's contract.
    let profile =
        unsafe { engine::ground_profile(&columns, from_y, depth_m, engine::far_object(proxy)) };
    Ground {
        height_m: profile
            .first()
            .and_then(|column| column.ground_y)
            .map(|ground| rider.y - ground),
        clear_m: clearance::clear_radius(&plane, hook.y, &profile, tuning.clearance_m),
        bottom_m: clearance::bottom_clearance(&plane, hook.y, &profile, rider.distance(hook)),
    }
}
