//! A watch on the view's frame turning without the player's head over a short window. Pure.
//!
//! The view's tick poses are logged when one tick turns far ([`crate::headpose::xr`]), but a swing
//! the body frame carries the view through over several ticks, each a fraction of that, passes
//! unseen. [`SwingWatch`] sums the frame's turn over a sliding window and reports a swing past a
//! limit once per window.
//!
//! Both read the turn with [`turn_between`] rather than from the two headings. A heading reverses
//! as a frame pitches past upside down, which a view that rides a tumbling body does without
//! turning at all.

use std::collections::VecDeque;

use body_rig::math::{
    angle::{heading, wrap},
    rotation::twist_angle,
};
use glam::{Quat, Vec3};

/// How far a frame turned about the world's up from `from` to `to`, radians, positive to the left:
/// the smaller of the change of its heading and the rotation's own twist about up.
///
/// A turn shows in both. A frame that pitches past upside down reverses its heading and twists
/// about nothing, and one that rolls most of the way over in a step twists by an angle the roll
/// makes, with its heading where it was.
pub(crate) fn turn_between(from: Quat, to: Quat) -> f32 {
    let heading = wrap(heading(to) - heading(from));
    let twist = twist_angle(to * from.inverse(), Vec3::Y);
    if heading.abs() < twist.abs() {
        heading
    } else {
        twist
    }
}

/// The view frame's turn over the last window, as a running sum of its turns.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct SwingWatch {
    /// The seconds and the summed turn at each sample still in the window, oldest first.
    samples: VecDeque<(f64, f32)>,
    /// The last sample's frame and the turn summed to it.
    last: Option<(Quat, f32)>,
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

    /// Take the turn `yaw` of the frame about its own up out of the swing: the cockpit baseline
    /// turned back by as much in the same frame, so the view did not move.
    pub fn fold(&mut self, yaw: f32) {
        if let Some((frame, _)) = self.last.as_mut()
            && yaw.is_finite()
        {
            *frame *= Quat::from_rotation_y(yaw);
        }
    }

    /// Fold in the view's frame at `now` seconds, and return its turn over the last `window_s`
    /// seconds, radians, when it passes `limit` and no swing was reported within the window.
    pub fn sample(&mut self, now: f64, frame: Quat, window_s: f32, limit: f32) -> Option<f32> {
        if !frame.is_finite() || !now.is_finite() {
            *self = Self::new();
            return None;
        }
        let summed = match self.last {
            Some((previous, summed)) => summed + turn_between(previous, frame),
            None => 0.0,
        };
        self.last = Some((frame, summed));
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

    fn facing(heading: f32) -> Quat {
        Quat::from_rotation_y(heading)
    }

    /// A frame heading `heading` and pitched `pitch` down about its own right axis, degrees.
    fn pitched(heading: f32, pitch: f32) -> Quat {
        facing(heading.to_radians()) * Quat::from_rotation_x(-pitch.to_radians())
    }

    #[test]
    fn a_view_that_pitches_right_over_does_not_turn() {
        let limit = 90f32.to_radians();
        let mut watch = SwingWatch::new();
        let mut last: Option<Quat> = None;
        let mut reversed = false;
        // A tumble ridden whole: over the top at 540 degrees a second, twice round.
        for tick in 0..100 {
            let frame = pitched(110.0, tick as f32 * 7.2);
            if let Some(last) = last {
                assert!(turn_between(last, frame).abs() < 1e-3, "tick {tick}");
                reversed |= wrap(heading(frame) - heading(last)).abs() > 3.0;
            }
            last = Some(frame);
            assert_eq!(watch.sample(tick as f64 * DT, frame, 0.5, limit), None);
        }
        assert!(reversed, "the heading itself reverses on the way");
    }

    #[test]
    fn a_turn_reads_the_same_level_pitched_and_banked_and_a_roll_reads_none() {
        for frame in [
            Quat::IDENTITY,
            pitched(40.0, 60.0),
            pitched(-100.0, 150.0),
            pitched(20.0, 48.0) * Quat::from_rotation_z(0.6),
        ] {
            for turn in [-70f32, -5.0, 25.0, 120.0] {
                let read = turn_between(frame, facing(turn.to_radians()) * frame);
                assert!(
                    (read.to_degrees() - turn).abs() < 0.05,
                    "{turn} from {frame}: {}",
                    read.to_degrees()
                );
            }
        }
        // Out of a flipped car's seat, whose frame is upside down by its roll, in one tick.
        let flipped = facing(-2.6) * Quat::from_rotation_z(165f32.to_radians());
        let up = pitched((-2.6f32).to_degrees(), -38.0);
        assert!(turn_between(flipped, up).abs().to_degrees() < 25.0);
    }

    #[test]
    fn a_turn_folded_into_the_baseline_is_not_a_swing() {
        let limit = 90f32.to_radians();
        let window = |fold: bool| {
            let mut watch = SwingWatch::new();
            let mut reported = None;
            let mut frame = pitched(23.0, 10.0);
            for tick in 0..20 {
                if tick == 10 {
                    // The frozen turn of the body under the view, 165 degrees of it.
                    let yaw = 165f32.to_radians();
                    frame *= facing(yaw);
                    if fold {
                        watch.fold(yaw);
                    }
                }
                reported = reported.or(watch.sample(tick as f64 * DT, frame, 0.5, limit));
            }
            reported
        };
        assert!(window(false).is_some());
        assert_eq!(window(true), None);
    }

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
            if let Some(turn) = watch.sample(tick as f64 * DT, facing(heading), 0.5, limit) {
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
            assert_eq!(
                watch.sample(tick as f64 * DT, facing(heading), 0.5, limit),
                None
            );
        }
    }

    #[test]
    fn a_turn_across_the_half_turn_is_summed_not_wrapped() {
        let limit = 90f32.to_radians();
        let mut watch = SwingWatch::new();
        let mut reported = None;
        for (tick, degrees) in [170.0f32, -170.0, -130.0, -90.0, -60.0].iter().enumerate() {
            let frame = facing(degrees.to_radians());
            reported = reported.or(watch.sample(tick as f64 * DT, frame, 0.5, limit));
        }
        // Reported as it passes the limit: from 170 degrees to -90 is a turn of 100, not 260.
        let turn = reported.expect("a 100 degree swing").to_degrees();
        assert!((turn - 100.0).abs() < 0.01, "{turn}");
    }
}
