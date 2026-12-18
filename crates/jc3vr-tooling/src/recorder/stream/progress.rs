//! What the video writer keeps up while a take runs, so that a crash loses little of it: when to
//! flush the frame map and when to log the take's counts, and the line that reports them.
//!
//! The writer's counts and its encode times are otherwise reported when the take stops, and a
//! take that ends in a crash never stops. The pure parts live here, apart from the thread that
//! owns the files.

use std::time::{Duration, Instant};

use crate::recorder::{audio::StampAges, pacing::Repeats};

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
    /// The repeats by cause.
    pub(super) causes: Repeats,
    /// The rendered frames no stream frame fell due at.
    pub(super) skipped: u32,
    pub(super) captured: u32,
    pub(super) dropped: u32,
    pub(super) given_up: u32,
    pub(super) queued: u32,
}

/// How far the audio has come against the video, and how old the audio's timestamps were when
/// read, over the window since the line before.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct AudioReport {
    /// The audio written to the encoder, seconds of its timeline.
    pub(super) audio_s: f64,
    /// The video written, seconds at the stream's rate.
    pub(super) video_s: f64,
    /// The ages of the packet timestamps read in the window, with how many were read and how many
    /// carried none.
    pub(super) stamps: Option<StampAges>,
    pub(super) stamped: u32,
    pub(super) unstamped: u32,
}

/// The log line for a take `elapsed` into its writer, with the encode times of the `window` since
/// the line before and the audio's state when the take has audio.
pub(super) fn describe(
    counts: &Counts,
    window: &EncodeWindow,
    elapsed: Duration,
    audio: Option<&AudioReport>,
) -> String {
    format!(
        "recorder: {:.0} s in, the encoder has written {} stream frames ({} repeated: {}) from {} \
         captured, with {} rendered frames not captured; {} dropped, {} given up, {} queued; the \
         last {} took {:.1} ms to encode on average and {:.1} ms at most{}",
        elapsed.as_secs_f64(),
        counts.written,
        counts.repeated,
        counts.causes.describe(),
        counts.captured,
        counts.skipped,
        counts.dropped,
        counts.given_up,
        counts.queued,
        window.frames,
        window.mean_ms(),
        window.longest.as_secs_f64() * 1000.0,
        audio.map_or_else(String::new, describe_audio),
    )
}

/// The audio's clause of the counts line: its length against the video's, and the timestamps'
/// ages.
fn describe_audio(audio: &AudioReport) -> String {
    let stamps = match audio.stamps {
        Some(ages) => format!(
            ", its {} packet timestamps {:.0} ms old on average ({:.0} to {:.0} ms){}",
            audio.stamped,
            ages.mean_ms,
            ages.least_ms,
            ages.greatest_ms,
            if audio.unstamped > 0 {
                format!(" and {} packets without one", audio.unstamped)
            } else {
                String::new()
            }
        ),
        None => ", no audio packets read".to_owned(),
    };
    format!(
        "; audio {:.2} s against video {:.2} s ({:+.0} ms){stamps}",
        audio.audio_s,
        audio.video_s,
        (audio.audio_s - audio.video_s) * 1000.0,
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
        let counts = Counts {
            written: 2250,
            repeated: 3,
            causes: Repeats {
                slow_frame: 1,
                readback: 2,
                ..Repeats::default()
            },
            skipped: 4,
            captured: 2247,
            dropped: 1,
            given_up: 0,
            queued: 2,
        };
        let line = describe(&counts, &window, Duration::from_secs(30), None);
        assert_eq!(
            line,
            "recorder: 30 s in, the encoder has written 2250 stream frames (3 repeated: 1 after a \
             slow frame, 2 for the readback, 0 owed by the queue, 0 by the clock's phase) from \
             2247 captured, with 4 rendered frames not captured; 1 dropped, 0 given up, 2 queued; \
             the last 2 took 8.0 ms to encode on average and 10.0 ms at most"
        );
    }

    #[test]
    fn the_audio_clause_gives_its_length_against_the_videos_and_its_stamps() {
        let audio = AudioReport {
            audio_s: 29.8,
            video_s: 30.0,
            stamps: Some(StampAges {
                mean_ms: 12.3,
                least_ms: 2.0,
                greatest_ms: 45.0,
            }),
            stamped: 2990,
            unstamped: 0,
        };
        assert_eq!(
            describe_audio(&audio),
            "; audio 29.80 s against video 30.00 s (-200 ms), its 2990 packet timestamps 12 ms old \
             on average (2 to 45 ms)"
        );
        let silent = AudioReport {
            stamps: None,
            ..audio
        };
        assert_eq!(
            describe_audio(&silent),
            "; audio 29.80 s against video 30.00 s (-200 ms), no audio packets read"
        );
        let unstamped = AudioReport {
            unstamped: 3,
            ..audio
        };
        assert!(describe_audio(&unstamped).ends_with("and 3 packets without one"));
    }
}
