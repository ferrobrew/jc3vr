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
use jc3vr_core::published::{Stamp, Step, Window};
use jc3vr_input::frame::Hand;
use parking_lot::Mutex;

use crate::controllers::physical_hands::{
    climb::{
        engine,
        jump::{ClimbJump, JumpCheck, JumpRefusal, JumpRoute, PushOffTuning, climb_jump},
        native::Context,
        solve::{
            Mantle, MantleCheck, MantleMotion, MantleStart, MantleTuning, carried, carried_turn,
            mantle_starts, pull_over, slope_follow,
        },
        tuning::{CLIMB, HandClimbTuning},
        types::{ClimbHandStatus, ClimbStatus, Hold, Landing},
    },
    config::PHYSICAL_HANDS_CONFIG,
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

/// Whether a hand took hold of the world while the grapple's line carried the player, and still holds
/// him ([`climbing`]): the line is to be let go of. A line fired from a hold is not, since it pulls the
/// hands off instead.
pub fn caught_from_line() -> bool {
    climbing() && STATE.lock().line.caught
}

/// Whether a hand holds the player ([`climbing`]) while he hangs on the wall a grapple's reel ended at,
/// and is to take him from there.
pub fn caught_from_wall() -> bool {
    climbing() && mode::on_wall() && catches_off_grapple()
}

/// Whether the hands catch holds off the grapple
/// ([`PhysicalHandsConfig::climb_from_line`](crate::controllers::physical_hands::PhysicalHandsConfig::climb_from_line)).
pub(super) fn catches_off_grapple() -> bool {
    PHYSICAL_HANDS_CONFIG.query(|config| config.climb_from_line)
}

/// Who a jump pressed now would go to, while the climb holds the player ([`climbing`]): the bindings
/// let the game have the press where the climb has nothing for a player who stands, and hold it back
/// otherwise. `None` off the climb.
pub fn jump_route() -> Option<JumpRoute> {
    if !climbing() {
        return None;
    }
    STATE.lock().jump_route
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

/// Whether the surface `hand` could climb ([`reach_hold`]) rushes past it on the grapple's line, so
/// that only a hand that has just closed is to catch it.
pub fn rushes_past(hand: Hand) -> bool {
    STATE.lock().passing_mps[hand.index()] > CLIMB.get().climb.line_fist_max_speed_mps
}

/// A jump pressed while the climb held the player ([`climbing`]), by who the bindings gave it to.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum ClimbPress {
    /// The climb: held back from the game, and the next step decides whether it starts the mantle
    /// or pushes off the wall ([`climb_jump`]).
    Climb,
    /// The game ([`JumpRoute::Game`]): the hands let go, so the body leaves with its jump.
    Game,
}

/// Act on the input tick's grips: a grip pressed on the climb's grab volume asks the next step to
/// grip the surface in reach, and a released grip asks it to let go. Called from the input tick
/// after the tables, with each hand's held grip and the grab volume its press latched, and the jump
/// pressed while the climb held the player, if one was.
pub fn finish_tick(held: [bool; 2], grabs: [Option<GrabVolume>; 2], jump: Option<ClimbPress>) {
    crate::controllers::physical_hands::climb::native::observe(unsafe { engine::gate_context() });
    let mut state = STATE.lock();
    match jump {
        Some(ClimbPress::Climb) => state.jump = true,
        Some(ClimbPress::Game) => state.let_go_for_jump(),
        None => {}
    }
    let now = Stamp::now();
    let fresh = state.fresh(now);
    let detection = mode::current();
    let input_mode = detection.mode;
    if state.line.step(detection.traversal.is_some()) {
        // A line fired from a hold pulls the hands off it. Each takes hold again only once it has
        // opened, since a latched grip asks for nothing.
        state.requests = [None; 2];
        state.drop_all("the grapple's line took the player");
        state.finish_climb();
    }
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

/// The grapple's line as the climb follows it: it pulls the hands off what they held as it takes the
/// player, and a hand that takes hold after that ends it.
#[derive(Debug, Copy, Clone, PartialEq, Eq, Default)]
pub(super) struct Line {
    /// Whether the line carries the player, or winds up to.
    carries: bool,
    /// Whether a hand has taken hold since the line took the player.
    caught: bool,
}

impl Line {
    const fn new() -> Self {
        Self {
            carries: false,
            caught: false,
        }
    }

    /// Follow the line through an input tick: whether it `carries` the player. Returns whether it took
    /// him on this tick.
    fn step(&mut self, carries: bool) -> bool {
        let took = carries && !self.carries;
        self.carries = carries;
        self.caught &= carries;
        took
    }

    /// Note that a hand took hold. Returns whether it caught the hold off the line.
    pub(super) fn note_grip(&mut self) -> bool {
        self.caught |= self.carries;
        self.carries
    }
}

/// The body's settling under the hands after a hand caught a hold off the grapple.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(super) struct Settling {
    /// When a hand last caught one.
    since: Stamp,
    /// How far each gripping hand's controller was from where the hand holds on, as it took hold.
    held_off: [Option<Vec3>; 2],
    /// The rig's epoch ([`State::rig_epoch`]) those were taken in.
    rig_epoch: u64,
    /// The furthest the controllers have strayed from the hands, metres.
    strayed_m: f32,
}

impl Settling {
    /// How much further the controllers are from their hands now than as the hands took hold, on the
    /// average over the hands that hold on: `off` by hand.
    fn error(&mut self, off: [Option<Vec3>; 2]) -> Vec3 {
        let mut errors = Vec3::ZERO;
        let mut count = 0.0;
        for (held, off) in self.held_off.iter_mut().zip(off) {
            let Some(off) = off else {
                *held = None;
                continue;
            };
            errors += off - *held.get_or_insert(off);
            count += 1.0;
        }
        if count > 0.0 {
            errors / count
        } else {
            Vec3::ZERO
        }
    }
}

/// The least the way left must shrink for a mantle to have made headway, metres: a numerical
/// tolerance, far under what a step of any mantle covers.
const HEADWAY_M: f32 = 0.005;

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
    /// How far the hand would have the body from where the grip holds it ([`Grip::body`]), with the
    /// palm at `palm` in the rig and the gripped point `carried` there by its body.
    pub(super) fn follow(&self, palm: Vec3, carried: Option<Vec3>, min_face_level: f32) -> Vec3 {
        let moved = carried.map_or(Vec3::ZERO, |point| point - self.hold.point);
        let along = slope_follow((self.palm - palm).y, self.hold.normal, min_face_level);
        moved + along + self.palm - palm
    }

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
    /// Whether there is something to stand on past the top a mantle goes over.
    pub ground: &'a dyn Fn(&Mantle) -> bool,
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
    /// The mantle can get no further: the hands hold the body where it got to.
    Blocked,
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
    /// How fast the surface in each hand's reach passes the player on the grapple's line, metres per
    /// second.
    pub(super) passing_mps: [f32; 2],
    /// The body's facing and the recenter count the palms were last published with.
    pub(super) rig: RigWatch,
    /// Counts what made the grips hold the body from where it is: the recenters and snap turns that
    /// moved the rig under the palms, and the mantles that gave up part of the way.
    pub(super) rig_epoch: u64,
    pub(super) published: Option<Stamp>,
    /// The physics step the palms' tick last ran at, whether or not it published a player.
    pub(super) published_step: Option<Step>,
    pub(super) stepped: Option<Stamp>,
    pub(super) climbing: bool,
    pub(super) mantle: Option<Mantle>,
    pub(super) mantle_steps: u32,
    /// The least way the mantle has had left to go, metres, and the step it got there on.
    pub(super) mantle_headway: (f32, u32),
    pub(super) mantle_frame: Option<MantleFrame>,
    /// The addresses of the player's character and its proxy, identities only.
    pub(super) player: Option<(usize, usize)>,
    pub(super) smoothed: Vec3,
    pub(super) smoothed_carry: Vec3,
    pub(super) motion_grips: [Option<Hold>; 2],
    pub(super) input_at: Option<Stamp>,
    pub(super) input_held: [bool; 2],
    pub(super) input_mode: Option<Mode>,
    /// The line, as the input tick follows it.
    pub(super) line: Line,
    /// The body's settling under the hands after a catch off the grapple.
    pub(super) settling: Option<Settling>,
    /// Whether the player last hung on the wall a grapple's reel ended at, until the game's own search
    /// for his support finds none: it counts him as supported there, and for a moment after.
    pub(super) hung_on_wall: bool,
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
    /// Who a jump pressed now would go to, as the last step found it.
    pub(super) jump_route: Option<JumpRoute>,
    /// Whether this climb has logged that a mantle found no ground past the top.
    pub(super) no_ground_logged: bool,
    pub(super) status: ClimbStatus,
}

impl State {
    /// Note that a hand caught a hold off the grapple: the body settles under the hands from here. A
    /// second hand's catch keeps what the first has left to settle.
    pub(super) fn note_catch(&mut self) {
        let since = Stamp::now();
        let rig_epoch = self.rig_epoch;
        self.settling
            .get_or_insert(Settling {
                since,
                held_off: [None; 2],
                rig_epoch,
                strayed_m: 0.0,
            })
            .since = since;
    }

    pub(super) fn observe_movement_owner(&mut self, native: bool) {
        if native && !self.held_by_game {
            self.drop_all("the game took ownership of the player's movement");
            self.carry = None;
            self.finish_climb();
        }
        self.held_by_game = native;
    }

    /// Move where the grips hold the body, at `body` now, for a while after a catch off the grapple, so
    /// that the controllers, at `tracked` in the world, stay on the hands that hold on. The palms alone
    /// cannot tell: they are the rig's, and it is the rig that moves with the player's posture.
    ///
    /// The grips hold the body afresh from where it is each time, so a wall or a floor that holds it
    /// back leaves nothing to build up.
    ///
    /// # Safety
    ///
    /// The game thread, outside the physics step.
    pub(super) unsafe fn settle_hands(
        &mut self,
        tracked: [Option<Vec3>; 2],
        body: Vec3,
        tuning: &HandClimbTuning,
    ) {
        let window = Window::new(Duration::from_secs_f32(tuning.catch_settle_s));
        let Some(mut settling) = self.settling.take() else {
            return;
        };
        if self.mantle.is_some() || !window.holds(settling.since, Stamp::now()) {
            tracing::info!(
                strayed_m = settling.strayed_m,
                mantling = self.mantle.is_some(),
                "hand climbing: the body settled under the hands after a catch"
            );
            return;
        }
        if settling.rig_epoch != self.rig_epoch {
            // A recenter or a snap turn moved the controllers without the hands moving.
            settling.rig_epoch = self.rig_epoch;
            settling.held_off = [None; 2];
        }
        // SAFETY: forwarded from the caller.
        let carried = self
            .grips
            .map(|grip| grip.and_then(|g| unsafe { g.carried() }));
        let off = Hand::BOTH.map(|hand| {
            let i = hand.index();
            let pin = carried[i].map_or(self.grips[i]?.pin.0, |c| c.pin.0);
            Some(tracked[i]? - pin)
        });
        let error = settling.error(off);
        settling.strayed_m = settling.strayed_m.max(error.length());
        let back = error * tuning.catch_settle_gain;
        if back.is_finite() {
            for (i, grip) in self.grips.iter_mut().enumerate() {
                let (Some(grip), Some(palm)) = (grip, self.palms[i]) else {
                    continue;
                };
                // Where the hands took hold in the rig stays, since the mantle measures their pull from
                // there.
                let carried = carried[i].map(|c| c.point);
                grip.body = body - back - grip.follow(palm, carried, tuning.min_face_level);
            }
        }
        self.settling = Some(settling);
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
        let check = JumpCheck {
            mantling: self.mantle.is_some(),
            top: ledge.map(|(_, _, top)| top),
            feet: tick.feet,
            standing: tick.supported,
            walls: self.walls(&mut body),
        };
        let route = climb_jump(&check, tick.tuning, &tick.push_off, tick.ground);
        self.jump_route = Some(JumpRoute::of(&route));
        let jump = std::mem::take(&mut self.jump).then(|| {
            (
                match route {
                    Ok(ClimbJump::Game) => Err(JumpRefusal::Standing),
                    route => route,
                },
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
                _ => mantle_starts(&check, tick.tuning)
                    .zip(Mantle::start(top, tick.feet))
                    .filter(|(_, mantle)| {
                        let ground = (tick.ground)(mantle);
                        if !ground && !std::mem::replace(&mut self.no_ground_logged, true) {
                            tracing::info!(
                                top = ?top,
                                feet = ?tick.feet,
                                "hand climbing: no mantle over a top with no ground past it"
                            );
                        }
                        ground
                    }),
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
                self.mantle_headway = (f32::INFINITY, 0);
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
        let left = mantle.remaining(tick.feet, tick.tuning);
        if left < self.mantle_headway.0 - HEADWAY_M {
            self.mantle_headway = (left, self.mantle_steps);
        }
        if self.mantle_steps > tick.max_steps
            || self.mantle_steps - self.mantle_headway.1 > tick.tuning.stall_steps
        {
            tracing::info!(
                feet = ?tick.feet,
                top = ?mantle.top,
                left_m = left,
                steps = self.mantle_steps,
                "hand climbing: the mantle could get no further; the hands hold on"
            );
            self.give_up_mantle();
            return MantleStep::Blocked;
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

    /// End the mantle and leave the hands holding on: they hold the body from wherever it got to,
    /// as they do after a jump of the rig, rather than draw it back to where they took hold.
    fn give_up_mantle(&mut self) {
        self.mantle = None;
        self.mantle_steps = 0;
        self.mantle_frame = None;
        // The mantle's own rise is not the hands', and must not start the next one.
        self.smoothed = Vec3::ZERO;
        self.smoothed_carry = Vec3::ZERO;
        self.rig_epoch += 1;
    }

    /// Let go for a jump that is the game's: the press goes to the game, whose jump the hands would
    /// hold the body back from.
    fn let_go_for_jump(&mut self) {
        tracing::info!(
            "hand climbing: a jump pressed standing with no mantle to take goes to the game"
        );
        self.requests = [None; 2];
        self.drop_all("the game's jump took the body");
        self.finish_climb();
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
        self.jump_route = None;
        self.no_ground_logged = false;
        self.settling = None;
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
            passing_mps: [0.0; 2],
            rig: RigWatch::new(),
            rig_epoch: 0,
            published: None,
            published_step: None,
            stepped: None,
            climbing: false,
            mantle: None,
            mantle_steps: 0,
            mantle_headway: (f32::INFINITY, 0),
            mantle_frame: None,
            player: None,
            smoothed: Vec3::ZERO,
            smoothed_carry: Vec3::ZERO,
            motion_grips: [None; 2],
            input_at: None,
            input_held: [false; 2],
            input_mode: None,
            line: Line::new(),
            settling: None,
            hung_on_wall: false,
            start_feet_y: 0.0,
            carry: None,
            events: Vec::new(),
            epoch: 0,
            warned_mode: false,
            logged_at: None,
            held_by_game: false,
            jump: false,
            jump_route: None,
            no_ground_logged: false,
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
