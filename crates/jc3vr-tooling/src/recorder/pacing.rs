//! Keeping the recorded stream at a constant rate in real time.
//!
//! The video times its frames by their count at the stream's rate, while the game renders at
//! whatever rate it manages. The recorder therefore decides per rendered frame how many stream
//! frames are due: none when the game renders faster than the stream's rate (the frame is not
//! captured at all, which also spares its readback), one usually, and more after a slow frame, the
//! extra ones repeating the previous image. The stream then stays as long as the take really was,
//! which keeps the host's audio, recorded against the same clock, in step with it.
//!
//! A take that follows the display paces on the display's own clock ([`DisplayPacer`]): the
//! runtime's predicted display time for each frame advances by whole display periods, one for a
//! frame on time and more for each period the game missed, and the stream owes one frame for each.
//! Pacing on the wall clock ([`Pacer`]) instead counts stream frames against the performance
//! counter, which drifts against the display by tens of parts per million, so the phase of the
//! game's frames walks across a stream-frame boundary every few hundred seconds, and while it is
//! near the boundary the capture's jitter repeats one image and skips the next. The wall clock
//! paces a take that does not follow the display, and the frames of a take with no display time.
//!
//! A frame the writer's queue cannot take is not lost from the count: [`Backlog`] owes its stream
//! frames to the next frame that is queued, as repeats. Only a backlog beyond a second's worth is
//! given up, since a host that has fallen that far behind cannot catch up by being sent more.

use std::time::Duration;

/// How many stream frames each rendered frame owes, by the display's predicted time.
#[derive(Debug, Default)]
pub(crate) struct DisplayPacer {
    /// The predicted display time of the last frame that was due a stream frame.
    previous_ns: Option<i64>,
}

impl DisplayPacer {
    pub fn new() -> Self {
        Self::default()
    }

    /// The stream frames due for a frame predicted to display at `display_ns`, on a display of
    /// `period_ns`: the whole periods the time advanced from the last frame that was due one, and
    /// the first frame is due one. A frame that did not advance by half a period (or went back)
    /// is due none and is not counted, so a later frame measures from the one before it.
    ///
    /// Each frame rounds its own advance, so there is no phase to walk: the runtime keeps the
    /// display times on the display's own grid, and a frame is a repeat only when the game
    /// missed a period.
    pub fn due(&mut self, display_ns: i64, period_ns: i64) -> u32 {
        let due = match self.previous_ns {
            None => 1,
            Some(previous) => whole_periods(display_ns.saturating_sub(previous), period_ns),
        };
        if due > 0 {
            self.previous_ns = Some(display_ns);
        }
        due
    }

    /// Forget the last frame, so that the next one is due one frame: for a frame that was paced
    /// another way, which the advance since the last display time would count twice.
    pub fn restart(&mut self) {
        self.previous_ns = None;
    }
}

/// How many `period_ns` fit in `advanced_ns`, to the nearest whole one: none for an advance that
/// is not positive or a period that is not.
pub(crate) fn whole_periods(advanced_ns: i64, period_ns: i64) -> u32 {
    if advanced_ns <= 0 || period_ns <= 0 {
        return 0;
    }
    u32::try_from((advanced_ns + period_ns / 2) / period_ns).unwrap_or(u32::MAX)
}

/// Why stream frames repeat the image before them, counted by cause.
#[derive(Debug, Default, Copy, Clone, PartialEq, Eq)]
pub(crate) struct Repeats {
    /// After a rendered frame that took two stream periods or more: the game missed a period.
    pub slow_frame: u32,
    /// While the readback ring had no image to give: the take's first frames, or a frame whose
    /// readback was not ready.
    pub readback: u32,
    /// Owed by frames the writer's queue could not take.
    pub backlog: u32,
    /// By the wall clock's count at a frame that was not slow, which is the clock's phase against
    /// the game's frames, not a missed period. A take paced on the display has none.
    pub clock: u32,
}

#[cfg(all(test, feature = "static-ffmpeg"))]
impl Repeats {
    /// `count` repeats of no particular cause, for the writer's tests.
    pub(crate) fn of(count: u32) -> Self {
        Self {
            slow_frame: count,
            ..Self::default()
        }
    }
}

/// A cause of a repeat, for the counters.
#[cfg(feature = "static-ffmpeg")]
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub(crate) enum RepeatCause {
    SlowFrame,
    Readback,
    Backlog,
    Clock,
}

impl Repeats {
    /// The counts by cause, in the order the writer sends them.
    #[cfg(feature = "static-ffmpeg")]
    pub fn by_cause(&self) -> [(RepeatCause, u32); 4] {
        [
            (RepeatCause::SlowFrame, self.slow_frame),
            (RepeatCause::Readback, self.readback),
            (RepeatCause::Backlog, self.backlog),
            (RepeatCause::Clock, self.clock),
        ]
    }

    /// The counts as a clause for the log: how many repeats followed a slow frame, waited for the
    /// readback, were owed by the queue, and came from the wall clock's phase.
    pub fn describe(&self) -> String {
        format!(
            "{} after a slow frame, {} for the readback, {} owed by the queue, {} by the clock's \
             phase",
            self.slow_frame, self.readback, self.backlog, self.clock
        )
    }

    /// How many stream frames repeat the image before them.
    pub fn total(&self) -> u32 {
        self.slow_frame
            .saturating_add(self.readback)
            .saturating_add(self.backlog)
            .saturating_add(self.clock)
    }

    /// The repeats of a frame that is due `due` stream frames and carries `fresh` images (one or
    /// none), by cause. `slow` says the frame came two stream periods or more after the one before
    /// it; without it, the frames beyond the first are the wall clock's.
    pub fn of_frame(due: u32, fresh: u32, slow: bool) -> Self {
        let repeats = due.saturating_sub(fresh);
        // The frame's own stream frame repeats when no image came, whatever else is due.
        let readback = u32::from(fresh == 0 && repeats > 0);
        let rest = repeats - readback;
        if slow {
            Self {
                slow_frame: rest,
                readback,
                ..Self::default()
            }
        } else {
            Self {
                clock: rest,
                readback,
                ..Self::default()
            }
        }
    }
}

/// How many stream frames each rendered frame owes, by the wall clock.
#[derive(Debug)]
pub(crate) struct Pacer {
    rate: u32,
    /// The stream frames accounted for so far.
    emitted: u64,
}

impl Pacer {
    /// A pacer at `rate` frames a second, clamped to at least one.
    pub fn new(rate: u32) -> Self {
        Self {
            rate: rate.max(1),
            emitted: 0,
        }
    }

    /// The stream frames due at `elapsed` since the stream's first frame. The first call is due one
    /// frame; afterwards, a frame falls due half a frame interval before each multiple of the
    /// interval passed since the previous call.
    ///
    /// The half interval puts the boundaries between the stream's frames midway between the
    /// rendered frames of a game at the stream's own rate, the rate a take that follows the display
    /// runs at. With the boundaries on the frames themselves, a frame a little early would owe none
    /// and the next two, so the video would skip one image and repeat another.
    pub fn due(&mut self, elapsed: Duration) -> u32 {
        const SECOND_NS: u128 = 1_000_000_000;
        let target =
            ((elapsed.as_nanos() * u128::from(self.rate) + SECOND_NS / 2) / SECOND_NS) as u64 + 1;
        let due = target.saturating_sub(self.emitted);
        self.emitted = self.emitted.max(target);
        u32::try_from(due).unwrap_or(u32::MAX)
    }
}

/// The stream frames that frames the writer could not queue still owe.
#[derive(Debug)]
pub(crate) struct Backlog {
    owed: u32,
    limit: u32,
}

impl Backlog {
    /// A backlog that gives up beyond `limit` owed frames.
    pub fn new(limit: u32) -> Self {
        Self { owed: 0, limit }
    }

    /// Take the owed frames, to send as repeats with a frame that is about to be queued.
    pub fn take(&mut self) -> u32 {
        std::mem::take(&mut self.owed)
    }

    /// Owe `frames` more stream frames, from a frame the writer could not queue. Returns how many
    /// were given up because the backlog is at its limit.
    pub(crate) fn owe(&mut self, frames: u32) -> u32 {
        let total = self.owed.saturating_add(frames);
        self.owed = total.min(self.limit);
        total - self.owed
    }
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;

    fn ms(ms: u64) -> Duration {
        Duration::from_millis(ms)
    }

    #[test]
    fn the_first_frame_is_due_at_once() {
        assert_eq!(Pacer::new(30).due(ms(0)), 1);
    }

    #[test]
    fn a_faster_game_skips_frames_and_a_slower_one_repeats_them() {
        let mut pacer = Pacer::new(30);
        // 60 fps against a 30 fps stream: every other frame is due.
        let fast: Vec<u32> = (0..6).map(|i| pacer.due(ms(i * 1000 / 60 + 1))).collect();
        assert_eq!(fast, [1, 1, 0, 1, 0, 1]);
        // A hitch from 84 ms to 301 ms owes the six frames that fell due in it.
        assert_eq!(pacer.due(ms(301)), 6);
    }

    #[test]
    fn the_stream_keeps_real_time_at_an_uneven_render_rate() {
        let mut pacer = Pacer::new(30);
        let mut total = 0u64;
        let mut t = 0u64;
        // About 41 fps with jitter, for ten seconds.
        for i in 0..410u64 {
            total += u64::from(pacer.due(Duration::from_micros(t)));
            t += 24_390 + (i % 7) * 100 - 300;
        }
        let elapsed_s = t as f64 / 1e6;
        assert!(
            (total as f64 - elapsed_s * 30.0).abs() <= 2.0,
            "{total} frames over {elapsed_s} s"
        );
    }

    #[test]
    fn a_game_at_the_streams_rate_owes_one_frame_each_despite_jitter() {
        let mut pacer = Pacer::new(75);
        let period_ns = 1_000_000_000 / 75;
        // Up to 2 ms early or late, against the first frame's own timing.
        let jitter_ns = |k: i64| ((k * 7) % 9 - 4) * 500_000;
        let dues: Vec<u32> = (0..750i64)
            .map(|k| {
                let elapsed_ns = k * period_ns + jitter_ns(k) - jitter_ns(0);
                pacer.due(Duration::from_nanos(elapsed_ns as u64))
            })
            .collect();
        assert!(dues.iter().all(|&due| due == 1), "{dues:?}");
    }

    #[test]
    fn time_going_backwards_owes_nothing() {
        let mut pacer = Pacer::new(30);
        assert_eq!(pacer.due(ms(1000)), 31);
        assert_eq!(pacer.due(ms(500)), 0);
        assert_eq!(pacer.due(ms(1034)), 1);
    }

    const DISPLAY_PERIOD_NS: i64 = 13_333_333;

    #[test]
    fn a_frame_on_each_display_period_owes_one_whatever_the_clocks_do() {
        let mut pacer = DisplayPacer::new();
        // Display times a whole period apart, with the runtime's jitter, for ten minutes at 75 Hz
        // against a display whose real period is 40 parts per million longer than reported.
        let real_period = DISPLAY_PERIOD_NS as f64 * (1.0 + 40e-6);
        let jitter_ns = |k: i64| ((k * 7) % 9 - 4) * 100_000;
        let dues: Vec<u32> = (0..45_000i64)
            .map(|k| {
                pacer.due(
                    (k as f64 * real_period) as i64 + jitter_ns(k),
                    DISPLAY_PERIOD_NS,
                )
            })
            .collect();
        assert!(dues.iter().all(|&due| due == 1));
    }

    #[test]
    fn a_missed_period_owes_a_repeat_and_a_stall_owes_its_length() {
        let mut pacer = DisplayPacer::new();
        let at = |periods: i64| 5_000_000_000 + periods * DISPLAY_PERIOD_NS;
        assert_eq!(pacer.due(at(0), DISPLAY_PERIOD_NS), 1);
        assert_eq!(pacer.due(at(1), DISPLAY_PERIOD_NS), 1);
        assert_eq!(pacer.due(at(3), DISPLAY_PERIOD_NS), 2);
        // A stall of 11 periods, about 150 ms.
        assert_eq!(pacer.due(at(14), DISPLAY_PERIOD_NS), 11);
        assert_eq!(pacer.due(at(15), DISPLAY_PERIOD_NS), 1);
    }

    #[test]
    fn a_frame_that_did_not_advance_owes_none_and_the_next_measures_past_it() {
        let mut pacer = DisplayPacer::new();
        let at = |periods: f64| 5_000_000_000 + (periods * DISPLAY_PERIOD_NS as f64) as i64;
        assert_eq!(pacer.due(at(0.0), DISPLAY_PERIOD_NS), 1);
        assert_eq!(pacer.due(at(0.0), DISPLAY_PERIOD_NS), 0);
        assert_eq!(pacer.due(at(-1.0), DISPLAY_PERIOD_NS), 0);
        assert_eq!(pacer.due(at(0.3), DISPLAY_PERIOD_NS), 0);
        // 1.3 periods from the last frame that was due one.
        assert_eq!(pacer.due(at(1.3), DISPLAY_PERIOD_NS), 1);
    }

    #[test]
    fn a_restart_owes_the_next_frame_one() {
        let mut pacer = DisplayPacer::new();
        assert_eq!(pacer.due(1_000_000_000, DISPLAY_PERIOD_NS), 1);
        pacer.restart();
        assert_eq!(pacer.due(9_000_000_000, DISPLAY_PERIOD_NS), 1);
    }

    #[test]
    fn a_period_that_is_not_positive_owes_nothing() {
        assert_eq!(whole_periods(DISPLAY_PERIOD_NS, 0), 0);
        assert_eq!(whole_periods(DISPLAY_PERIOD_NS, -1), 0);
    }

    #[test]
    fn repeats_are_split_by_cause() {
        let repeats = |due, fresh, slow| Repeats::of_frame(due, fresh, slow);
        // A frame on time with its image repeats nothing.
        assert_eq!(repeats(1, 1, false), Repeats::default());
        // A slow frame repeats the periods it missed.
        assert_eq!(
            repeats(4, 1, true),
            Repeats {
                slow_frame: 3,
                ..Repeats::default()
            }
        );
        // No image yet: the frame's own stream frame repeats for the readback.
        assert_eq!(
            repeats(1, 0, false),
            Repeats {
                readback: 1,
                ..Repeats::default()
            }
        );
        assert_eq!(
            repeats(3, 0, true),
            Repeats {
                readback: 1,
                slow_frame: 2,
                ..Repeats::default()
            }
        );
        // The wall clock's second frame at a game frame that was not slow.
        assert_eq!(
            repeats(2, 1, false),
            Repeats {
                clock: 1,
                ..Repeats::default()
            }
        );
        assert_eq!(repeats(2, 1, false).total(), 1);
        assert_eq!(
            repeats(2, 1, false).describe(),
            "0 after a slow frame, 0 for the readback, 0 owed by the queue, 1 by the clock's phase"
        );
        // A frame that owes nothing repeats nothing.
        assert_eq!(repeats(0, 0, false), Repeats::default());
    }

    #[test]
    fn the_backlog_owes_frames_up_to_its_limit() {
        let mut backlog = Backlog::new(30);
        assert_eq!(backlog.owe(2), 0);
        assert_eq!(backlog.owe(20), 0);
        assert_eq!(backlog.owe(10), 2);
        assert_eq!(backlog.take(), 30);
        assert_eq!(backlog.take(), 0);
    }
}
