//! Easing the desktop mirror's present off when it blocks the frame.
//!
//! The mirror presents the game's swapchain once a frame on the frame tail's thread, before the
//! headset's submit. The present is unsynced, but under Wine and DXVK it has been seen to block for
//! 17 to 40 ms in stretches, which holds the submit behind it and takes the frame to two display
//! periods. What blocks it is not established; one cause that fits is a desktop that takes the
//! window's frames at a lower rate than the 75 Hz the mirror presents at, so that the swapchain's
//! queue fills and each excess present waits.
//!
//! After a present that takes more than the tuning's share of a display period, the mirror
//! presents only one frame in a few for a while. The window then updates at a lower rate for the
//! time, and the headset's frames are not held behind the present on the frames that skip it. A
//! slow present is logged with the window's state, at most once in the tuning's interval.
//!
//! The state is pure, with the time passed in, so that its behaviour is unit-tested.

use std::time::{Duration, Instant};

use crate::tuning::SlowPresentTuning;

/// What this frame does about the mirror's present.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub(crate) enum Gate {
    /// Present.
    Present,
    /// Present: the easing off has ended, after skipping `skipped` frames.
    Resume { skipped: u32 },
    /// Skip the present.
    Skip,
}

/// What the slow presents of a window of time came to, for the log.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(crate) struct SlowReport {
    /// The presents that took too long.
    pub(crate) slow: u32,
    /// All the presents since the last report.
    pub(crate) presents: u32,
    /// The frames skipped since the last report.
    pub(crate) skipped: u32,
    /// The longest present.
    pub(crate) worst: Duration,
    /// The mean time of the slow presents.
    pub(crate) mean_slow: Duration,
    /// The time the report covers.
    pub(crate) over: Duration,
    /// Whether the mirror is easing off now.
    pub(crate) eased: bool,
}

/// The mirror's present rate against how long its presents take.
#[derive(Debug)]
pub(crate) struct SlowPresents {
    /// Easing off runs until this time.
    eased_until: Option<Instant>,
    /// The frames since the last present while easing off.
    since_present: u32,
    /// The frames skipped since easing off began.
    skipped_while_eased: u32,
    window: Window,
    /// When the log line last went out, or when the first present was recorded.
    window_start: Option<Instant>,
    last_log: Option<Instant>,
}

#[derive(Debug, Default, Copy, Clone)]
struct Window {
    presents: u32,
    slow: u32,
    skipped: u32,
    worst: Duration,
    slow_total: Duration,
}

impl Window {
    const EMPTY: Self = Self {
        presents: 0,
        slow: 0,
        skipped: 0,
        worst: Duration::ZERO,
        slow_total: Duration::ZERO,
    };
}

impl Default for SlowPresents {
    fn default() -> Self {
        Self::new()
    }
}

impl SlowPresents {
    /// A mirror that has presented nothing yet.
    pub(crate) const fn new() -> Self {
        Self {
            eased_until: None,
            since_present: 0,
            skipped_while_eased: 0,
            window: Window::EMPTY,
            window_start: None,
            last_log: None,
        }
    }

    /// What this frame does about its present.
    pub(crate) fn gate(&mut self, now: Instant, tuning: &SlowPresentTuning) -> Gate {
        match self.eased_until {
            Some(until) if now < until => {
                self.since_present += 1;
                if self.since_present >= tuning.every_frames {
                    self.since_present = 0;
                    Gate::Present
                } else {
                    self.skipped_while_eased += 1;
                    self.window.skipped += 1;
                    Gate::Skip
                }
            }
            Some(_) => {
                self.eased_until = None;
                self.since_present = 0;
                Gate::Resume {
                    skipped: std::mem::take(&mut self.skipped_while_eased),
                }
            }
            None => Gate::Present,
        }
    }

    /// Record a present that took `took` on a display of `period`. Returns a report when a slow
    /// present has gone unreported for the tuning's interval, or is the first.
    pub(crate) fn record(
        &mut self,
        now: Instant,
        took: Duration,
        period: Duration,
        tuning: &SlowPresentTuning,
    ) -> Option<SlowReport> {
        let window_start = *self.window_start.get_or_insert(now);
        self.window.presents += 1;
        if took > period.mul_f32(tuning.threshold_periods) {
            self.window.slow += 1;
            self.window.worst = self.window.worst.max(took);
            self.window.slow_total += took;
            self.eased_until = Some(now + Duration::from_secs_f32(tuning.hold_s));
            self.since_present = 0;
        }
        let due = self.last_log.is_none_or(|last| {
            now.saturating_duration_since(last) >= Duration::from_secs_f32(tuning.log_interval_s)
        });
        if self.window.slow == 0 || !due {
            return None;
        }
        let window = std::mem::take(&mut self.window);
        self.window_start = Some(now);
        self.last_log = Some(now);
        Some(SlowReport {
            slow: window.slow,
            presents: window.presents,
            skipped: window.skipped,
            worst: window.worst,
            mean_slow: window.slow_total / window.slow,
            over: now.saturating_duration_since(window_start),
            eased: self.eased_until.is_some(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PERIOD: Duration = Duration::from_micros(13_333);

    fn tuning() -> SlowPresentTuning {
        SlowPresentTuning {
            threshold_periods: 1.0,
            hold_s: 5.0,
            every_frames: 2,
            log_interval_s: 5.0,
        }
    }

    fn ms(ms: u64) -> Duration {
        Duration::from_millis(ms)
    }

    #[test]
    fn fast_presents_are_never_skipped_or_reported() {
        let mut slow = SlowPresents::default();
        let start = Instant::now();
        for frame in 0..1_000 {
            let now = start + PERIOD * frame;
            assert_eq!(slow.gate(now, &tuning()), Gate::Present);
            assert_eq!(slow.record(now, ms(1), PERIOD, &tuning()), None);
        }
    }

    #[test]
    fn a_slow_present_reports_at_once_and_eases_the_mirror_off() {
        let mut slow = SlowPresents::default();
        let t = Instant::now();
        assert_eq!(slow.gate(t, &tuning()), Gate::Present);
        let report = slow.record(t, ms(30), PERIOD, &tuning()).unwrap();
        assert_eq!((report.slow, report.presents, report.worst), (1, 1, ms(30)));
        assert!(report.eased);
        // Easing off presents every other frame.
        let gates: Vec<Gate> = (1..=6)
            .map(|frame| slow.gate(t + PERIOD * frame, &tuning()))
            .collect();
        use Gate::*;
        assert_eq!(gates, [Skip, Present, Skip, Present, Skip, Present]);
    }

    #[test]
    fn the_mirror_resumes_when_the_hold_ends_and_says_how_many_it_skipped() {
        let mut slow = SlowPresents::default();
        let t = Instant::now();
        slow.record(t, ms(30), PERIOD, &tuning());
        for frame in 1..=3 {
            slow.gate(t + PERIOD * frame, &tuning());
        }
        // Two skipped (frames 1 and 3), one presented (frame 2).
        assert_eq!(
            slow.gate(t + ms(5_001), &tuning()),
            Gate::Resume { skipped: 2 }
        );
        assert_eq!(slow.gate(t + ms(5_015), &tuning()), Gate::Present);
    }

    #[test]
    fn a_slow_present_while_easing_off_renews_the_hold() {
        let mut slow = SlowPresents::default();
        let t = Instant::now();
        slow.record(t, ms(30), PERIOD, &tuning());
        slow.record(t + ms(4_000), ms(25), PERIOD, &tuning());
        assert_ne!(
            slow.gate(t + ms(5_500), &tuning()),
            Gate::Resume { skipped: 0 }
        );
        assert!(matches!(
            slow.gate(t + ms(9_100), &tuning()),
            Gate::Resume { .. }
        ));
    }

    #[test]
    fn reports_are_rate_limited_and_cover_what_came_between() {
        let mut slow = SlowPresents::default();
        let t = Instant::now();
        assert!(slow.record(t, ms(30), PERIOD, &tuning()).is_some());
        // Slow presents inside the interval gather without a line.
        assert_eq!(slow.record(t + ms(1_000), ms(20), PERIOD, &tuning()), None);
        assert_eq!(slow.record(t + ms(2_000), ms(40), PERIOD, &tuning()), None);
        assert_eq!(slow.record(t + ms(2_100), ms(1), PERIOD, &tuning()), None);
        let report = slow
            .record(t + ms(5_000), ms(24), PERIOD, &tuning())
            .unwrap();
        assert_eq!((report.slow, report.presents), (3, 4));
        assert_eq!(report.worst, ms(40));
        assert_eq!(report.mean_slow, ms(28));
        assert_eq!(report.over, ms(5_000));
    }

    #[test]
    fn a_window_of_fast_presents_reports_nothing_when_the_interval_ends() {
        let mut slow = SlowPresents::default();
        let t = Instant::now();
        slow.record(t, ms(30), PERIOD, &tuning());
        assert_eq!(slow.record(t + ms(6_000), ms(1), PERIOD, &tuning()), None);
    }
}
