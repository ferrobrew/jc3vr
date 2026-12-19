//! Breaking glass by hand: a palm or a held gun that strikes a window damages it the way a bullet
//! does, and a hard enough strike, or enough damage, brings the whole pane down. The design is in
//! `docs/mod/input/breaking-glass.md`, the engine side in `docs/engine/rendering/window-glass.md`.
//!
//! Window glass has no collision with the hand bodies or a held gun, but its shapes answer the
//! engine's ray queries with the glass material, which is how a bullet finds the windows it
//! damages ([`Bullet::OnBulletHitGlass`](jc3gi::equipment::weapon::Bullet::OnBulletHitGlass)).
//! So each tick, every striker (an empty hand's palm, and the muzzle end of a held gun,
//! [`strike::Striker`]) is swept from where it was on the last tick to where it is now, as the
//! bullet's own ray is cast: on the query layer, passing what bullets pass. The sweep is composed
//! in the cockpit frame, so a hand inside a moving car sweeps against the car's own glass rather
//! than the road behind it. A swing at [`StrikeTuning::min_speed_mps`] or faster whose sweep meets
//! glass strikes it. The swing's speed is the drawn striker's, but no faster than the player's own
//! controller moved it ([`strike::strike_speed`]), so a hand the composition carries into a pane
//! within a tick does not strike it, and a swing that starts from a palm intact glass holds
//! ([`physical_hands::held_at_glass`]) is the hand coming back out, not a strike. Slower than that,
//! the glass holds the palm as a wall does
//! ([`glass_stop`](crate::controllers::physical_hands::glass_stop)).
//!
//! 1. The panes the hit names are looked up as the bullet looks them up, and each takes a damage
//!    point where the sweep met it, in its own space, through the bullet's own damage call; the
//!    damage grows with the swing's speed ([`strike::hit_damage`]). Several strikes build cracks
//!    up as several bullets do.
//! 2. A strike at [`StrikeTuning::shatter_speed_mps`] or faster, or one that leaves the pane's
//!    damage at [`StrikeTuning::shatter_total`], brings the whole pane down. The game has no state
//!    for a window that is gone (its shader only cracks glass over), so the pane's model instance
//!    is hidden, and only when its model draws nothing but glass ([`engine::hide`]).
//! 3. The striking hand gets a haptic strike, and the game's melee impact against glass plays
//!    where the strike landed.
//!
//! The tick runs on the game thread at the start of the frame's render update
//! ([`main_thread_tick`]): the same thread and phase as the ammunition manager's deferred list,
//! which applies the bullets' window damage from their worker threads. It acts in every mode, on
//! foot and in a vehicle, under the controller scheme.

pub mod bullets;
pub mod config;
mod engine;
pub mod strike;
pub mod tuning;

use std::num::NonZeroUsize;

pub use config::GlassConfig;
use glam::Vec3;
use jc3gi::physics::{GameMaterialId, PhysicsSystem};
use jc3vr_body::controllers::{
    aim::{
        raycast,
        raycast::{CastOptions, RaycastError},
    },
    hands,
    hands::{ActiveHands, CockpitHand},
    haptics, held,
    held::HeldItem,
    scheme,
};
use jc3vr_core::{
    published::Stamp,
    thread_role::{self, ThreadRole},
};
use jc3vr_input::{
    frame,
    frame::{ControllerFrame, Hand, Pose},
    haptics::cues::Event,
};
use jc3vr_view::controllers::cockpit::CockpitTransform;
use parking_lot::Mutex;
use re_utilities::hook_library::HookLibrary;

use crate::controllers::{
    glass::{
        engine::{HideRefusal, Pane},
        strike::{Limiter, Outcome, STRIKERS, Sample, Striker, StrikerKind},
        tuning::{GLASS, GlassTuning, PanesTuning, StrikeTuning},
    },
    physical_hands,
    physical_hands::{palm::PalmBox, query, sounds, sounds::MeleeImpact, tuning::PHYSICAL_HANDS},
};

/// Why breaking glass stands down this tick.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum Idle {
    /// The controller scheme is not in effect, or the game is not in play.
    Disabled,
    /// The tick ran off the game thread.
    OffThread,
    /// No hands are tracked.
    NoHands,
}

impl Idle {
    pub const fn label(self) -> &'static str {
        match self {
            Idle::Disabled => "not in play under the controller scheme",
            Idle::OffThread => "the tick ran off the game thread",
            Idle::NoHands => "no tracked hands",
        }
    }
}

/// The last strike on glass.
#[derive(Debug, Copy, Clone, PartialEq)]
pub struct LastStrike {
    pub striker: Striker,
    pub speed_mps: f32,
    pub damage: f32,
    /// The pane's damage after the strike ([`strike::Accumulated::total`]).
    pub total: f32,
    pub outcome: Outcome,
    /// Whether a shatter hid the pane.
    pub hidden: bool,
}

/// Breaking glass's readout.
#[derive(Debug, Copy, Clone, PartialEq, Default)]
pub struct GlassStatus {
    /// Why it stands down, while it does.
    pub idle: Option<Idle>,
    /// Sweeps cast.
    pub sweeps: u64,
    /// Sweeps that met glass.
    pub glass_hits: u64,
    /// Glass hits that named no window pane.
    pub no_pane: u64,
    /// Glass hits whose drawn striker moved fast enough to strike, but the player's own swing did
    /// not.
    pub slow: u64,
    /// Damage points added.
    pub strikes: u64,
    /// Panes brought down.
    pub shatters: u64,
    /// Shatters refused because the pane's model draws more than glass.
    pub shared_models: u64,
    pub last: Option<LastStrike>,
    pub last_error: Option<RaycastError>,
}

pub fn hook_library() -> HookLibrary {
    bullets::hook_library()
}

pub fn status() -> GlassStatus {
    STATE.lock().status
}

/// Run breaking glass's tick.
///
/// # Safety
///
/// The game thread, outside the world update and the physics step.
pub unsafe fn main_thread_tick() {
    let active = scheme::is_controllers() && jc3vr_core::hooks::in_gameplay();
    let idle = if !active {
        Some(Idle::Disabled)
    } else if thread_role::current() != ThreadRole::Game {
        Some(Idle::OffThread)
    } else {
        None
    };
    if let Some(idle) = idle {
        STATE.lock().stand_down(idle);
        return;
    }
    let Some(hands) = hands::active_hands_raw() else {
        STATE.lock().stand_down(Idle::NoHands);
        return;
    };
    let glass = GLASS.get();
    let tuning = &glass.strike;
    let points = strikers(&hands, frame::latest().as_ref(), tuning);
    let frame = CockpitTransform::current(hands.head.position, hands.world_scale);
    let held = physical_hands::held_props();
    let at_glass = physical_hands::held_at_glass();
    let swings = {
        let mut state = STATE.lock();
        state.status.idle = None;
        let now_s = state.now_s();
        state.swings(points, at_glass, now_s, hands.world_scale, tuning)
    };
    for (striker, swing, now_s) in swings.into_iter().flatten() {
        let lead_m = match striker.kind {
            StrikerKind::Palm => tuning.palm_lead_m,
            StrikerKind::Weapon => tuning.tip_lead_m,
        } * frame.scale();
        let from = frame.point_to_world(swing.from);
        let to = frame.point_to_world(swing.to);
        let Some(sweep) = strike::sweep(from, to, lead_m) else {
            continue;
        };
        let velocity = frame
            .direction_to_world(swing.to - swing.from)
            .normalize_or_zero()
            * strike::strike_speed(swing.speed_mps, swing.own_mps);
        let ignore = held[striker.hand.index()].map_or(0, NonZeroUsize::get);
        // SAFETY: forwarded from the caller: the game thread outside the physics step; the ignored
        // object is a prop the hand holds this tick, or none.
        let hit = unsafe { cast_for_glass(&sweep, ignore) };
        let mut state = STATE.lock();
        state.status.sweeps += 1;
        let (at, panes) = match hit {
            Ok(Some(hit)) => hit,
            Ok(None) => continue,
            Err(e) => {
                state.status.last_error = Some(e);
                continue;
            }
        };
        state.status.glass_hits += 1;
        if panes.is_empty() {
            state.status.no_pane += 1;
            continue;
        }
        state.limiter.note(striker, now_s);
        let speed_mps = strike::strike_speed(swing.speed_mps, swing.own_mps);
        let Some(damage) = strike::hit_damage(speed_mps, tuning) else {
            state.status.slow += 1;
            tracing::info!(
                target: "controllers",
                striker = striker.label(),
                drawn_mps = swing.speed_mps,
                own_mps = swing.own_mps,
                "glass: a sweep met glass, but the player's own swing was too slow to strike it"
            );
            continue;
        };
        let mut shattered = false;
        for pane in panes {
            // SAFETY: forwarded from the caller; the pane was found this tick.
            let result = unsafe { state.strike(pane, at, speed_mps, damage, glass) };
            shattered |= result.hidden;
            state.status.last = Some(LastStrike {
                striker,
                speed_mps,
                damage: result.damage,
                total: result.total,
                outcome: result.outcome,
                hidden: result.hidden,
            });
        }
        drop(state);
        let scale = if shattered {
            1.0
        } else {
            damage / tuning.max_damage.max(f32::EPSILON)
        };
        haptics::play_scaled(striker.hand, Event::HandStrike, scale);
        // SAFETY: forwarded from the caller.
        let played = unsafe {
            sounds::melee_impact(
                at,
                velocity,
                GameMaterialId::EGameMaterialId_Glass as u32,
                true,
            )
        };
        if played == MeleeImpact::Silent {
            let mut state = STATE.lock();
            if !state.warned_silent {
                state.warned_silent = true;
                tracing::info!(
                    target: "controllers",
                    "glass: the player's melee impact has no sound for glass"
                );
            }
        }
    }
}

/// A striker's point on a tick, in the cockpit frame.
#[derive(Debug, Copy, Clone, PartialEq)]
struct StrikerPoint {
    at: Vec3,
    /// How fast the player's own controller moves the point, world metres per second: `None` when
    /// the runtime reported no velocity, and zero for a pose it only inferred.
    own_mps: Option<f32>,
}

/// Each striker's point this tick, in the cockpit frame, by [`Striker::index`]: an empty hand's
/// palm, and the muzzle end of the gun a hand holds, each with the speed the controller in `frame`
/// moves it at.
fn strikers(
    hands: &ActiveHands,
    frame: Option<&ControllerFrame>,
    tuning: &StrikeTuning,
) -> [Option<StrikerPoint>; STRIKERS] {
    let free = physical_hands::free_hands();
    let contents = held::contents();
    let mut points = [None; STRIKERS];
    for hand in Hand::BOTH {
        let Some(pose) = hands.hands[hand.index()] else {
            continue;
        };
        let point = |at: Vec3| StrikerPoint {
            at,
            own_mps: frame
                .and_then(|frame| own_speed(frame, hand, at - pose.grip.position))
                .map(|speed| speed * hands.world_scale),
        };
        if free[hand.index()] {
            let palm = PalmBox::from_wrist(pose.wrist, 1.0, &PHYSICAL_HANDS.get().palms);
            points[Striker::new(hand, StrikerKind::Palm).index()] = Some(point(palm.centre));
            continue;
        }
        let holding = contents[hand.index()];
        let holds_gun = holding.wielded || holding.item == Some(HeldItem::Weapon);
        if holds_gun {
            points[Striker::new(hand, StrikerKind::Weapon).index()] =
                Some(point(muzzle(hand, pose, tuning.pistol_reach_m)));
        }
    }
    points
}

/// How fast `hand`'s controller moves a point `offset` from its grip, cockpit metres per second, as
/// the runtime reports it: `None` without a reported velocity, and zero for a pose the runtime only
/// inferred, which never strikes.
fn own_speed(frame: &ControllerFrame, hand: Hand, offset: Vec3) -> Option<f32> {
    let grip = frame.hand(hand).grip;
    if !grip.is_tracked() {
        return Some(0.0);
    }
    let linear = grip.linear_velocity?;
    let angular = grip.angular_velocity.unwrap_or(Vec3::ZERO);
    Some(strike::point_speed(linear, angular, offset))
}

/// The muzzle end of the gun in `hand`: its measured muzzle for a long gun, or `pistol_reach_m`
/// ahead of the aim pose.
fn muzzle(hand: Hand, pose: CockpitHand, pistol_reach_m: f32) -> Vec3 {
    match held::long_gun_muzzle(hand) {
        Some(muzzle) => pose.wrist.position + pose.wrist.orientation * muzzle,
        None => ahead(pose.aim, pistol_reach_m),
    }
}

/// The point `distance` metres along `pose`'s forward.
fn ahead(pose: Pose, distance: f32) -> Vec3 {
    pose.position + pose.orientation * (Vec3::NEG_Z * distance)
}

/// Cast `sweep` as a bullet's ray is cast, and, when it meets glass, return where with the panes
/// the hit names.
///
/// # Safety
///
/// The game thread outside the physics step; `ignore` must be zero or a live game object.
unsafe fn cast_for_glass(
    sweep: &strike::Sweep,
    ignore: usize,
) -> Result<Option<(Vec3, Vec<Pane>)>, RaycastError> {
    let options = CastOptions {
        material: true,
        ..unsafe { CastOptions::ignoring_player(ignore) }.seeing_through()
    };
    // A pane brought down keeps its shapes, so without stepping past its hits it would shield
    // intact glass behind it.
    let end = sweep.origin + sweep.direction * sweep.length;
    let hit = query::continue_cast(sweep.origin, end, &options, |ray, length, options| unsafe {
        raycast::cast_on_with(
            ray,
            length,
            options,
            PhysicsSystem::QUERY_LAYER,
            |hit, info| {
                let glass = hit.material == Some(GameMaterialId::EGameMaterialId_Glass as u32);
                let hidden = glass && bullets::names_hidden_pane(&mut info.base);
                let panes = (glass && !hidden).then(|| engine::panes_hit(info, hit.position));
                ((hit.position, panes), hidden)
            },
        )
    })?;
    Ok(hit.and_then(|(point, panes)| panes.map(|panes| (point, panes))))
}

/// A striker's swing between two ticks, with how fast the player's own controller moved it.
#[derive(Debug, Copy, Clone, PartialEq)]
struct OwnSwing {
    /// Where it was, cockpit metres.
    from: Vec3,
    /// Where it is, cockpit metres.
    to: Vec3,
    /// How fast the drawn striker moved, world metres per second.
    speed_mps: f32,
    /// How fast the controller moved it at the end, world metres per second, when known.
    own_mps: Option<f32>,
}

/// What a strike did to one pane.
struct PaneStrike {
    damage: f32,
    total: f32,
    outcome: Outcome,
    hidden: bool,
}

/// One pane's strikes so far: the damage its point list did not take.
#[derive(Debug, Copy, Clone, PartialEq)]
struct PaneRecord {
    address: usize,
    excess: f32,
    last_s: f64,
}

struct State {
    /// The tick clock's start, set on the first tick.
    epoch: Option<Stamp>,
    samples: [Option<Sample>; STRIKERS],
    /// Whether intact glass held each striker's palm when it was sampled.
    held: [bool; STRIKERS],
    limiter: Limiter,
    panes: Vec<PaneRecord>,
    status: GlassStatus,
    warned_silent: bool,
}

impl State {
    /// Seconds on the tick clock.
    fn now_s(&mut self) -> f64 {
        self.epoch
            .get_or_insert_with(Stamp::now)
            .elapsed()
            .as_secs_f64()
    }

    fn stand_down(&mut self, idle: Idle) {
        self.samples = [None; STRIKERS];
        self.held = [false; STRIKERS];
        self.status.idle = Some(idle);
    }

    /// Note this tick's striker `points` at `now_s`, with which palms intact glass holds
    /// (`at_glass`, by hand), and return the swings fast enough to strike that the cooldown allows.
    /// A swing that starts from a palm the glass held is the hand coming back out of the pane.
    fn swings(
        &mut self,
        points: [Option<StrikerPoint>; STRIKERS],
        at_glass: [bool; 2],
        now_s: f64,
        world_scale: f32,
        tuning: &StrikeTuning,
    ) -> [Option<(Striker, OwnSwing, f64)>; STRIKERS] {
        Striker::ALL.map(|striker| {
            let i = striker.index();
            let point = points[i];
            let cur = point.map(|p| Sample {
                at: p.at,
                time_s: now_s,
            });
            let prev = std::mem::replace(&mut self.samples[i], cur);
            let held = striker.kind == StrikerKind::Palm && at_glass[striker.hand.index()];
            let was_held = std::mem::replace(&mut self.held[i], held);
            if was_held {
                return None;
            }
            let swing = strike::swing(prev?, cur?, world_scale, tuning.max_gap_s)?;
            strike::hit_damage(swing.speed_mps, tuning)?;
            self.limiter
                .ready(striker, now_s, tuning.cooldown_s)
                .then_some((
                    striker,
                    OwnSwing {
                        from: swing.from,
                        to: swing.to,
                        speed_mps: swing.speed_mps,
                        own_mps: point.and_then(|p| p.own_mps),
                    },
                    now_s,
                ))
        })
    }

    /// Strike `pane` at `at`, world space, with `damage` from a swing at `speed_mps`.
    ///
    /// # Safety
    ///
    /// The game thread, within the tick the pane was found in.
    unsafe fn strike(
        &mut self,
        pane: Pane,
        at: Vec3,
        speed_mps: f32,
        damage: f32,
        tuning: &GlassTuning,
    ) -> PaneStrike {
        let now_s = self.now_s();
        // SAFETY: forwarded from the caller.
        let (before, after) = unsafe {
            let local = engine::local_point(pane, at);
            let before = engine::point_total(pane);
            engine::add_damage(pane, local, damage);
            (before, engine::point_total(pane))
        };
        self.status.strikes += 1;
        let PanesTuning {
            memory_s,
            max_records,
        } = tuning.panes;
        self.panes
            .retain(|p| now_s - p.last_s <= f64::from(memory_s));
        let record = match self.panes.iter_mut().find(|p| p.address == pane.address()) {
            Some(record) => record,
            None => {
                if self.panes.len() >= max_records {
                    self.panes.remove(0);
                }
                self.panes.push(PaneRecord {
                    address: pane.address(),
                    excess: 0.0,
                    last_s: now_s,
                });
                self.panes.last_mut().expect("just pushed")
            }
        };
        let accumulated = strike::accumulate(before, after, damage, record.excess);
        record.excess = accumulated.excess;
        record.last_s = now_s;
        let outcome = strike::outcome(speed_mps, accumulated.total, &tuning.strike);
        // SAFETY: forwarded from the caller.
        let model = unsafe { pane.model_hash() };
        let mut hidden = false;
        match outcome {
            Outcome::Damage => {
                tracing::info!(
                    target: "controllers",
                    pane = format_args!("{:#x}", pane.address()),
                    model = format_args!("{model:#010x}"),
                    speed_mps,
                    damage,
                    total = accumulated.total,
                    "glass: a strike cracked a pane"
                );
            }
            Outcome::Shatter(cause) => {
                // SAFETY: forwarded from the caller.
                match unsafe { engine::hide(pane) } {
                    Ok(()) => {
                        hidden = true;
                        self.status.shatters += 1;
                        self.panes.retain(|p| p.address != pane.address());
                        tracing::info!(
                            target: "controllers",
                            pane = format_args!("{:#x}", pane.address()),
                            model = format_args!("{model:#010x}"),
                            speed_mps,
                            damage,
                            total = accumulated.total,
                            cause = cause.label(),
                            "glass: a strike brought a pane down"
                        );
                    }
                    Err(refusal) => {
                        if refusal == HideRefusal::SharedModel {
                            self.status.shared_models += 1;
                        }
                        tracing::info!(
                            target: "controllers",
                            pane = format_args!("{:#x}", pane.address()),
                            model = format_args!("{model:#010x}"),
                            cause = cause.label(),
                            reason = refusal.label(),
                            "glass: a pane would shatter but stays"
                        );
                    }
                }
            }
        }
        PaneStrike {
            damage,
            total: accumulated.total,
            outcome,
            hidden,
        }
    }
}

static STATE: Mutex<State> = Mutex::new(State {
    epoch: None,
    samples: [None; STRIKERS],
    held: [false; STRIKERS],
    limiter: Limiter::new(),
    panes: Vec::new(),
    status: GlassStatus {
        idle: None,
        sweeps: 0,
        glass_hits: 0,
        no_pane: 0,
        slow: 0,
        strikes: 0,
        shatters: 0,
        shared_models: 0,
        last: None,
        last_error: None,
    },
    warned_silent: false,
});
