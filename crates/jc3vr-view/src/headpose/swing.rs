//! A watch on the view's frame turning without the player's head over a short window. Pure.
//!
//! The view's tick poses are logged when one tick turns far ([`crate::headpose::xr`]), but a swing
//! the body frame carries the view through over several ticks, each a fraction of that, passes
//! unseen. [`SwingWatch`] sums the frame's turn over a sliding window and reports a swing past a
//! limit once per window.

use std::collections::VecDeque;

use body_rig::math::angle::wrap;

/// The view frame's heading over the last window, as a running sum of its turns.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct SwingWatch {
    /// The seconds and the summed turn at each sample still in the window, oldest first.
    samples: VecDeque<(f64, f32)>,
    /// The last sample's heading and the turn summed to it.
    last: Option<(f32, f32)>,
    /// Until when a reported swing is not reported again, seconds.
    quiet_until: f64,
}

impl SwingWatch {
    pub const fn new() -> Self {
        Self {
            samples: VecDeque::new(),
            last: None,
            quiet_until: f64::NEG_INFINITY,
        }
    }

    /// Fold in the frame's heading `heading` at `now` seconds, and return the turn over the last
    /// `window_s` seconds, radians, when it passes `limit` and no swing was reported within the
    /// window.
    pub fn sample(&mut self, now: f64, heading: f32, window_s: f32, limit: f32) -> Option<f32> {
        if !heading.is_finite() || !now.is_finite() {
            *self = Self::new();
            return None;
        }
        let summed = match self.last {
            Some((previous, summed)) => summed + wrap(heading - previous),
            None => 0.0,
        };
        self.last = Some((heading, summed));
        let window = f64::from(window_s.max(0.0));
        while self
            .samples
            .front()
            .is_some_and(|(at, _)| now - at > window)
        {
            self.samples.pop_front();
        }
        self.samples.push_back((now, summed));
        let oldest = self.samples.front().map_or(summed, |(_, turn)| *turn);
        let turn = summed - oldest;
        if turn.abs() <= limit || now < self.quiet_until {
            return None;
        }
        self.quiet_until = now + window;
        Some(turn)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f64 = 1.0 / 75.0;

    #[test]
    fn a_sustained_swing_is_reported_once_and_a_slow_turn_is_not() {
        let limit = 90f32.to_radians();
        let mut watch = SwingWatch::new();
        let mut heading = 0.0f32;
        let mut reports = vec![];
        // Twenty degrees a tick for nine ticks, each under a per-tick limit.
        for tick in 0..60 {
            if (5..14).contains(&tick) {
                heading = wrap(heading + 20f32.to_radians());
            }
            if let Some(turn) = watch.sample(tick as f64 * DT, heading, 0.5, limit) {
                reports.push(turn.to_degrees());
            }
        }
        assert_eq!(reports.len(), 1, "{reports:?}");
        assert!(reports[0] > 90.0 && reports[0] <= 180.0, "{reports:?}");

        // A steady turn of 60 degrees a second never turns 90 in half a second.
        let mut watch = SwingWatch::new();
        let mut heading = 0.0f32;
        for tick in 0..600 {
            heading = wrap(heading + 60f32.to_radians() * DT as f32);
            assert_eq!(watch.sample(tick as f64 * DT, heading, 0.5, limit), None);
        }
    }

    #[test]
    fn a_turn_across_the_half_turn_is_summed_not_wrapped() {
        let limit = 90f32.to_radians();
        let mut watch = SwingWatch::new();
        let mut reported = None;
        for (tick, degrees) in [170.0f32, -170.0, -130.0, -90.0, -60.0].iter().enumerate() {
            reported =
                reported.or(watch.sample(tick as f64 * DT, degrees.to_radians(), 0.5, limit));
        }
        // Reported as it passes the limit: from 170 degrees to -90 is a turn of 100, not 260.
        let turn = reported.expect("a 100 degree swing").to_degrees();
        assert!((turn - 100.0).abs() < 0.01, "{turn}");
    }
}
