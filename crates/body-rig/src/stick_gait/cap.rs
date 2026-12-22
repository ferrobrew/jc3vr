//! The stick's speed held, as the stick is pushed backward, to a jog the stepper steps.
//!
//! Past the run's reach the legs cannot face the travel without turning the neck further than it
//! can go, so a backward run would play the run clip on legs turned only part of the way and its
//! feet would slide. Below the stepper's top speed the stepper backpedals instead, so the backward
//! speed is held there. The hold eases in with the stick's angle, so that sweeping the stick round
//! from the side to straight back slows Rico smoothly, never in a step.
//!
//! Angles are radians from the forward of the frame the stick is turned by (the head's heading, or
//! the off hand's), not from Rico's facing: a glance to the side turns that frame and the travel
//! together before the body follows, and must not change a strafe's speed.

use crate::math::{angle::wrap, smooth::smoothstep_between};

/// How far the stick's speed is held back as its travel turns backward.
///
/// The backward speed cap's tuning.
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(deny_unknown_fields)
)]
#[derive(Debug, Copy, Clone, PartialEq)]
pub struct BackwardCap {
    /// The fastest Rico moves straight back, metres per second: a jog the legs step backward.
    ///
    /// Keep it below the stepper's top speed (`stick_gait.gait.stepper_max_mps`), so that the
    /// stepper, not the run clip, holds the feet at every backward speed.
    pub speed_mps: f32,
    /// The stick pushed within this of straight ahead keeps the game's speed, degrees.
    pub from_deg: f32,
    /// The stick pushed this far or further from straight ahead is held to `speed_mps` in full,
    /// degrees; between the two the hold eases in.
    pub full_deg: f32,
    /// How far into the ease the legs start to swing from facing a run's travel to facing away
    /// from it, from 0 to 1.
    ///
    /// Until then the run clip still holds the feet, too fast for the stepper, and its feet slide
    /// by however far the legs are from the travel; the swing belongs where the hold has brought
    /// the speed down to the stepper's. A later start slides less and swings the legs faster as
    /// the stick sweeps past.
    pub backpedal_from: f32,
}

impl BackwardCap {
    pub const fn new() -> Self {
        Self {
            speed_mps: 2.5,
            from_deg: 100.0,
            full_deg: 130.0,
            backpedal_from: 0.65,
        }
    }

    /// How much of the hold a travel `travel` radians from the stick's forward takes: zero within
    /// `from_deg`, one from `full_deg`, eased between.
    pub fn share(&self, travel: f32) -> f32 {
        let away = wrap(travel).abs().to_degrees();
        if self.full_deg <= self.from_deg {
            return if away >= self.full_deg { 1.0 } else { 0.0 };
        }
        smoothstep_between(self.from_deg, self.full_deg, away)
    }

    /// How far a travel `travel` radians from the stick's forward has the legs step backward rather
    /// than run ([`legs_turn`](crate::stick_gait::turn::legs_turn)): zero until `backpedal_from` of
    /// the hold, one with the hold in full.
    pub fn backpedal(&self, travel: f32) -> f32 {
        let from = self.backpedal_from.clamp(0.0, 1.0);
        let share = self.share(travel);
        if from >= 1.0 {
            return if share >= 1.0 { 1.0 } else { 0.0 };
        }
        ((share - from) / (1.0 - from)).clamp(0.0, 1.0)
    }

    /// `speed` held back for a travel `travel` radians from the stick's forward: a speed at or under
    /// `speed_mps` is kept, and a faster one is eased toward `speed_mps` by [`share`](Self::share).
    pub fn capped(&self, speed: f32, travel: f32) -> f32 {
        if !speed.is_finite() || speed <= self.speed_mps {
            return speed;
        }
        speed + (self.speed_mps - speed) * self.share(travel)
    }
}

impl Default for BackwardCap {
    fn default() -> Self {
        Self::new()
    }
}
