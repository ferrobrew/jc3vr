//! Which way the legs face for a travel against the facing, and how the turn between the legs and
//! the head splits between the chest and the neck.
//!
//! Turns are radians from the facing, positive to the left, as headings are
//! ([`crate::math::angle`]).

use std::f32::consts::PI;

use crate::{
    math::{angle::wrap, smooth::smoothstep_between},
    stick_gait::tuning::GaitTuning,
};

/// Where the travel lies against the facing.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash)]
pub enum Band {
    /// Within `forward_deg` of the facing.
    Forward,
    /// Between `forward_deg` and `back_deg`.
    Side,
    /// Past `back_deg`.
    Back,
}

impl Band {
    /// The bands in order round from the facing.
    pub const ALL: [Band; 3] = [Band::Forward, Band::Side, Band::Back];

    /// The band of a travel `travel` radians from the facing.
    pub fn of(travel: f32, tuning: &GaitTuning) -> Band {
        let away = wrap(travel).abs().to_degrees();
        if away <= tuning.forward_deg {
            Band::Forward
        } else if away < tuning.back_deg {
            Band::Side
        } else {
            Band::Back
        }
    }

    /// The band's lowercase name.
    pub const fn label(self) -> &'static str {
        match self {
            Band::Forward => "forward",
            Band::Side => "side",
            Band::Back => "back",
        }
    }
}

/// The legs' turn from the facing at a walk, for a travel `travel` radians from it.
///
/// Within `forward_deg` the legs face the travel. Past `back_deg` they face directly away from it.
/// Between the two they turn back linearly from facing the travel to facing away from it, so the
/// turn is continuous everywhere, never more than the larger of the two edges' turns, and the
/// travel against the legs runs from forward to backward across the side band.
pub fn walk_turn(travel: f32, tuning: &GaitTuning) -> f32 {
    let travel = wrap(travel);
    let away = travel.abs();
    let forward = tuning.forward_deg.to_radians();
    let back = tuning.back_deg.to_radians();
    let turn = if away <= forward {
        away
    } else if away < back {
        let share = (away - forward) / (back - forward);
        forward + (back - PI - forward) * share
    } else {
        away - PI
    };
    turn * travel.signum()
}

/// The legs' turn from the facing at a run, for a travel `travel` radians from it: toward the
/// travel, as far as `run_reach_deg`.
///
/// A travel past the reach within `run_back_hold_deg` of straight back is reached round the side
/// `side` gives, positive for the left (zero for the travel's own side), so that the legs do not
/// swing from one side to the other as the travel wavers across straight back.
pub fn run_turn(travel: f32, side: f32, tuning: &GaitTuning) -> f32 {
    let travel = wrap(travel);
    let reach = tuning.run_reach_deg.to_radians().min(PI);
    if travel.abs() <= reach {
        return travel;
    }
    let from_back = PI - travel.abs();
    let towards = if from_back < tuning.run_back_hold_deg.to_radians() && side != 0.0 {
        side.signum()
    } else {
        travel.signum()
    };
    reach * towards
}

/// How far the legs turn as at a run at `speed`: zero up to `walk_to_mps`, one from
/// `run_from_mps`, eased between.
pub fn run_share(speed: f32, tuning: &GaitTuning) -> f32 {
    smoothstep_between(tuning.walk_to_mps, tuning.run_from_mps, speed)
}

/// The legs' turn from the facing at `speed` for a travel `travel` radians from it: the walk's
/// turn eased to the run's as the speed rises. `side` picks the side a run's reach turns to past it
/// ([`run_turn`]).
///
/// `backpedal` is how far the backward cap has the legs step backward rather than run
/// ([`BackwardCap::backpedal`](crate::stick_gait::BackwardCap::backpedal)): at one the legs keep
/// the walk's turn at any speed, so that a backward jog faces away from its travel and the stepper
/// steps it, rather than swinging toward a travel no run plays.
///
/// The turn is an offset from the facing, not a heading: it eases between the two as plain
/// numbers, so that the legs always swing round through the facing, never through its back.
pub fn legs_turn(travel: f32, speed: f32, side: f32, backpedal: f32, tuning: &GaitTuning) -> f32 {
    let walk = walk_turn(travel, tuning);
    let run = run_turn(travel, side, tuning);
    walk + (run - walk) * run_share(speed, tuning) * (1.0 - backpedal.clamp(0.0, 1.0))
}

/// The furthest the legs turn from the facing at any speed and travel, radians.
pub fn most_turn(tuning: &GaitTuning) -> f32 {
    tuning
        .run_reach_deg
        .max(tuning.forward_deg)
        .max(180.0 - tuning.back_deg)
        .to_radians()
        .min(PI)
}

/// The turn from the legs to the head, split between the chest and the neck.
#[derive(Debug, Copy, Clone, PartialEq)]
pub struct Twist {
    /// The whole turn from the legs to the head.
    pub total: f32,
    /// The chest's share, within `torso_limit_deg`.
    pub chest: f32,
    /// The neck's share: what the chest leaves.
    pub neck: f32,
}

impl Twist {
    /// The turn from the legs at `legs` to the head at `head`, both headings.
    pub fn between(legs: f32, head: f32, tuning: &GaitTuning) -> Twist {
        let total = wrap(head - legs);
        let limit = tuning.torso_limit_deg.to_radians();
        let chest = total.clamp(-limit, limit);
        Twist {
            total,
            chest,
            neck: total - chest,
        }
    }

    /// Whether the neck turns further than it comfortably can.
    pub fn neck_strained(&self, tuning: &GaitTuning) -> bool {
        self.neck.abs() > tuning.neck_limit_deg.to_radians()
    }
}
