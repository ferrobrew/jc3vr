//! The hand climbing's shared state between the tick's halves: the grips, the mantle and the fling
//! carrying the body, the readout, and the small readers both halves and the rest of the
//! controllers take.

use std::time::Duration;

use glam::{Affine3A, Quat, Vec3};
use jc3vr_body::controllers::{
    facts::climb::BodyFrame,
    fingers::{grip, grip::Grip as FingerGrip},
    grab::GrabVolume,
    mode,
    mode::{AirborneVariant, Mode, OnFootVariant},
    physics::rig::RigWatch,
};
use jc3vr_core::published::{Stamp, Step};
use jc3vr_input::frame::Hand;
use parking_lot::Mutex;

use crate::controllers::physical_hands::{
    climb::{
        engine,
        jump::{ClimbJump, JumpCheck, JumpRefusal, PushOffTuning, climb_jump},
        native::Context,
        solve::{
            Mantle, MantleCheck, MantleMotion, MantleStart, MantleTuning, carried, carried_turn,
            mantle_starts, pull_over,
        },
        tuning::CLIMB,
        types::{ClimbHandStatus, ClimbStatus, Hold, Landing},
    },
    grip_sources,
    physics::drive::Goal,
};

pub fn status() -> ClimbStatus {
    STATE.lock().status.clone()
}

/// Whether a hand grips the world, as the last pre-simulation step left it: the procedural body
/// hangs the legs while one does, and the bindings hold the jump and the move stick back from the
/// game. A grip held while the game holds the player in a stunt position moves no body, so it is
/// no climb.
pub fn climbing() -> bool {
    let state = STATE.lock();
    state.grips.iter().any(Option::is_some)
        && !state.held_by_game
        && state.stepped_lately(Stamp::now())
}

/// What each hand grips, as the last pre-simulation step left it, indexed by [`Hand::index`].
pub fn gripped() -> [Option<Hold>; 2] {
    let state = STATE.lock();
    if !state.stepped_lately(Stamp::now()) {
        return [None; 2];
    }
    state.grips.map(|grip| grip.map(|g| g.hold))
}

/// The last mantle that landed on a moving body, once: the stunt positions take the player into
/// a vehicle's stunt area from it. A landing older than a moment is dropped.
pub fn take_landing()
-> Option<crate::controllers::physical_hands::climb::native::LandingOffer<'static>> {
    let context = unsafe { engine::gate_context() };
    crate::controllers::physical_hands::climb::native::observe(context);
    crate::controllers::physical_hands::climb::native::take_landing(Stamp::now(), |landing| {
        (unsafe { engine::body_identity(landing.body) }) == Some(landing.identity)
    })
}

/// The static surface each hand reaches, as the palms' tick last found it: the hands push the body
/// up only from a surface under them, which may be written as the player's support
/// ([`crate::controllers::physical_hands::vault`]).
pub fn static_reaches() -> [Option<Hold>; 2] {
    let state = STATE.lock();
    let fresh = state.fresh(Stamp::now());
    state
        .status
        .hands
        .map(|h| h.reach.filter(|r| fresh && !r.moving))
}

/// The surface `hand` could climb: the one its reach found, while the hand grips nothing. A hand
/// that only presses into something its reach did not find offers nothing, since a grip there would
/// have nothing to hold. Called from the input tick.
pub fn reach_hold(hand: Hand) -> Option<Hold> {
    let state = STATE.lock();
    let i = hand.index();
    if !state.fresh(Stamp::now()) || state.grips[i].is_some() {
        return None;
    }
    state.status.hands[i].reach
}

/// Act on the input tick's grips: a grip pressed on the climb's grab volume asks the next step to
/// grip the surface in reach, and a released grip asks it to let go. Called from the input tick
/// after the tables, with each hand's held grip and the grab volume its press latched, and whether
/// a jump was pressed while the climb held the player ([`climbing`]): the bindings held that jump
/// back from the game, and the next step decides whether it starts the mantle or pushes off the
/// wall ([`climb_jump`]).
pub fn finish_tick(held: [bool; 2], grabs: [Option<GrabVolume>; 2], jump: bool) {
    crate::controllers::physical_hands::climb::native::observe(unsafe { engine::gate_context() });
    let mut state = STATE.lock();
    state.jump |= jump;
    let now = Stamp::now();
    let fresh = state.fresh(now);
    let input_mode = mode::current().mode;
    let allowed = matches!(
        input_mode,
        Mode::OnFoot(OnFootVariant::Ground) | Mode::Airborne(AirborneVariant::Falling)
    );
    if state
        .input_mode
        .is_some_and(|previous| previous != input_mode)
    {
        state.requests = [None; 2];
    }
    state.input_at = allowed.then_some(now);
    state.input_held = held.map(|h| h && allowed);
    state.input_mode = Some(input_mode);
    if !allowed {
        crate::controllers::physical_hands::climb::native::clear();
        state.requests = [None; 2];
        state.drop_all("the player left physical climbing input");
        state.finish_climb();
        return;
    }
    for hand in Hand::BOTH {
        let i = hand.index();
        if state.grips[i].is_some() && state.stepped_lately(now) {
            grip::declare(hand, FingerGrip::new(grip_sources::CLIMB));
        }
        if !held[i] {
            if state.grips[i].is_some() || matches!(state.requests[i], Some(Request::Grip(_))) {
                state.requests[i] = Some(Request::Release);
            }
            continue;
        }
        if grabs[i] != Some(GrabVolume::Climb) || state.grips[i].is_some() {
            continue;
        }
        if let Some(reach) = state.status.hands[i].reach.filter(|_| fresh)
            && state.requests[i].is_none()
        {
            state.requests[i] = Some(Request::Grip(reach));
        }
    }
}

pub fn stand_down() {
    crate::controllers::physical_hands::climb::native::clear();
    let mut state = STATE.lock();
    state.requests = [None; 2];
    state.input_at = None;
    state.input_mode = None;
    state.input_held = [false; 2];
    state.drop_all("the hand input stood down");
    state.finish_climb();
    state.palms = [None; 2];
    state.pressing = [false; 2];
    state.published = None;
    state.status.hands = [ClimbHandStatus::default(); 2];
}

/// How often the climb is written to the debug log.
pub(super) const LOG_PERIOD: Duration = Duration::from_secs(1);

#[derive(Debug, Copy, Clone, PartialEq)]
pub(super) enum Request {
    Grip(Hold),
    Release,
}

#[derive(Debug, Copy, Clone, PartialEq)]
pub(super) enum Event {
    Gripped,
    Released,
    /// A release that flung the body, at this share of the fastest fling.
    Flung(f32),
}

impl Grip {
    /// Whether the gripped body is still one the step may write as the player's ground: a static
    /// grip's body still static, a moving grip's body still there.
    ///
    /// # Safety
    ///
    /// The thread that steps the physics world, outside the step.
    pub(super) unsafe fn body_holds(&self) -> bool {
        unsafe { self.hold.valid() }
    }

    /// Where a grip on a moving body has been carried since the hand took hold, or `None` for a
    /// static grip or a body that is gone.
    ///
    /// # Safety
    ///
    /// The thread that steps the physics world, outside the step.
    pub(super) unsafe fn carried(&self) -> Option<Carried> {
        let from = self.frame?;
        if !unsafe { self.hold.valid() } {
            return None;
        }
        let now = unsafe { engine::body_frame(self.hold.body) }?;
        let point = carried(from, now.transform, self.hold.point);
        Some(Carried {
            point,
            pin: (
                carried(from, now.transform, self.pin.0),
                carried_turn(from, now.transform) * self.pin.1,
            ),
            velocity: now.point_velocity(point),
            frame: now.transform,
        })
    }
}

/// A grip on a moving body, carried with it.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(super) struct Carried {
    /// The gripped point, where the body has carried it.
    pub(super) point: Vec3,
    /// The hand body's pin, carried with the body.
    pub(super) pin: (Vec3, Quat),
    /// The gripped point's velocity.
    pub(super) velocity: Vec3,
    /// The body's transform now.
    pub(super) frame: Affine3A,
}

/// A fling still carrying the body after its release.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(super) struct Carry {
    /// The velocity the release kept.
    pub(super) kept: Vec3,
    /// The steps since the release.
    pub(super) steps: u32,
}

/// A hand gripping the world.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(super) struct Grip {
    pub(super) hand: Hand,
    pub(super) hold: Hold,
    /// Whether the gripped surface is a ledge's top a mantle may carry the body over, judged at
    /// the grip ([`is_ledge`](crate::controllers::physical_hands::climb::solve::is_ledge)).
    pub(super) ledge: bool,
    /// Where the player's body was when the hand took hold, game space.
    pub(super) body: Vec3,
    /// Where the palm was in the rig when it took hold, world metres.
    pub(super) palm: Vec3,
    /// Where the hand's body was when it took hold, where it stays.
    pub(super) pin: (Vec3, Quat),
    /// The gripped body's transform when the hand took hold, for a body that moves.
    pub(super) frame: Option<Affine3A>,
    /// The rig the grip was taken in ([`State::rig_epoch`]).
    pub(super) rig_epoch: u64,
    /// How many steps in a row the hand's body has not acted.
    pub(super) missing_steps: u32,
}

#[derive(Clone, Copy)]
pub(super) struct MantleFrame {
    pub owner: Hold,
    pub transform: Affine3A,
}

impl MantleFrame {
    pub fn completion(self, context: Context, feet: Vec3) -> Landing {
        Landing {
            body: self.owner.body,
            identity: self.owner.identity,
            character: context.character,
            proxy: context.proxy,
            epoch: context.epoch,
            feet,
        }
    }
}

pub(super) struct MantleTick<'a> {
    pub feet: Vec3,
    pub supported: bool,
    pub stands: bool,
    pub tuning: &'a MantleTuning,
    /// How a jump with only a wall in hand pushes off it.
    pub push_off: PushOffTuning,
    pub max_steps: u32,
    pub(crate) max_carry_speed_mps: f32,
    pub context: Option<Context>,
}

#[derive(Debug, Copy, Clone, PartialEq)]
pub(super) struct ClimbMotion {
    pub velocity: Vec3,
    pub carry: Vec3,
    pub ground: Hold,
}

pub(super) enum MantleStep {
    Inactive,
    Move(ClimbMotion),
    Completed(Option<(Hold, Landing)>),
    Cancelled(&'static str),
    /// A jump pushes the body off the wall the hands hold: let go, the body leaving at this
    /// velocity relative to what the hands gripped.
    PushOff(Vec3),
}

pub(super) struct State {
    pub(super) requests: [Option<Request>; 2],
    pub(super) grips: [Option<Grip>; 2],
    /// Each driven hand's palm in the rig, world metres.
    pub(super) palms: [Option<Vec3>; 2],
    /// Whether each driven hand's body presses into something that holds it back.
    pub(super) pressing: [bool; 2],
    /// The body's facing and the recenter count the palms were last published with.
    pub(super) rig: RigWatch,
    /// Counts the recenters and snap turns that moved the rig under the palms.
    pub(super) rig_epoch: u64,
    pub(super) published: Option<Stamp>,
    /// The physics step the palms' tick last ran at, whether or not it published a player.
    pub(super) published_step: Option<Step>,
    pub(super) stepped: Option<Stamp>,
    pub(super) climbing: bool,
    pub(super) mantle: Option<Mantle>,
    pub(super) mantle_steps: u32,
    pub(super) mantle_frame: Option<MantleFrame>,
    pub(super) player: Option<(usize, usize)>,
    pub(super) smoothed: Vec3,
    pub(super) smoothed_carry: Vec3,
    pub(super) motion_grips: [Option<Hold>; 2],
    pub(super) input_at: Option<Stamp>,
    pub(super) input_held: [bool; 2],
    pub(super) input_mode: Option<Mode>,
    /// The feet's height when the climb started.
    pub(super) start_feet_y: f32,
    /// The fling still carrying the body, if one is.
    pub(super) carry: Option<Carry>,
    pub(super) events: Vec<(Hand, Event)>,
    pub(super) epoch: u64,
    pub(super) warned_mode: bool,
    pub(super) logged_at: Option<Stamp>,
    /// Whether the game held the player in a stunt position on the last step.
    pub(super) held_by_game: bool,
    /// A jump pressed while the climb held the player, which the next step decides on
    /// ([`climb_jump`]): the mantle, a push off the wall, or nothing.
    pub(super) jump: bool,
    pub(super) status: ClimbStatus,
}

impl State {
    pub(super) fn observe_movement_owner(&mut self, native: bool) {
        if native && !self.held_by_game {
            self.drop_all("the game took ownership of the player's movement");
            self.carry = None;
            self.finish_climb();
        }
        self.held_by_game = native;
    }

    pub(super) fn mantle_owner_valid(&self, valid: impl FnOnce(Hold) -> bool) -> bool {
        self.mantle_frame.is_none_or(|frame| valid(frame.owner))
    }

    /// The mantle's part of the step, with the jump pressed under the climb, which may start the
    /// mantle or push off the wall instead ([`climb_jump`]). `body` reads a gripped body's
    /// validity and frame now.
    pub(super) fn step_mantle(
        &mut self,
        tick: MantleTick<'_>,
        mut body: impl FnMut(Hold) -> (bool, Option<BodyFrame>),
    ) -> MantleStep {
        // The highest gripped ledge's top, where its body has carried it, while no mantle is under
        // way.
        let ledge = match self.ledge_grip().filter(|_| self.mantle.is_none()) {
            Some(grip) => {
                let (valid, frame) = body(grip.hold);
                if !valid {
                    return MantleStep::Cancelled("the mantle's body changed");
                }
                let top = grip
                    .frame
                    .zip(frame)
                    .map_or(grip.hold.point, |(from, now)| {
                        carried(from, now.transform, grip.hold.point)
                    });
                Some((grip, frame, top))
            }
            None => None,
        };
        let jump = std::mem::take(&mut self.jump).then(|| {
            let check = JumpCheck {
                mantling: self.mantle.is_some(),
                top: ledge.map(|(_, _, top)| top),
                feet: tick.feet,
                walls: self.walls(&mut body),
            };
            (
                climb_jump(&check, tick.tuning, &tick.push_off),
                ledge.map_or(f32::NAN, |(_, _, top)| top.y - tick.feet.y),
            )
        });
        if let Some((Ok(ClimbJump::PushOff(velocity)), _)) = jump {
            return MantleStep::PushOff(velocity);
        }
        if let Some((grip, frame, top)) = ledge {
            let pull_over_m = self.ledge_pull_over(top, tick.feet);
            let check = MantleCheck {
                feet_y: tick.feet.y,
                top_y: top.y,
                rise_mps: (self.smoothed - self.smoothed_carry).y,
                climbed_m: tick.feet.y - self.start_feet_y,
                supported: tick.supported,
                pull_over_m,
            };
            let started = match jump {
                Some((Ok(ClimbJump::Mantle(mantle)), _)) => Some((MantleStart::Jump, mantle)),
                _ => mantle_starts(&check, tick.tuning).zip(Mantle::start(top, tick.feet)),
            };
            if let Some((start, mantle)) = started {
                tracing::info!(
                    top = ?top,
                    feet = ?tick.feet,
                    feet_below_top_m = top.y - tick.feet.y,
                    rise_mps = check.rise_mps,
                    pull_over_m,
                    why = start.label(),
                    "hand climbing: mantling over a ledge"
                );
                self.mantle = Some(mantle);
                self.mantle_frame = Some(MantleFrame {
                    owner: grip.hold,
                    transform: frame.map_or(Affine3A::IDENTITY, |f| f.transform),
                });
                self.mantle_steps = 0;
                self.status.mantles += 1;
            }
        }
        if let Some((Err(refusal), feet_below_top_m)) = jump
            && (refusal == JumpRefusal::Mantling || self.mantle.is_none())
        {
            log_jump_refused(refusal, feet_below_top_m);
        }
        let mut carry = Vec3::ZERO;
        if let Some(captured) = self.mantle_frame {
            let (valid, now) = body(captured.owner);
            if !valid || (captured.owner.moving && now.is_none()) {
                return MantleStep::Cancelled("the mantle's body changed");
            }
            if let (Some(mantle), Some(now)) = (self.mantle.as_mut(), now) {
                let turn = carried_turn(captured.transform, now.transform);
                mantle.top = carried(captured.transform, now.transform, mantle.top);
                carry = now
                    .point_velocity(mantle.top)
                    .clamp_length_max(tick.max_carry_speed_mps.max(0.0));
                let over = turn * Vec3::new(mantle.over.x, 0.0, mantle.over.y);
                mantle.over = glam::Vec2::new(over.x, over.z).normalize_or_zero();
                self.mantle_frame = Some(MantleFrame {
                    transform: now.transform,
                    ..captured
                });
            }
        }
        let Some(mantle) = self.mantle else {
            return MantleStep::Inactive;
        };
        self.mantle_steps += 1;
        let landed = mantle.landed(tick.feet, tick.stands, tick.tuning);
        let motion = mantle.motion(tick.feet, tick.tuning);
        if landed || motion == MantleMotion::Arrived {
            let past = glam::Vec2::new(tick.feet.x - mantle.top.x, tick.feet.z - mantle.top.z)
                .dot(mantle.over);
            tracing::info!(
                feet = ?tick.feet,
                stood = landed,
                past_edge_m = past,
                "hand climbing: mantled onto the ledge"
            );
            return MantleStep::Completed(
                self.mantle_frame
                    .filter(|f| f.owner.moving)
                    .zip(tick.context)
                    .map(|(captured, context)| {
                        (captured.owner, captured.completion(context, tick.feet))
                    }),
            );
        }
        if self.mantle_steps > tick.max_steps {
            return MantleStep::Cancelled("the mantle did not reach the ledge's top");
        }
        match motion {
            MantleMotion::Move(velocity) => match self.mantle_frame {
                Some(captured) => MantleStep::Move(ClimbMotion {
                    velocity: velocity + carry,
                    carry,
                    ground: captured.owner,
                }),
                None => MantleStep::Cancelled("the mantle has no support owner"),
            },
            MantleMotion::Arrived => unreachable!(),
        }
    }

    pub(super) fn fresh(&self, now: Stamp) -> bool {
        CLIMB.get().climb.stale_after().holds(self.published, now)
    }

    pub(super) fn stepped_lately(&self, now: Stamp) -> bool {
        CLIMB.get().climb.stale_after().holds(self.stepped, now)
    }

    /// How far the hands on a ledge's top have drawn back toward the body along the way over from
    /// `feet` to `top` since they took hold, the furthest of them, metres ([`pull_over`]).
    pub(super) fn ledge_pull_over(&self, top: Vec3, feet: Vec3) -> f32 {
        self.grips
            .iter()
            .flatten()
            .filter(|g| g.ledge && g.rig_epoch == self.rig_epoch)
            .filter_map(|g| Some(pull_over(g.palm, self.palms[g.hand.index()]?, top, feet)))
            .fold(0.0, f32::max)
    }

    /// The grip on the highest ledge's top.
    pub(super) fn ledge_grip(&self) -> Option<Grip> {
        self.grips
            .iter()
            .flatten()
            .filter(|g| g.ledge)
            .max_by(|a, b| a.hold.point.y.total_cmp(&b.hold.point.y))
            .copied()
    }

    /// The normal of each surface a hand grips that is no ledge's top, toward the hand, as the
    /// surface faces now: a moving body's turned with it since the hand took hold, and none for a
    /// moving body `body` finds gone.
    fn walls(&self, body: &mut impl FnMut(Hold) -> (bool, Option<BodyFrame>)) -> [Option<Vec3>; 2] {
        self.grips.map(|grip| {
            let grip = grip.filter(|g| !g.ledge)?;
            let Some(from) = grip.frame else {
                return Some(grip.hold.normal);
            };
            let (valid, now) = body(grip.hold);
            let now = now.filter(|_| valid)?;
            Some(carried_turn(from, now.transform) * grip.hold.normal)
        })
    }

    /// The step's part while the game holds the player in a stunt position: each grip holds its
    /// hand where it took hold, carried with a moving body, and nothing moves the player.
    ///
    /// # Safety
    ///
    /// The thread that steps the physics world, outside the step.
    pub(super) unsafe fn hold_only(&mut self) -> [Option<Goal>; 2] {
        self.finish_climb();
        for hand in Hand::BOTH {
            self.status.hands[hand.index()].grip = self.grips[hand.index()].map(|g| g.hold);
        }
        self.grips.map(|grip| {
            let grip = grip?;
            // SAFETY: forwarded from the caller.
            let (position, orientation) = unsafe { grip.carried() }.map_or(grip.pin, |c| c.pin);
            Some(Goal {
                position,
                orientation,
            })
        })
    }

    pub(super) fn drop_hand(&mut self, hand: Hand, reason: &'static str) {
        if self.grips[hand.index()].take().is_none() {
            return;
        }
        self.status.drops += 1;
        self.status.last_drop = Some(reason);
        self.events.push((hand, Event::Released));
        tracing::info!(
            hand = hand.label(),
            reason,
            "hand climbing: a grip was let go"
        );
    }

    pub(super) fn drop_all(&mut self, reason: &'static str) {
        for hand in Hand::BOTH {
            self.drop_hand(hand, reason);
        }
    }

    /// Forget the climb once no hand grips.
    pub(super) fn finish_climb(&mut self) {
        self.finish_climb_with(
            Stamp::now(),
            crate::controllers::physical_hands::climb::native::finish_grips,
        );
    }

    pub(super) fn finish_climb_with(&mut self, now: Stamp, finish_grips: impl FnOnce(Stamp)) {
        if std::mem::take(&mut self.jump) {
            log_jump_refused(JumpRefusal::Ended, f32::NAN);
        }
        if self.climbing {
            tracing::info!("hand climbing: climbing ends");
        }
        self.climbing = false;
        self.mantle = None;
        self.mantle_steps = 0;
        self.mantle_frame = None;
        self.smoothed = Vec3::ZERO;
        self.smoothed_carry = Vec3::ZERO;
        self.motion_grips = [None; 2];
        finish_grips(now);
        self.status.climbing = false;
        self.status.mantling = false;
        self.status.velocity = Vec3::ZERO;
        for hand in &mut self.status.hands {
            hand.grip = None;
        }
    }
}

/// Log a jump pressed under the climb that started no mantle: the bindings held it back from the
/// game, so it did nothing. `feet_below_top_m` is how far the feet were below the gripped ledge's
/// top, or NaN without one.
fn log_jump_refused(refusal: JumpRefusal, feet_below_top_m: f32) {
    tracing::info!(
        why = refusal.label(),
        feet_below_top_m,
        "hand climbing: a jump under the climb did not mantle and is held back from the game"
    );
}

#[cfg(test)]
mod tests;

pub(super) static STATE: Mutex<State> = Mutex::new(State::new());

impl State {
    pub(super) const fn new() -> Self {
        Self {
            requests: [None; 2],
            grips: [None; 2],
            palms: [None; 2],
            pressing: [false; 2],
            rig: RigWatch::new(),
            rig_epoch: 0,
            published: None,
            published_step: None,
            stepped: None,
            climbing: false,
            mantle: None,
            mantle_steps: 0,
            mantle_frame: None,
            player: None,
            smoothed: Vec3::ZERO,
            smoothed_carry: Vec3::ZERO,
            motion_grips: [None; 2],
            input_at: None,
            input_held: [false; 2],
            input_mode: None,
            start_feet_y: 0.0,
            carry: None,
            events: Vec::new(),
            epoch: 0,
            warned_mode: false,
            logged_at: None,
            held_by_game: false,
            jump: false,
            status: ClimbStatus {
                climbing: false,
                mantling: false,
                hands: [ClimbHandStatus {
                    reach: None,
                    grip: None,
                }; 2],
                velocity: Vec3::ZERO,
                gap_m: 0.0,
                in_air: None,
                grips: 0,
                moving_grips: 0,
                releases: 0,
                mantles: 0,
                push_offs: 0,
                drops: 0,
                last_drop: None,
                last_fling_mps: None,
                last_push_off_mps: None,
                last_error: None,
            },
        }
    }
}
