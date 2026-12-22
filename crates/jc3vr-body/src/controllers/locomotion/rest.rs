//! Whether a thrown body has come to rest. Pure.
//!
//! The rule system's states do not say it: a crash landing's ragdoll slides on for seconds in one
//! state, and a body that lies still passes through several. [`Rest`] reads the body's own speed
//! instead, the faster of its hips and its neck, and calls it at rest once the speed has stayed low
//! for a moment, whatever the ragdoll, get-up, or death state. It leaves rest at a higher speed, so
//! a body that slides to a stop does not flip between the two.
//!
//! A low speed alone would also catch a body at the top of its throw, which hangs nearly still for
//! as long. That body gains downward speed at close to gravity's rate and one on the ground does
//! not, so a body that falls away over the wait is not at rest.
//!
//! The speeds and the times are real ones: the view is the player's, and in the slow motion of a
//! death the body moves as slowly as the player sees it move.

use glam::Vec3;

use crate::controllers::locomotion::tuning::RestTuning;

/// The two points of the body its speed is read from, world space.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(crate) struct RestPoints {
    pub(crate) hips: Vec3,
    pub(crate) neck: Vec3,
}

/// Whether the thrown body is at rest.
#[derive(Debug, Copy, Clone, PartialEq, Default)]
pub(crate) struct Rest {
    /// The body's points last tick, thrown or not, so a throw's first tick has a speed.
    last: Option<RestPoints>,
    state: State,
    /// The body's speed over the last tick, metres per second, once two ticks have been read.
    speed_mps: Option<f32>,
}

#[derive(Debug, Copy, Clone, PartialEq, Default)]
enum State {
    /// Moving, or not thrown.
    #[default]
    Moving,
    /// Slow for `calm_s` seconds so far. `fall_from` is its vertical speed `fall_s` seconds ago,
    /// which the fall is measured against.
    Calming {
        calm_s: f32,
        fall_from: f32,
        fall_s: f32,
    },
    /// At rest, and past the release speed for `fast_s` seconds.
    Resting { fast_s: f32 },
}

impl Rest {
    pub(crate) const fn new() -> Self {
        Self {
            last: None,
            state: State::Moving,
            speed_mps: None,
        }
    }

    /// Fold in one tick of `dt` real seconds with the body's `points`, `None` where they were not
    /// measured, which keeps the last answer. `thrown` says a ragdoll, a get-up, or a death moves
    /// the body; nothing else is at rest. Returns whether the body is at rest.
    pub(crate) fn step(
        &mut self,
        points: Option<RestPoints>,
        thrown: bool,
        dt: f32,
        tuning: &RestTuning,
    ) -> bool {
        let points = points.filter(|points| points.hips.is_finite() && points.neck.is_finite());
        let last = std::mem::replace(&mut self.last, points);
        if !thrown {
            self.state = State::Moving;
        }
        let (Some(points), Some(last)) = (points, last) else {
            self.speed_mps = None;
            return self.at_rest();
        };
        if !(dt.is_finite() && dt > 0.0) {
            return self.at_rest();
        }
        let hips = (points.hips - last.hips) / dt;
        let neck = (points.neck - last.neck) / dt;
        let speed = hips.length().max(neck.length());
        self.speed_mps = Some(speed);
        if thrown {
            self.state = self.state.step(speed, 0.5 * (hips.y + neck.y), dt, tuning);
        }
        self.at_rest()
    }

    pub(crate) fn at_rest(&self) -> bool {
        matches!(self.state, State::Resting { .. })
    }

    /// The body's speed over the last tick, metres per second.
    pub(crate) fn speed_mps(&self) -> Option<f32> {
        self.speed_mps
    }
}

impl State {
    /// One tick at `speed`, rising at `rise`, metres per second.
    fn step(self, speed: f32, rise: f32, dt: f32, tuning: &RestTuning) -> Self {
        if let Self::Resting { fast_s } = self {
            let fast_s = if speed > tuning.release_mps {
                fast_s + dt
            } else {
                0.0
            };
            return if fast_s > 0.0 && fast_s >= tuning.release_s {
                Self::Moving
            } else {
                Self::Resting { fast_s }
            };
        }
        if speed >= tuning.speed_mps {
            return Self::Moving;
        }
        // The speed is the mean over the tick, so the tick itself was calm.
        let begun = Self::Calming {
            calm_s: dt,
            fall_from: rise,
            fall_s: 0.0,
        };
        let calming = match self {
            Self::Calming {
                calm_s,
                fall_from,
                fall_s,
            } => {
                let fall_s = fall_s + dt;
                if fall_from - rise > tuning.fall_mps2 * fall_s.max(tuning.settle_s) {
                    begun
                } else {
                    Self::Calming {
                        calm_s: calm_s + dt,
                        fall_from,
                        fall_s,
                    }
                }
            }
            _ => begun,
        };
        match calming {
            Self::Calming { calm_s, .. } if calm_s >= tuning.settle_s => {
                Self::Resting { fast_s: 0.0 }
            }
            calming => calming,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::controllers::locomotion::tuning::LOCOMOTION;

    const DT: f32 = 1.0 / 30.0;

    /// Runs a body whose speed at each time `velocity` gives, for `seconds` at `dt` a tick, and
    /// returns whether it was at rest after each tick.
    fn run(velocity: impl Fn(f32) -> Vec3, seconds: f32, dt: f32) -> Vec<bool> {
        let tuning = LOCOMOTION.get().rest;
        let mut rest = Rest::new();
        let mut at = Vec3::new(9000.0, 1500.0, -4000.0);
        let points = |at: Vec3| RestPoints {
            hips: at,
            neck: at + Vec3::Y * 0.5,
        };
        rest.step(Some(points(at)), true, dt, &tuning);
        let ticks = (seconds / dt).round() as usize;
        (0..ticks)
            .map(|tick| {
                at += velocity((tick as f32 + 0.5) * dt) * dt;
                rest.step(Some(points(at)), true, dt, &tuning)
            })
            .collect()
    }

    #[test]
    fn a_body_thrown_up_is_not_at_rest_at_the_top_of_its_throw() {
        // Straight up at 6 m/s: under the rest speed for most of a second about the top.
        let thrown = run(|t| Vec3::Y * (6.0 - 9.81 * t), 1.2, DT);
        assert!(thrown.iter().all(|resting| !resting), "{thrown:?}");
        // And with some way on it, as a car's hit gives.
        let hit = run(|t| Vec3::new(2.0, 5.0 - 9.81 * t, 0.0), 1.0, DT);
        assert!(hit.iter().all(|resting| !resting), "{hit:?}");
    }

    #[test]
    fn a_body_that_slides_to_a_stop_comes_to_rest_once_and_stays() {
        let tuning = LOCOMOTION.get().rest;
        // The slide jitters about the rest speed on its way down to a stop.
        let slide = |t: f32| {
            let jitter = if (t / DT) as i32 % 2 == 0 { 0.4 } else { -0.4 };
            Vec3::X * ((8.0 - 6.0 * t).max(0.0) + jitter)
        };
        let resting = run(slide, 2.0, DT);
        let changes = resting.windows(2).filter(|w| w[0] != w[1]).count();
        assert_eq!(changes, 1, "{resting:?}");
        assert!(!resting[0] && *resting.last().unwrap());
        // No sooner than the wait after the speed first passes under the limit.
        let first = resting.iter().position(|resting| *resting).unwrap() as f32 * DT;
        let slow_from = (8.0 - tuning.speed_mps - 0.4) / 6.0;
        assert!(first >= slow_from + tuning.settle_s - 2.0 * DT, "{first}");
    }

    #[test]
    fn a_body_struck_again_leaves_rest_and_one_long_tick_does_not_unsettle_it() {
        let tuning = LOCOMOTION.get().rest;
        let mut rest = Rest::new();
        let mut at = Vec3::ZERO;
        let mut step = |by: Vec3| {
            at += by;
            let points = RestPoints { hips: at, neck: at };
            rest.step(Some(points), true, DT, &tuning)
        };
        for _ in 0..30 {
            step(Vec3::X * 0.5 * DT);
        }
        assert!(step(Vec3::ZERO));
        // One tick that covers two ticks' way: the body did not speed up.
        assert!(step(Vec3::X * (tuning.release_mps + 1.0) * DT));
        assert!(step(Vec3::ZERO));
        // A blow.
        step(Vec3::X * 12.0 * DT);
        assert!(!step(Vec3::X * 12.0 * DT));
    }

    #[test]
    fn in_slow_motion_the_body_rests_as_slowly_as_the_player_sees_it_move() {
        // The death's ticks come every third of a second. A body that settles at a metre a second
        // is at rest at once, where in the game's own seconds it would do ten.
        let resting = run(|_| Vec3::X, 1.0, 1.0 / 3.0);
        assert_eq!(resting, [true, true, true]);
    }

    #[test]
    fn only_a_thrown_body_rests_and_a_lost_measure_keeps_the_answer() {
        let tuning = LOCOMOTION.get().rest;
        let mut rest = Rest::new();
        let points = Some(RestPoints {
            hips: Vec3::ZERO,
            neck: Vec3::Y,
        });
        for _ in 0..30 {
            assert!(!rest.step(points, false, DT, &tuning));
        }
        for _ in 0..30 {
            rest.step(points, true, DT, &tuning);
        }
        assert!(rest.at_rest());
        assert!(rest.step(None, true, DT, &tuning));
        assert_eq!(rest.speed_mps(), None);
        assert!(rest.step(points, true, f32::NAN, &tuning));
        assert!(!rest.step(points, false, DT, &tuning));
    }
}
