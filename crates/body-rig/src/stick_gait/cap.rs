//! The stick's speed held, as its travel turns backward from Rico's facing, to a speed the stepper
//! plants cleanly.
//!
//! Past the run's reach the legs cannot face the travel without turning the neck further than it
//! can go, so a backward run would play the run clip on legs turned only part of the way and its
//! feet would slide. Below the stepper's top speed the stepper backpedals with no slide at all, so
//! the backward speed is held there instead. The hold eases in with the travel's angle, so that
//! sweeping the stick round from the side to straight back slows Rico smoothly, never in a step.
//!
//! Angles are radians from the facing, as the gait's travel is ([`crate::stick_gait::turn`]).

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
    /// The fastest Rico moves straight back, metres per second: a jog the stepper plants cleanly.
    ///
    /// Keep it below the stepper's top speed (`stick_gait.gait.stepper_max_mps`), so that the
    /// stepper, not the run clip, holds the feet at every backward speed.
    pub speed_mps: f32,
    /// Travel within this of the facing keeps the game's speed, degrees.
    pub from_deg: f32,
    /// Travel this far or further from the facing is held to `speed_mps` in full, degrees; between
    /// the two the hold eases in.
    pub full_deg: f32,
}

impl BackwardCap {
    pub const fn new() -> Self {
        Self {
            speed_mps: 1.9,
            from_deg: 100.0,
            full_deg: 130.0,
        }
    }

    /// How much of the hold a travel `travel` radians from the facing takes: zero within
    /// `from_deg`, one from `full_deg`, eased between.
    pub fn share(&self, travel: f32) -> f32 {
        let away = wrap(travel).abs().to_degrees();
        if self.full_deg <= self.from_deg {
            return if away >= self.full_deg { 1.0 } else { 0.0 };
        }
        smoothstep_between(self.from_deg, self.full_deg, away)
    }

    /// `speed` held back for a travel `travel` radians from the facing: a speed at or under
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
