//! What the video writer keeps up while a take runs, so that a crash loses little of it: when to
//! flush the frame map and when to log the take's counts, and the line that reports them.
//!
//! The writer's counts and its encode times are otherwise reported when the take stops, and a
//! take that ends in a crash never stops. The pure parts live here, apart from the thread that
//! owns the files.

use std::time::{Duration, Instant};

/// How often something is due, from the clock the caller reads.
pub(super) struct Cadence {
    every: Duration,
    last: Instant,
}

impl Cadence {
    /// A cadence that first falls due `every` after `now`.
    pub(super) fn new(every: Duration, now: Instant) -> Self {
        Self { every, last: now }
    }

    /// Whether `now` is `every` or more after the last time this was due, restarting the wait when
    /// it is.
    pub(super) fn due(&mut self, now: Instant) -> bool {
        if now.saturating_duration_since(self.last) < self.every {
            return false;
        }
        self.last = now;
        true
    }
}

/// The time the encoder took over the frames written since the line before.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct EncodeWindow {
    frames: u32,
    total: Duration,
    longest: Duration,
}

impl EncodeWindow {
    /// Count a stream frame that took `took` to encode.
    pub(super) fn add(&mut self, took: Duration) {
        self.frames = self.frames.saturating_add(1);
        self.total = self.total.saturating_add(took);
        self.longest = self.longest.max(took);
    }

    /// The window so far, leaving an empty one.
    pub(super) fn take(&mut self) -> Self {
        std::mem::take(self)
    }

    fn mean_ms(&self) -> f64 {
        if self.frames == 0 {
            return 0.0;
        }
        self.total.as_secs_f64() * 1000.0 / f64::from(self.frames)
    }
}

/// The writer's counts at one moment.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Counts {
    pub(super) written: u32,
    pub(super) repeated: u32,
    pub(super) captured: u32,
    pub(super) dropped: u32,
    pub(super) given_up: u32,
    pub(super) queued: u32,
}

/// The log line for a take `elapsed` into its writer, with the encode times of the `window` since
/// the line before.
pub(super) fn describe(counts: &Counts, window: &EncodeWindow, elapsed: Duration) -> String {
    format!(
        "recorder: {:.0} s in, the encoder has written {} stream frames ({} repeated) from {} \
         captured; {} dropped, {} given up, {} queued; the last {} took {:.1} ms to encode on \
         average and {:.1} ms at most",
        elapsed.as_secs_f64(),
        counts.written,
        counts.repeated,
        counts.captured,
        counts.dropped,
        counts.given_up,
        counts.queued,
        window.frames,
        window.mean_ms(),
        window.longest.as_secs_f64() * 1000.0,
    )
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;

    #[test]
    fn a_cadence_falls_due_once_per_interval() {
        let start = Instant::now();
        let mut cadence = Cadence::new(Duration::from_secs(1), start);
        assert!(!cadence.due(start));
        assert!(!cadence.due(start + Duration::from_millis(999)));
        assert!(cadence.due(start + Duration::from_secs(1)));
        // The wait restarts from the time it fell due, not from the start.
        assert!(!cadence.due(start + Duration::from_millis(1_500)));
        assert!(cadence.due(start + Duration::from_millis(2_100)));
    }

    #[test]
    fn the_window_averages_and_resets() {
        let mut window = EncodeWindow::default();
        window.add(Duration::from_millis(4));
        window.add(Duration::from_millis(10));
        window.add(Duration::from_millis(1));
        let taken = window.take();
        assert_eq!(taken.frames, 3);
        assert!((taken.mean_ms() - 5.0).abs() < 1e-9);
        assert_eq!(taken.longest, Duration::from_millis(10));
        assert_eq!(window, EncodeWindow::default());
        assert_eq!(window.mean_ms(), 0.0);
    }

    #[test]
    fn the_line_carries_every_count_and_the_encode_times() {
        let mut window = EncodeWindow::default();
        window.add(Duration::from_millis(6));
        window.add(Duration::from_millis(10));
        let line = describe(
            &Counts {
                written: 2250,
                repeated: 3,
                captured: 2247,
                dropped: 1,
                given_up: 0,
                queued: 2,
            },
            &window,
            Duration::from_secs(30),
        );
        assert_eq!(
            line,
            "recorder: 30 s in, the encoder has written 2250 stream frames (3 repeated) from 2247 \
             captured; 1 dropped, 0 given up, 2 queued; the last 2 took 8.0 ms to encode on \
             average and 10.0 ms at most"
        );
    }
}
