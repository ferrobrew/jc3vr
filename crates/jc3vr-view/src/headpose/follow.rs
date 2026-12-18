//! The body turning under the view: the character's facing follows the player's torso on foot
//! while the view stays where the player looks. Pure.
//!
//! Under the VR source the view composes the head onto the character's body frame (`body ×
//! cockpit`, see [`crate::headpose::xr`]), so turning the character turns the view. To let the
//! body follow the player's estimated torso without turning the view, the view frame is the body
//! frame turned back by an offset about the body's up axis: `view = body × Ry(-offset)`. The
//! offset is the body's heading relative to the view, and the view's own heading is held apart:
//!
//! - **Following** (on foot, with the setting on): the view's heading is the turn accumulator's
//!   heading, which only the turn input (the stick, the mouse, a snap step) moves, kept as a
//!   tick-spaced pair. The body is steered to the view's heading plus the torso's heading in the
//!   cockpit frame, so it faces the way the player's torso does. The offset is whatever the body's
//!   real heading is minus the view's, read from the same tick-spaced body transforms the view
//!   interpolates between, so however the game turns the body, at whatever rate, none of it reaches
//!   the view.
//! - **Not following** (off foot, swimming, or the setting off): the offset is frozen at its last
//!   value, so the view rides the body, turned by a constant. The body is steered to the
//!   accumulator's heading plus the frozen offset, which leaves the view converging on the
//!   accumulator's heading.
//! - **Stepping** (off foot, through a vehicle's entry or exit animation): the view's heading is
//!   held as while following, so the clip's turn of the body does not swing the view, and every
//!   step interval ([`FollowTuning`](crate::tuning::FollowTuning)) it steps toward the heading
//!   that puts the player's facing on the body's, by up to the step angle, in one hard step
//!   rather than a turn the eyes would track. The player's facing is their head's heading in the
//!   cockpit frame, read each tick, so the steps end with the player facing the vehicle's forward
//!   from wherever they faced, and whatever they turned to do while the clip played. The steps keep
//!   going past the animation until the player faces within the settled angle of the body, so the
//!   seat and everything off foot meet the body's forward; what is left is frozen and banked as
//!   below, and the steps' end is reported ([`Settled`]) so the bank is recorded even when what
//!   is left is nothing. A character that leaves the vehicle partway through an exit, as under a
//!   parachute after a bail, ends the steps where they are ([`BodyFollow::end_steps`]): what is
//!   left is frozen and banked as below, with no settle receipt. Past the animation the vehicle
//!   carries the body, so there the view rides the body's turn and steps only the difference the
//!   animation left: a vehicle that drives off turning turns the view with it.
//! - **Holding** (off foot, through a ragdoll, its get-up, a death, or a body tipped far from
//!   upright, and on a roof while a stunt entry holds the heading the view had before the game
//!   turned the body): the view's heading is held as while stepping, but it never steps: the
//!   get-up's pose matching turns the root by up to half a turn to wherever the ragdoll fell, a
//!   tumbling body's heading reverses as it passes the horizontal, and a view riding the body would
//!   turn with either. A stunt entry's hold also names the heading to keep ([`FollowTick::hold_heading`]),
//!   so it holds the heading from before the body's turn rather than reading it back from the
//!   already-turned body. Once the body follows again it turns to the player's torso under the held
//!   view; off foot, what is left is frozen and banked as below, unless the caller has the view
//!   step toward a body the game is still turning, as through a recovery into the wingsuit
//!   ([`crate::headpose::recovery`]).
//!
//! A recenter clears the offset: it re-bases the cockpit to the head, which already turns the view.
//! Once the body stops following, the frozen offset is folded into the cockpit baseline at the top
//! of the next frame ([`BodyFollow::bank`]): the baseline turns with the body and the offset goes to
//! zero together, so the view does not move and the cockpit frame's forward is the body's again,
//! as everything off foot (the vehicles' controls, the driving view, the flight steering) expects.
//!
//! Headings are world yaws about +Y in radians, as [`body_rig::math::angle::heading`] reads them.

use body_rig::math::angle::wrap;

use crate::tuning::VIEW;

/// The follow state, owned by the VR body-yaw accumulator.
#[derive(Debug, Copy, Clone, PartialEq, Default)]
pub(crate) struct BodyFollow {
    /// The view's heading at the previous and the current tick, while following.
    view: Option<(f32, f32)>,
    /// The body's target heading relative to the view while following: the torso's heading,
    /// through the deadband.
    target: f32,
    /// The offset while not following.
    frozen: f32,
    /// The steps' state, while stepping.
    stepping: Option<Stepping>,
    /// Whether the steps are holding the view for a thrown body rather than stepping it.
    holding: bool,
}

/// The steps' state.
#[derive(Debug, Copy, Clone, PartialEq)]
struct Stepping {
    /// The seconds since the last step.
    since: f32,
    /// The body's heading at the last tick, for the view to ride its turn once the animation ends.
    body: f32,
    /// The steps taken so far.
    taken: u32,
    /// The seconds since the steps began.
    elapsed: f32,
}

/// What [`BodyFollow::steps`] did with a tick.
#[derive(Debug, Copy, Clone, PartialEq)]
enum Steps {
    /// The view does not step or hold: the tick is the follow's or the freeze's.
    Off,
    /// The view held its heading, or kept it between steps.
    Held,
    /// The view stepped toward the body.
    Stepped(StepTaken),
}

/// One hard step of the view toward the body.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(crate) struct StepTaken {
    /// Which step of the entry or exit this was, from one.
    pub index: u32,
    /// The heading the steps aim the view at: the body's, less the player's facing.
    pub target: f32,
    /// The turn the step made, radians, positive to the left.
    pub applied: f32,
    /// What is left of the turn to the target after the step.
    pub remaining: f32,
    /// The player's facing in the cockpit frame the step aimed with, when known.
    pub facing: Option<f32>,
}

/// The end of the vehicle-alignment steps: the player faces the body's heading within the settled
/// band.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(crate) struct Settled {
    /// The turn of the body under the view that is left, now frozen.
    pub frozen: f32,
    /// How many steps were taken.
    pub steps: u32,
    /// How long the steps ran, seconds.
    pub seconds: f32,
}

/// What one [`BodyFollow::tick`] did to the view, for the caller to count and log.
#[derive(Debug, Copy, Clone, PartialEq, Default)]
pub(crate) struct Outcome {
    /// The view took a hard step, which turns it in one tick rather than over a turn.
    pub step: Option<StepTaken>,
    /// The vehicle-alignment steps ended.
    pub settled: Option<Settled>,
}

/// How the view relates to the body this tick, for the readouts and the recording.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum FollowMode {
    /// The body turns under the view toward the player's torso.
    Following,
    /// The view's heading is held and steps toward the body through a vehicle's entry or exit.
    Stepping,
    /// The view's heading is held through a ragdoll, its get-up, or a death.
    Holding,
    /// The view rides the body, turned by a constant.
    Riding,
}

impl FollowMode {
    pub const fn label(self) -> &'static str {
        match self {
            FollowMode::Following => "following",
            FollowMode::Stepping => "stepping",
            FollowMode::Holding => "holding",
            FollowMode::Riding => "riding",
        }
    }
}

/// One input tick's inputs to [`BodyFollow::tick`].
#[derive(Debug, Copy, Clone, PartialEq)]
pub(crate) struct FollowTick {
    /// Whether the body follows this tick.
    pub follow: bool,
    /// The turn accumulator's heading after this tick's input.
    pub heading: f32,
    /// The body's current heading.
    pub body: f32,
    /// The torso's heading in the cockpit frame, when estimated.
    pub torso: Option<f32>,
    /// How far the torso may turn from the body's target before the target moves, radians.
    pub deadband: f32,
    /// Whether a vehicle's entry or exit animation turns the body this tick, so the view steps
    /// toward the body instead of riding it. Ignored while following.
    pub step: bool,
    /// Whether a ragdoll, its get-up, or a death throws the body about this tick, so the view holds
    /// its heading and does not step. Ignored while following.
    pub hold: bool,
    /// The heading the view holds while `hold` is set, instead of the view's current heading: the
    /// heading before the game turned the body for a stunt entry.
    pub hold_heading: Option<f32>,
    /// The player's facing in the cockpit frame, the head's heading, when known: the steps turn
    /// the view until it puts this on the body's heading. Without it they aim at the body's.
    pub facing: Option<f32>,
    /// The tick's length, seconds, for the steps' interval.
    pub dt: f32,
}

impl BodyFollow {
    pub const fn new() -> Self {
        Self {
            view: None,
            target: 0.0,
            frozen: 0.0,
            stepping: None,
            holding: false,
        }
    }

    /// How the view relates to the body.
    pub fn mode(&self) -> FollowMode {
        if self.stepping.is_some() {
            if self.holding {
                FollowMode::Holding
            } else {
                FollowMode::Stepping
            }
        } else if self.view.is_some() {
            FollowMode::Following
        } else {
            FollowMode::Riding
        }
    }

    /// Whether the body is following.
    pub fn following(&self) -> bool {
        self.view.is_some()
    }

    /// The offset a fresh turn accumulator seeds against: the view's heading is the body's minus
    /// it. Zero until the body has followed.
    pub fn frozen(&self) -> f32 {
        self.frozen
    }

    /// The body's target heading relative to the view: the torso's while following, the frozen
    /// offset otherwise.
    pub fn target(&self) -> f32 {
        if self.following() {
            self.target
        } else {
            self.frozen
        }
    }

    /// Advance one input tick. Returns what it did to the view: a hard step toward the body, which
    /// turns the view in one tick rather than over a turn, and the end of the steps.
    pub fn tick(&mut self, tick: FollowTick) -> Outcome {
        let mut outcome = Outcome::default();
        // A hold is not a vehicle-alignment step: its end freezes and banks generically, without
        // the settle receipt that records vehicle alignment for the seat lock.
        let was_holding = self.holding;
        if !tick.follow && tick.body.is_finite() {
            match self.steps(tick) {
                Steps::Stepped(step) => {
                    outcome.step = Some(step);
                    return outcome;
                }
                Steps::Held => return outcome,
                Steps::Off => {}
            }
        }
        if !tick.follow || !tick.heading.is_finite() || !tick.body.is_finite() {
            let was_stepping = self.stepping.take();
            self.holding = false;
            if let Some((_, current)) = self.view.take() {
                self.frozen = wrap(tick.body - current);
                if !was_holding {
                    outcome.settled = was_stepping.map(|stepping| Settled {
                        frozen: self.frozen,
                        steps: stepping.taken,
                        seconds: stepping.elapsed,
                    });
                }
            }
            return outcome;
        }
        let previous = match self.view {
            Some((_, current)) if self.stepping.take().is_some() => {
                // Out of a vehicle's exit: the body holds its place relative to the view.
                self.holding = false;
                self.target = wrap(tick.body - current);
                current
            }
            Some((_, current)) => current,
            None => {
                // The body holds its place relative to the view until the torso moves it.
                self.target = self.frozen;
                tick.heading
            }
        };
        self.view = Some((previous, tick.heading));
        if let Some(torso) = tick.torso.filter(|t| t.is_finite()) {
            let deadband = if tick.deadband.is_finite() {
                tick.deadband.max(0.0)
            } else {
                0.0
            };
            let off = wrap(torso - self.target);
            if off.abs() > deadband {
                self.target = wrap(torso - off.signum() * deadband);
            }
        }
        outcome
    }

    /// Step the view toward the body while a vehicle's entry or exit animation turns it, or until
    /// the view has caught up with a body an animation turned: the step puts the player's facing
    /// ([`FollowTick::facing`]) on the body's heading.
    fn steps(&mut self, tick: FollowTick) -> Steps {
        let mut held = match self.view {
            Some((_, current)) => current,
            None => wrap(tick.body - self.frozen),
        };
        let dt = if tick.dt.is_finite() {
            tick.dt.max(0.0)
        } else {
            0.0
        };
        if tick.hold {
            if let Some(heading) = tick.hold_heading.filter(|heading| heading.is_finite()) {
                held = heading;
            }
            let (taken, elapsed) = self
                .stepping
                .map_or((0, 0.0), |stepping| (stepping.taken, stepping.elapsed + dt));
            self.stepping = Some(Stepping {
                since: 0.0,
                body: tick.body,
                taken,
                elapsed,
            });
            self.holding = true;
            self.view = Some((held, held));
            return Steps::Held;
        }
        // A hold that ends off foot leaves the body wherever the throw put it, which has nothing to
        // do with where the player faces: what is left is frozen and banked, not stepped away.
        if std::mem::take(&mut self.holding) && !tick.step {
            self.view = Some((held, held));
            return Steps::Off;
        }
        // Past the animation, the vehicle turns the body: the view rides that turn.
        let current = match self.stepping {
            Some(stepping) if !tick.step => wrap(held + wrap(tick.body - stepping.body)),
            _ => held,
        };
        let tuning = &VIEW.get().follow;
        let facing = tick.facing.filter(|facing| facing.is_finite());
        let target = wrap(tick.body - facing.unwrap_or(0.0));
        let remaining = wrap(target - current);
        let band = if facing.is_some() {
            tuning.step_facing_settled_rad
        } else {
            tuning.step_settled_rad
        };
        let settled = remaining.abs() <= band;
        if !tick.step && (self.stepping.is_none() || settled) {
            if self.stepping.is_some() {
                self.view = Some((current, current));
            }
            return Steps::Off;
        }
        let (since, taken, elapsed) = self.stepping.map_or((0.0, 0, 0.0), |stepping| {
            (stepping.since + dt, stepping.taken, stepping.elapsed + dt)
        });
        let stepping_now = since >= tuning.step_interval_s && !settled;
        let (heading, since, taken, taken_step) = if stepping_now {
            let applied = remaining.signum() * remaining.abs().min(tuning.step_rad);
            let heading = wrap(current + applied);
            let step = StepTaken {
                index: taken + 1,
                target,
                applied,
                remaining: wrap(target - heading),
                facing,
            };
            (heading, 0.0, taken + 1, Some(step))
        } else {
            (current, since, taken, None)
        };
        self.stepping = Some(Stepping {
            since,
            body: tick.body,
            taken,
            elapsed,
        });
        self.view = Some((held, heading));
        match taken_step {
            Some(step) => Steps::Stepped(step),
            None => Steps::Held,
        }
    }

    /// Whether the view is stepping toward the body through a vehicle's entry or exit.
    pub(crate) fn is_stepping(&self) -> bool {
        self.stepping.is_some()
    }

    /// End the steps where they are, for a character that has left its vehicle partway through an
    /// exit: with no vehicle to face, the steps would only chase the player's head. The next tick
    /// off foot freezes and banks what is left, as at a hold's end, with no settle receipt for a
    /// seat lock. A hold for a thrown body is not a step and is left alone. Returns whether steps
    /// were ended.
    pub(crate) fn end_steps(&mut self) -> bool {
        !self.holding && self.stepping.take().is_some()
    }

    /// The offset of a body whose heading is `body`, at the current tick (`current`) or the
    /// previous one.
    pub fn offset(&self, body: f32, current: bool) -> f32 {
        match self.view {
            Some((previous, now)) if body.is_finite() => {
                wrap(body - if current { now } else { previous })
            }
            Some(_) => 0.0,
            None => self.frozen,
        }
    }

    /// Take `yaw` out of the frozen offset, for a cockpit baseline that turned by it: the view
    /// composes the same either way.
    pub fn bank(&mut self, yaw: f32) {
        if yaw.is_finite() {
            self.frozen = wrap(self.frozen - yaw);
        }
    }

    /// Clear the offset, for a recenter: the view takes the body's heading `body` from here.
    pub fn clear(&mut self, body: f32) {
        self.stepping = None;
        self.holding = false;
        self.frozen = 0.0;
        self.target = 0.0;
        if self.view.is_some() && body.is_finite() {
            self.view = Some((body, body));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn deg(d: f32) -> f32 {
        d.to_radians()
    }

    fn tick(follow: bool, heading: f32, body: f32, torso: Option<f32>) -> FollowTick {
        FollowTick {
            follow,
            heading,
            body,
            torso,
            deadband: deg(5.0),
            step: false,
            hold: false,
            hold_heading: None,
            facing: None,
            dt: 0.02,
        }
    }

    fn stepping_tick(step: bool, body: f32) -> FollowTick {
        FollowTick {
            follow: false,
            heading: 0.0,
            body,
            torso: None,
            deadband: 0.0,
            step,
            hold: false,
            hold_heading: None,
            facing: None,
            dt: 0.1,
        }
    }

    #[test]
    fn a_get_ups_turn_of_the_root_does_not_turn_the_view_and_the_body_turns_back_to_the_torso() {
        let mut follow = BodyFollow::new();
        let thrown = |body| FollowTick {
            hold: true,
            ..stepping_tick(false, body)
        };
        // Riding the body at 60 degrees, then the pose matching turns the root half a turn.
        follow.tick(thrown(deg(60.0)));
        for body in [deg(60.0), deg(-105.0), deg(-100.0), deg(-100.0)] {
            follow.tick(thrown(body));
            assert!(
                wrap(body - follow.offset(body, true) - deg(60.0)).abs() < 1e-4,
                "the view holds its heading"
            );
        }
        // Standing again, the body follows the torso, straight ahead of the view.
        follow.tick(tick(true, deg(60.0), deg(-100.0), Some(0.0)));
        assert!(follow.following());
        assert!(
            follow.target().abs() <= deg(5.0) + 1e-4,
            "{}",
            follow.target()
        );
        assert!((wrap(deg(-100.0) - follow.offset(deg(-100.0), true)) - deg(60.0)).abs() < 1e-4);
    }

    #[test]
    fn an_entry_turn_steps_the_view_in_hard_steps() {
        let mut follow = BodyFollow::new();
        // The body turns 70 degrees at once under a view that faced it.
        follow.tick(stepping_tick(true, 0.0));
        let body = deg(70.0);
        let mut views = vec![0.0];
        for _ in 1..30 {
            follow.tick(stepping_tick(true, body));
            views.push(wrap(body - follow.offset(body, true)));
        }
        // Held at first, then 30, 60, and the last 10 degrees, half a second apart.
        assert!(views[0].abs() < 1e-5);
        assert!(
            (views[5] - deg(30.0)).abs() < 1e-4,
            "{}",
            views[5].to_degrees()
        );
        assert!((views[10] - deg(60.0)).abs() < 1e-4);
        assert!((views[15] - deg(70.0)).abs() < 1e-4);
        assert!(
            views
                .windows(2)
                .all(|w| (w[1] - w[0]).abs() <= deg(30.0) + 1e-4)
        );
    }

    #[test]
    fn the_steps_finish_after_the_animation_and_then_freeze() {
        let mut follow = BodyFollow::new();
        follow.tick(stepping_tick(true, 0.0));
        let body = deg(50.0);
        follow.tick(stepping_tick(true, body));
        // The animation ends: the steps carry on until the view has caught up.
        for _ in 0..20 {
            follow.tick(stepping_tick(false, body));
        }
        assert!(!follow.is_stepping());
        assert!(!follow.following());
        assert!(follow.frozen().abs() <= VIEW.get().follow.step_settled_rad);
    }

    #[test]
    fn past_the_animation_the_view_rides_a_turning_vehicle_and_settles() {
        let mut follow = BodyFollow::new();
        follow.tick(stepping_tick(true, 0.0));
        // The animation leaves the body 50 degrees from the view, and the vehicle then drives off
        // turning at 90 degrees a second, faster than the steps alone could catch.
        let mut body = deg(50.0);
        follow.tick(stepping_tick(true, body));
        let mut gap = Vec::new();
        for _ in 0..30 {
            body = wrap(body + deg(9.0));
            follow.tick(stepping_tick(false, body));
            gap.push(follow.offset(body, true));
            if !follow.is_stepping() {
                break;
            }
        }
        assert!(!follow.is_stepping(), "the steps settle: {gap:?}");
        assert!(follow.frozen().abs() <= VIEW.get().follow.step_settled_rad);
        // The view's offset from the body only ever closes, a step at a time: the vehicle's own
        // turn never opens it.
        assert!(
            gap.windows(2)
                .all(|w| w[1].abs() <= w[0].abs() + 1e-4
                    && w[0].abs() - w[1].abs() <= deg(30.0) + 1e-4),
            "{:?}",
            gap.iter().map(|g| g.to_degrees()).collect::<Vec<_>>()
        );
    }

    /// The world heading the player's head faces when the view is at `view` and the head faces
    /// `facing` in the cockpit frame.
    fn head_heading(follow: &BodyFollow, body: f32, facing: f32) -> f32 {
        wrap(body - follow.offset(body, true) + facing)
    }

    #[test]
    fn the_steps_end_with_the_player_facing_the_vehicles_forward() {
        // The second hijack at 671.7 s: the clip turns the body 128 degrees away, and the player
        // faces 48 degrees to the left of the cockpit's forward.
        let facing = deg(48.0);
        let body = deg(128.0);
        let mut follow = BodyFollow::new();
        let entry = |step, body| FollowTick {
            facing: Some(facing),
            ..stepping_tick(step, body)
        };
        follow.tick(entry(true, 0.0));
        follow.tick(entry(true, body));
        let mut settled = None;
        for _ in 0..80 {
            if let Some(end) = follow.tick(entry(false, body)).settled {
                settled = Some(end);
                break;
            }
        }
        let settled = settled.expect("the steps settle");
        assert!(!follow.is_stepping());
        let faced = head_heading(&follow, body, facing);
        assert!(
            wrap(faced - body).abs() <= VIEW.get().follow.step_facing_settled_rad + 1e-4,
            "the player faces {} degrees off the vehicle's forward",
            wrap(faced - body).to_degrees()
        );
        // The offset left is the player's own facing, which the bank folds into the baseline.
        assert!((settled.frozen - facing).abs() <= VIEW.get().follow.step_facing_settled_rad);
        assert!(settled.steps >= 1);
    }

    #[test]
    fn a_player_who_already_faces_the_vehicle_is_not_stepped() {
        let body = deg(100.0);
        // The view is where the body was, and the player faces the body's new heading.
        let facing = deg(100.0);
        let mut follow = BodyFollow::new();
        let entry = |step, body| FollowTick {
            facing: Some(facing),
            ..stepping_tick(step, body)
        };
        follow.tick(entry(true, 0.0));
        for _ in 0..40 {
            let outcome = follow.tick(entry(true, body));
            assert_eq!(outcome.step, None);
        }
        assert!(follow.tick(entry(false, body)).settled.is_some());
    }

    #[test]
    fn a_player_who_turns_during_the_clip_is_met_where_they_face_at_the_end() {
        let body = deg(-120.0);
        let mut follow = BodyFollow::new();
        let entry = |step, facing| FollowTick {
            facing: Some(facing),
            ..stepping_tick(step, body)
        };
        follow.tick(entry(true, 0.0));
        // Looking for the vehicle, the player turns 80 degrees while the clip plays.
        for i in 0..40 {
            follow.tick(entry(true, deg(2.0 * i as f32)));
        }
        let facing = deg(80.0);
        let mut ended = false;
        for _ in 0..80 {
            ended = follow.tick(entry(false, facing)).settled.is_some();
            if ended {
                break;
            }
        }
        assert!(ended);
        let faced = head_heading(&follow, body, facing);
        assert!(wrap(faced - body).abs() <= VIEW.get().follow.step_facing_settled_rad + 1e-4);
    }

    #[test]
    fn a_settle_after_the_clip_is_reported_even_when_nothing_is_left() {
        let mut follow = BodyFollow::new();
        follow.tick(stepping_tick(true, 0.0));
        follow.tick(stepping_tick(true, deg(30.0)));
        let mut settled = None;
        for _ in 0..40 {
            settled = settled.or(follow.tick(stepping_tick(false, deg(30.0))).settled);
        }
        let settled = settled.expect("the steps settle");
        assert!(settled.frozen.abs() <= VIEW.get().follow.step_settled_rad);
        assert_eq!(settled.steps, 1);
        assert!(settled.seconds > 0.0);
        // A tick with no steps in progress reports nothing.
        assert_eq!(follow.tick(stepping_tick(false, deg(30.0))).settled, None);
    }

    #[test]
    fn a_step_reports_its_target_and_what_is_left() {
        let mut follow = BodyFollow::new();
        follow.tick(stepping_tick(true, 0.0));
        let mut steps = Vec::new();
        for _ in 0..80 {
            steps.extend(follow.tick(stepping_tick(true, deg(70.0))).step);
        }
        let first = steps[0];
        assert_eq!(first.index, 1);
        assert!((first.target - deg(70.0)).abs() < 1e-5);
        assert!((first.applied - deg(30.0)).abs() < 1e-4);
        assert!((first.remaining - deg(40.0)).abs() < 1e-4);
        let last = steps.last().unwrap();
        assert!(last.remaining.abs() < 1e-4);
    }

    #[test]
    fn the_mode_names_how_the_view_relates_to_the_body() {
        let mut follow = BodyFollow::new();
        assert_eq!(follow.mode(), FollowMode::Riding);
        follow.tick(tick(true, 0.0, 0.0, None));
        assert_eq!(follow.mode(), FollowMode::Following);
        follow.tick(stepping_tick(true, 0.0));
        assert_eq!(follow.mode(), FollowMode::Stepping);
        follow.tick(FollowTick {
            hold: true,
            ..stepping_tick(false, 0.0)
        });
        assert_eq!(follow.mode(), FollowMode::Holding);
        for _ in 0..40 {
            follow.tick(stepping_tick(false, 0.0));
        }
        assert_eq!(follow.mode(), FollowMode::Riding);
    }

    #[test]
    fn a_hold_that_ends_off_foot_freezes_the_turn_instead_of_stepping_it_away() {
        let mut follow = BodyFollow::new();
        let thrown = |body| FollowTick {
            hold: true,
            ..stepping_tick(false, body)
        };
        follow.tick(stepping_tick(false, deg(10.0)));
        follow.tick(thrown(deg(10.0)));
        // The tumble turns the body half a turn, and the view holds.
        follow.tick(thrown(deg(190.0)));
        let held = wrap(deg(190.0) - follow.offset(deg(190.0), true));
        assert!(held.abs() < deg(10.0) + 1e-4);
        // Still off foot, the hold ends: the view stays where it was, with no step.
        let mut settled = None;
        for _ in 0..20 {
            let outcome = follow.tick(stepping_tick(false, deg(190.0)));
            assert_eq!(outcome.step, None);
            settled = settled.or(outcome.settled);
        }
        // The hold's end freezes and banks the turn generically, not as a vehicle settle receipt.
        assert!(settled.is_none());
        assert_eq!(follow.mode(), FollowMode::Riding);
        let view = wrap(deg(190.0) - follow.offset(deg(190.0), true));
        assert!((view - held).abs() < 1e-4, "{}", view.to_degrees());
        assert!((follow.frozen() - wrap(deg(190.0) - held)).abs() < 1e-4);
    }

    #[test]
    fn leaving_the_vehicle_ends_the_steps_where_they_are() {
        let mut follow = BodyFollow::new();
        let exit = |step, facing| FollowTick {
            facing: Some(facing),
            ..stepping_tick(step, deg(20.0))
        };
        follow.tick(exit(true, 0.0));
        assert!(follow.is_stepping());
        let view = wrap(deg(20.0) - follow.offset(deg(20.0), true));
        // Out of the vehicle under the canopy, the player looks about; nothing steps after them.
        assert!(follow.end_steps());
        for facing in [-7.0, -29.0, -52.0, -33.0] {
            for _ in 0..10 {
                let outcome = follow.tick(exit(false, deg(facing)));
                assert_eq!(outcome.step, None);
                assert_eq!(outcome.settled, None, "no receipt for a seat lock");
            }
        }
        assert_eq!(follow.mode(), FollowMode::Riding);
        let after = wrap(deg(20.0) - follow.offset(deg(20.0), true));
        assert!((after - view).abs() < 1e-4, "{}", after.to_degrees());
        // With no steps in progress, ending them does nothing.
        assert!(!follow.end_steps());
        // A thrown body's hold is not a step.
        follow.tick(FollowTick {
            hold: true,
            ..stepping_tick(false, deg(20.0))
        });
        assert!(!follow.end_steps());
        assert_eq!(follow.mode(), FollowMode::Holding);
    }

    #[test]
    fn a_settled_view_does_not_step() {
        let mut follow = BodyFollow::new();
        follow.tick(stepping_tick(false, deg(40.0)));
        assert!(!follow.is_stepping());
        assert!((follow.frozen() - 0.0).abs() < 1e-6);
    }

    #[test]
    fn a_stunt_entry_holds_the_heading_from_before_the_body_turned() {
        let mut follow = BodyFollow::new();
        // Riding the body at 0 degrees before the entry.
        follow.tick(stepping_tick(false, 0.0));
        let held = FollowTick {
            hold: true,
            hold_heading: Some(0.0),
            ..stepping_tick(false, deg(56.0))
        };
        follow.tick(held);
        let view = wrap(deg(56.0) - follow.offset(deg(56.0), true));
        assert!(view.abs() < 1e-4, "{}", view.to_degrees());
        // The body turns back under the held view.
        follow.tick(FollowTick {
            body: deg(30.0),
            ..held
        });
        let view = wrap(deg(30.0) - follow.offset(deg(30.0), true));
        assert!(view.abs() < 1e-4, "{}", view.to_degrees());
        // The hold ends with the body back at the held heading: the view faces it again.
        let outcome = follow.tick(stepping_tick(false, 0.0));
        assert!(outcome.settled.is_none());
        assert!(follow.offset(0.0, true).abs() < 1e-4);
        assert!(!follow.is_stepping());
    }

    /// The body heading a rate-limited executor reaches from `body` toward `target` in a tick.
    fn step(body: f32, target: f32, max_step: f32) -> f32 {
        wrap(body + wrap(target - body).clamp(-max_step, max_step))
    }

    #[test]
    fn the_view_stays_put_while_the_body_turns_to_the_torso() {
        let mut follow = BodyFollow::new();
        let view = deg(30.0);
        let mut body = view;
        let mut views = Vec::new();
        for _ in 0..40 {
            follow.tick(tick(true, view, body, Some(deg(90.0))));
            let previous_body = body;
            body = step(body, view + follow.target(), deg(10.0));
            // The view composes each side of the pair from that side's body.
            views.push((
                wrap(previous_body - follow.offset(previous_body, false)),
                wrap(body - follow.offset(body, true)),
            ));
        }
        // The body faces the torso's heading, short by the deadband.
        assert!((wrap(body - view) - deg(85.0)).abs() < 1e-4);
        for (previous, current) in views {
            assert!((previous - view).abs() < 1e-5 && (current - view).abs() < 1e-5);
        }
    }

    #[test]
    fn the_turn_input_alone_turns_the_view() {
        let mut follow = BodyFollow::new();
        let mut body = 0.0;
        let mut heading = 0.0;
        for i in 0..20 {
            let previous_heading = heading;
            heading = wrap(heading + deg(3.0));
            follow.tick(tick(true, heading, body, Some(0.0)));
            let previous_body = body;
            // The game also kicks the body by a few degrees now and then.
            body = step(body, heading + follow.target(), deg(10.0))
                + if i % 5 == 0 { 0.05 } else { 0.0 };
            if i > 0 {
                let previous = wrap(previous_body - follow.offset(previous_body, false));
                assert!((previous - previous_heading).abs() < 1e-5);
            }
            let current = wrap(body - follow.offset(body, true));
            assert!((current - heading).abs() < 1e-5);
        }
    }

    #[test]
    fn small_torso_motion_inside_the_deadband_leaves_the_target() {
        let mut follow = BodyFollow::new();
        follow.tick(tick(true, 0.0, 0.0, Some(deg(20.0))));
        assert!((follow.target() - deg(15.0)).abs() < 1e-5);
        follow.tick(tick(true, 0.0, 0.0, Some(deg(17.0))));
        assert!((follow.target() - deg(15.0)).abs() < 1e-5);
        follow.tick(tick(true, 0.0, 0.0, Some(deg(5.0))));
        assert!((follow.target() - deg(10.0)).abs() < 1e-5);
        // No estimate holds the target.
        follow.tick(tick(true, 0.0, 0.0, None));
        assert!((follow.target() - deg(10.0)).abs() < 1e-5);
    }

    #[test]
    fn stopping_freezes_the_offset_and_keeps_the_body_where_it_is() {
        let mut follow = BodyFollow::new();
        follow.tick(tick(true, deg(10.0), deg(50.0), Some(deg(40.0))));
        follow.tick(tick(false, deg(10.0), deg(50.0), Some(deg(40.0))));
        assert!(!follow.following());
        assert!((follow.offset(deg(80.0), true) - deg(40.0)).abs() < 1e-5);
        assert!((follow.target() - deg(40.0)).abs() < 1e-5);
        // A body steered to the heading plus the frozen offset does not move.
        assert!((wrap(deg(10.0) + follow.target()) - deg(50.0)).abs() < 1e-5);
    }

    #[test]
    fn resuming_starts_from_the_frozen_offset() {
        let mut follow = BodyFollow::new();
        follow.tick(tick(true, 0.0, deg(30.0), Some(deg(30.0))));
        follow.tick(tick(false, 0.0, deg(30.0), None));
        // Off foot the body was turned by the game; the view rode it.
        let body = deg(100.0);
        let view = wrap(body - follow.offset(body, true));
        // Back on foot the accumulator seeds at the view's heading.
        follow.tick(tick(true, view, body, None));
        assert!((wrap(body - follow.offset(body, true)) - view).abs() < 1e-5);
        assert!((follow.target() - deg(30.0)).abs() < 1e-5);
    }

    #[test]
    fn a_recenter_clears_the_offset() {
        let mut follow = BodyFollow::new();
        follow.tick(tick(true, 0.0, deg(45.0), Some(deg(45.0))));
        follow.clear(deg(45.0));
        assert_eq!(follow.offset(deg(45.0), true), 0.0);
        assert_eq!(follow.offset(deg(45.0), false), 0.0);
        assert_eq!(follow.target(), 0.0);
        let mut stopped = BodyFollow::new();
        stopped.tick(tick(true, 0.0, deg(45.0), None));
        stopped.tick(tick(false, 0.0, deg(45.0), None));
        stopped.clear(deg(45.0));
        assert_eq!(stopped.offset(deg(90.0), true), 0.0);
    }

    #[test]
    fn banking_moves_the_frozen_offset_out() {
        let mut follow = BodyFollow::new();
        follow.tick(tick(true, 0.0, deg(30.0), None));
        follow.tick(tick(false, 0.0, deg(30.0), None));
        follow.bank(deg(30.0));
        assert!(follow.frozen().abs() < 1e-6);
        assert!(follow.offset(deg(80.0), true).abs() < 1e-6);
        follow.bank(f32::NAN);
        assert!(follow.frozen().abs() < 1e-6);
    }

    #[test]
    fn a_follow_that_never_ran_is_inert() {
        let follow = BodyFollow::new();
        assert_eq!(follow.offset(1.0, true), 0.0);
        assert_eq!(follow.target(), 0.0);
        assert!(!follow.following());
    }
}
