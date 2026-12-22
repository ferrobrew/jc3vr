//! The legs under stick locomotion: which way they face and what steps them, from the root's
//! travel against Rico's facing, so that a sideways or backward stick does not play the forward
//! walk under a body sliding another way.
//!
//! - [`turn`]: the travel's band against the facing, the legs' turn for it at a walk and at a run,
//!   and the split of the turn from the legs to the head between the chest and the neck.
//! - [`stepper`]: ankle targets that step the legs in any direction against their forward, phased
//!   by the distance travelled.
//! - [`tuning`]: the bands' edges, the turn's follow, and the stepper's stride.
//! - [`cap`]: the stick's speed held to a jog the stepper steps as the stick is pushed backward.
//!
//! [`StickGait`] runs them together. Near forward the game's forward clip keeps the feet, its legs
//! turned to the travel; once the travel is far enough from the turned legs' forward (sideways and
//! backward at a walk), the stepper takes the feet where the clip left them, and when it is no
//! longer wanted it hands each foot back on a swing that lands on the clip's ankle. At a run the
//! legs turn toward the travel as far as `run_reach_deg` and the clip keeps the feet; backward,
//! where the cap leaves no run, the legs keep the walk's turn at every speed.
//!
//! The legs' turn is an offset from Rico's facing, but the legs are swung in the world: a frame's
//! change of the facing alone (the body turning under a glance) is taken out of the offset before
//! the turn follows its target, so the legs stay on the travel while the body comes round to it.
//! A turn the facing and the travel share (the stick turning the whole view) carries the legs with
//! it.
//!
//! Where the caller gives the legs ([`Legs`]), the stepper's stride and landings are held to what
//! they reach, and the gait says how far the pelvis comes down for the stepper's feet
//! ([`GaitOutput::pelvis_drop_m`]). A target beyond its leg is not a planted foot: the drawn foot
//! hangs at the leg's end and is dragged along by the hip.
//!
//! Headings follow [`crate::math::angle`]; the gait works in whatever frame its inputs share, with
//! +Y up.

pub mod cap;
pub mod stepper;
pub mod tuning;
pub mod turn;

use glam::{Mat4, Quat, Vec2, Vec3};

pub use crate::stick_gait::{
    cap::BackwardCap,
    stepper::{Landing, LegReach, StepCause, StepContext, StepOutput, Stepper},
    tuning::{GaitTuning, StepperTuning},
    turn::{Band, Twist},
};
use crate::{
    leg::pelvis_drop,
    math::{
        Side,
        angle::{direction, wrap, yaw_of_flat},
        smooth::critically_damped,
    },
    stick_gait::turn::{legs_turn, most_turn},
};

/// Rico's legs as the clip's posture stands them, before the gait turns it.
#[derive(Debug, Copy, Clone, PartialEq)]
pub struct Legs {
    /// The hip joints, by [`Side::index`].
    pub hips: [Vec3; 2],
    /// How far a hip reaches its ankle with the knee straight, metres.
    pub leg_m: f32,
}

/// The stick as the backward cap reads it.
#[derive(Debug, Copy, Clone, PartialEq)]
pub struct Capped {
    /// The cap the stick's speed is held to.
    pub cap: BackwardCap,
    /// The heading of the frame the stick is turned by.
    pub stick_forward: f32,
}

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
    /// The backward cap and the frame it reads the stick in, while the cap holds the stick's
    /// speed; without it a backward run turns the legs as any run does.
    pub capped: Option<Capped>,
    /// The ankles as the game's clip posed them this frame, by [`Side::index`], with the legs
    /// facing Rico's facing.
    pub clip_ankles: [Vec3; 2],
    /// Rico's legs, for how far the stepper may stride; without them nothing bounds the stride and
    /// the pelvis does not come down.
    pub legs: Option<Legs>,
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
    /// How far the pelvis comes down for the feet the stepper holds to be within their legs'
    /// reach, metres.
    pub pelvis_drop_m: f32,
    /// Whether the stepper took or began giving back the feet this frame.
    pub handover: Option<Handover>,
}

impl GaitOutput {
    /// Carry the frame's result into another frame, as [`StickGait::carry`] carries the gait.
    pub fn carry(&mut self, carry: &Mat4, turn: f32) {
        self.legs = wrap(self.legs + turn);
        let point = |at: Vec3| carry.transform_point3(at);
        self.ankles = self.ankles.map(point);
        self.clip_ankles = self.clip_ankles.map(point);
        self.knees = self.knees.map(|way| carry.transform_vector3(way));
        if let Some(step) = &mut self.stepper {
            step.ankles = step.ankles.map(point);
            step.targets = step.targets.map(point);
        }
    }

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
    /// The last frame's facing.
    facing: Option<f32>,
    /// The last travel's heading.
    travel: Option<f32>,
    /// How far below the legs' full reach the stepper's stride has the hips, metres, eased, and how
    /// fast it changes.
    crouch_m: f32,
    crouch_rate: f32,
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
            facing: None,
            travel: None,
            crouch_m: 0.0,
            crouch_rate: 0.0,
            stepper: None,
            engaged: false,
        }
    }

    /// Carry the gait's state into another frame, both as they stand now: `carry` takes a point of
    /// the old frame to the new, and turns a heading by `turn` radians. The legs keep where they
    /// face and stand.
    pub fn carry(&mut self, carry: &Mat4, turn: f32) {
        self.facing = self.facing.map(|heading| wrap(heading + turn));
        self.travel = self.travel.map(|heading| wrap(heading + turn));
        if let Some(stepper) = &mut self.stepper {
            stepper.carry(carry);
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
        let mut travel_turned = 0.0;
        if moving && let Some(heading) = yaw_of_flat(frame.velocity) {
            travel_turned = self.travel.map_or(0.0, |last| wrap(heading - last));
            self.travel = Some(heading);
        }
        let travel = self
            .travel
            .map_or(0.0, |heading| wrap(heading - frame.facing));
        // The legs stay where they face in the world while the body turns over them, unless the
        // travel turns with it. They follow the facing no further round than they ever turn.
        let facing_turned = self
            .facing
            .replace(frame.facing)
            .map_or(0.0, |last| wrap(frame.facing - last));
        let most = most_turn(tuning);
        self.turn = (self.turn - facing_turned + shared_turn(facing_turned, travel_turned))
            .clamp(-most, most);

        let target = if moving {
            let backpedal = frame.capped.map_or(0.0, |capped| {
                self.travel.map_or(0.0, |heading| {
                    capped.cap.backpedal(heading - capped.stick_forward)
                })
            });
            legs_turn(travel, speed, self.turn, backpedal, tuning)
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
            reach: frame.legs.map(|legs| LegReach {
                leg_m: legs.leg_m,
                hip_half_m: (legs.hips[1] - legs.hips[0]).length() * 0.5,
            }),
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
        let pelvis_drop_m = self.pelvis_drop(frame, &context, turned, stepper.as_ref(), tuning);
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
            pelvis_drop_m,
            handover,
        }
    }

    /// How far the pelvis comes down for the feet the stepper holds.
    ///
    /// The stride asks for one hip height throughout, eased in and out as the stepper takes and
    /// gives back the feet, rather than the height each foot needs at each moment: the feet stand
    /// furthest from the hips only as they land and lift, and hips that came down for just those
    /// moments would dip sharply twice a cycle. A foot that stands further than the stride's own
    /// (a turn or a change of direction left it there) still brings the hips down as far as it
    /// needs, within `max_drop_m`.
    fn pelvis_drop(
        &mut self,
        frame: &GaitFrame,
        context: &StepContext,
        turned: Quat,
        stepper: Option<&StepOutput>,
        tuning: &GaitTuning,
    ) -> f32 {
        let held = stepper.map_or([None; 2], |step| {
            Side::BOTH.map(|side| {
                let i = side.index();
                (!step.handed[i]).then_some(step.ankles[i])
            })
        });
        let wanted = stepper
            .filter(|_| self.engaged)
            .map_or(0.0, |step| step.crouch_m);
        let (crouch, rate) = critically_damped(
            self.crouch_m,
            self.crouch_rate,
            wanted,
            tuning.stepper.crouch_ease_s,
            context.dt_s,
        );
        (self.crouch_m, self.crouch_rate) = (crouch.max(0.0), rate);
        let Some(legs) = frame.legs else {
            return 0.0;
        };
        let hips = legs
            .hips
            .map(|hip| frame.root + turned * (hip - frame.root));
        let stepper_tuning = &tuning.stepper;
        let full = legs.leg_m * stepper_tuning.reach_share;
        let needed = pelvis_drop(hips, held, full, stepper_tuning.max_drop_m);
        let over = (hips[0].y + hips[1].y) * 0.5 - frame.root.y - stepper_tuning.ankle_height_m;
        let stride = (over - (full - self.crouch_m)).clamp(0.0, self.crouch_m);
        needed.max(stride).min(stepper_tuning.max_drop_m)
    }
}

/// The part of a frame's turn of the facing, `facing`, that the travel's turn `travel` shares:
/// the smaller of the two where they turn the same way, and none otherwise.
fn shared_turn(facing: f32, travel: f32) -> f32 {
    if facing * travel <= 0.0 {
        0.0
    } else {
        facing.signum() * facing.abs().min(travel.abs())
    }
}

#[cfg(test)]
mod tests;
