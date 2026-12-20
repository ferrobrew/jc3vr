//! The legs under stick locomotion: which way they face and what steps them, from the root's
//! travel against Rico's facing, so that a sideways or backward stick does not play the forward
//! walk under a body sliding another way.
//!
//! - [`turn`]: the travel's band against the facing, the legs' turn for it at a walk and at a run,
//!   and the split of the turn from the legs to the head between the chest and the neck.
//! - [`stepper`]: ankle targets that step the legs in any direction against their forward, phased
//!   by the distance travelled.
//! - [`tuning`]: the bands' edges, the turn's follow, and the stepper's stride.
//! - [`cap`]: the stick's speed held to what the stepper plants cleanly as the travel turns
//!   backward.
//!
//! [`StickGait`] runs them together. Near forward the game's forward clip keeps the feet, its legs
//! turned to the travel; once the travel is far enough from the turned legs' forward (sideways and
//! backward at a walk), the stepper takes the feet where the clip left them, and when it is no
//! longer wanted it hands each foot back on a swing that lands on the clip's ankle. At a run the
//! legs turn toward the travel as far as `run_reach_deg` and the clip keeps the feet.
//!
//! Headings follow [`crate::math::angle`]; the gait works in whatever frame its inputs share, with
//! +Y up.

pub mod cap;
pub mod stepper;
pub mod tuning;
pub mod turn;

use glam::{Quat, Vec2, Vec3};

pub use crate::stick_gait::{
    cap::BackwardCap,
    stepper::{Landing, StepCause, StepContext, StepOutput, Stepper},
    tuning::{GaitTuning, StepperTuning},
    turn::{Band, Twist},
};
use crate::{
    math::{
        Side,
        angle::{direction, wrap, yaw_of_flat},
        smooth::critically_damped,
    },
    stick_gait::turn::legs_turn,
};

/// What the gait is given each frame.
#[derive(Debug, Copy, Clone, PartialEq)]
pub struct GaitFrame {
    /// The frame's step, seconds.
    pub dt_s: f32,
    /// The root: the point on the ground under the pelvis.
    pub root: Vec3,
    /// The root's horizontal velocity, `(x, z)` metres per second.
    pub velocity: Vec2,
    /// Rico's facing, a heading.
    pub facing: f32,
    /// The head's heading.
    pub head: f32,
    /// The ankles as the game's clip posed them this frame, by [`Side::index`], with the legs
    /// facing Rico's facing.
    pub clip_ankles: [Vec3; 2],
    /// Where another holder draws the feet, by [`Side::index`], while it still holds them: the
    /// stepper takes the feet from there rather than from the clip's ankles, so that taking them
    /// from a standing body does not move them.
    pub held: Option<[Vec3; 2]>,
    /// The ground's height under each foot's landing, by [`Side::index`], where it is known; a
    /// foot whose ground is unknown stands level with the root.
    pub ground: [Option<f32>; 2],
    /// Whether the stepper keeps the feet through a stop, settled under the body, for a holder
    /// that takes them where they stand; otherwise, once they have settled, it hands them back to
    /// the clip.
    pub hold_at_stop: bool,
}

/// Who holds the feet.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash)]
pub enum Holder {
    /// The game's clip, its legs turned.
    Clip,
    /// The stepper, fully.
    Stepper,
    /// Passing between the two.
    Handover,
}

impl Holder {
    /// The holder's lowercase name.
    pub const fn label(self) -> &'static str {
        match self {
            Holder::Clip => "clip",
            Holder::Stepper => "stepper",
            Holder::Handover => "handover",
        }
    }
}

/// A change of who holds the feet.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash)]
pub enum Handover {
    /// The stepper began taking the feet.
    Engaged,
    /// The stepper began giving the feet back.
    Released,
}

/// The gait after a frame.
#[derive(Debug, Copy, Clone, PartialEq)]
pub struct GaitOutput {
    /// The root's speed, metres per second.
    pub speed: f32,
    /// The travel's turn from the facing; the last travel's while the body stands.
    pub travel: f32,
    /// The travel's band against the facing.
    pub band: Band,
    /// The legs' heading: where the pelvis and legs face.
    pub legs: f32,
    /// The legs' turn from the facing, which the clip's pelvis and legs are turned by.
    pub clip_turn: f32,
    /// The turn from the legs to the head, split between the chest and the neck.
    pub twist: Twist,
    /// Whether the stepper holds each foot, by [`Side::index`].
    pub stepper_feet: [bool; 2],
    /// Whether the stepper is handing the feet back to the clip.
    pub handing_back: bool,
    /// The stepper's feet, while it runs.
    pub stepper: Option<StepOutput>,
    /// The clip's ankles turned by `clip_turn`, by [`Side::index`].
    pub clip_ankles: [Vec3; 2],
    /// The ankles as drawn: the stepper's for the feet it holds, the turned clip's for the rest.
    pub ankles: [Vec3; 2],
    /// The way each knee points, a horizontal unit vector, by [`Side::index`].
    pub knees: [Vec3; 2],
    /// Whether the stepper took or began giving back the feet this frame.
    pub handover: Option<Handover>,
}

impl GaitOutput {
    /// Who holds the feet.
    pub fn holder(&self) -> Holder {
        match self.stepper_feet {
            [false, false] => Holder::Clip,
            [true, true] if !self.handing_back => Holder::Stepper,
            _ => Holder::Handover,
        }
    }
}

/// The gait's state between frames.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct StickGait {
    /// The legs' turn from the facing, and how fast it turns.
    turn: f32,
    turn_rate: f32,
    /// The last travel's heading.
    travel: Option<f32>,
    /// The stepper, from when it takes the feet until it has handed both back.
    stepper: Option<Stepper>,
    /// Whether the stepper should hold the feet; while it runs and this is clear, it hands them
    /// back.
    engaged: bool,
}

impl StickGait {
    pub const fn new() -> StickGait {
        StickGait {
            turn: 0.0,
            turn_rate: 0.0,
            travel: None,
            stepper: None,
            engaged: false,
        }
    }

    /// Whether the stepper holds either foot.
    pub fn stepping(&self) -> bool {
        self.stepper.is_some()
    }

    /// Advance the gait by one frame.
    pub fn advance(&mut self, frame: &GaitFrame, tuning: &GaitTuning) -> GaitOutput {
        let dt = frame.dt_s.max(0.0);
        let speed = frame.velocity.length();
        let moving = speed > tuning.stand_mps;
        if moving && let Some(heading) = yaw_of_flat(frame.velocity) {
            self.travel = Some(heading);
        }
        let travel = self
            .travel
            .map_or(0.0, |heading| wrap(heading - frame.facing));

        let target = if moving {
            legs_turn(travel, speed, self.turn, tuning)
        } else {
            0.0
        };
        // The turn follows as a plain offset rather than a heading, so that it swings round
        // through the facing, never the short way through its back.
        let (followed, rate) =
            critically_damped(self.turn, self.turn_rate, target, tuning.leg_follow_s, dt);
        let slew = tuning.leg_slew_deg_s.to_radians() * dt;
        let change = followed - self.turn;
        let limited = change.clamp(-slew, slew);
        self.turn += limited;
        self.turn_rate = if limited == change {
            rate
        } else {
            limited / dt.max(f32::EPSILON)
        };
        let legs = wrap(frame.facing + self.turn);

        let turned = Quat::from_rotation_y(self.turn);
        let clip_ankles = frame
            .clip_ankles
            .map(|ankle| frame.root + turned * (ankle - frame.root));
        let mut context = StepContext {
            dt_s: dt,
            root: frame.root,
            velocity: frame.velocity,
            legs,
            moving,
            handback: None,
            ground: frame.ground,
        };

        // Against the legs' target turn rather than their turn so far: a travel the turned legs
        // will face should not engage the stepper while they are still turning to it.
        let off_legs = wrap(travel - target).abs().to_degrees();
        let wants = if moving {
            let edge = if self.engaged {
                tuning.release_deg
            } else {
                tuning.engage_deg
            };
            speed < tuning.stepper_max_mps && off_legs > edge
        } else {
            self.engaged
                && (frame.hold_at_stop
                    || self
                        .stepper
                        .as_ref()
                        .is_some_and(|stepper| !stepper.settled(&context, &tuning.stepper)))
        };
        let handover = match (self.engaged, wants) {
            (false, true) => {
                // Take the feet where they are drawn: the clip's, another holder's, or the
                // stepper's for those it has not yet handed back.
                let drawn = frame.held.unwrap_or(clip_ankles);
                let start = match &self.stepper {
                    Some(stepper) => {
                        let (held, handed) = (stepper.ankles(), stepper.handed());
                        Side::BOTH.map(|side| {
                            let i = side.index();
                            if handed[i] { drawn[i] } else { held[i] }
                        })
                    }
                    None => drawn,
                };
                self.stepper = Some(Stepper::new(start, &context, &tuning.stepper));
                Some(Handover::Engaged)
            }
            (true, false) => Some(Handover::Released),
            _ => None,
        };
        self.engaged = wants;
        if !self.engaged {
            context.handback = Some(clip_ankles);
        }

        let stepper = self
            .stepper
            .as_mut()
            .map(|stepper| stepper.advance(&context, &tuning.stepper));
        let stepper_feet = stepper.map_or([false; 2], |step| step.handed.map(|handed| !handed));
        if stepper_feet == [false; 2] {
            self.stepper = None;
        }
        let ankles = match &stepper {
            Some(step) => Side::BOTH.map(|side| {
                let i = side.index();
                if stepper_feet[i] {
                    step.ankles[i]
                } else {
                    clip_ankles[i]
                }
            }),
            None => clip_ankles,
        };
        let out = tuning.stepper.knee_out_deg.to_radians();
        let knees = Side::BOTH.map(|side| direction(legs - side.across() * out));

        GaitOutput {
            speed,
            travel,
            band: Band::of(travel, tuning),
            legs,
            clip_turn: self.turn,
            twist: Twist::between(legs, frame.head, tuning),
            stepper_feet,
            handing_back: self.stepper.is_some() && !self.engaged,
            stepper,
            clip_ankles,
            ankles,
            knees,
            handover,
        }
    }
}

#[cfg(test)]
mod tests;
