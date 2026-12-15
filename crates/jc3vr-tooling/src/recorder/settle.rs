//! When a take fixes its stream format.
//!
//! A take's frame size follows from the eye views' render size, and that size changes while a VR
//! session starts: a take started with the game sees its first eye views at the flatscreen size,
//! and the native-resolution driver resizes them to the headset's a moment later. Before a session
//! exists the driver has no target and reports itself settled at the flatscreen size, so its word
//! alone cannot tell a flatscreen take from one whose eyes are about to change. [`FormatGate`]
//! therefore fixes the format only once the eye size has held, with the driver settled, for the
//! recording tuning's `format_settle_s`. If that never happens (a size that keeps changing, or a
//! driver that never settles), it fixes the format at the tuning's `format_settle_timeout_s` at
//! whatever size the eyes have then, so a take always gets its video. A size change after the format
//! is fixed is fitted into the frame ([`crate::recorder::layout::StreamLayout::fit_eyes`]).
//!
//! The take's sidecar runs from the take's start whatever the gate does; the video starts when the
//! format is fixed, and `frame_map.jsonl` and `stream.json`'s `video_start_unix_ms` place it.

use std::time::{Duration, Instant};

use crate::recorder::layout::EyeSizes;

/// Whether a take's stream format may be fixed yet. The clock is passed in.
#[derive(Debug)]
pub(crate) struct FormatGate {
    hold: Duration,
    timeout: Duration,
    /// When the gate first saw the eyes.
    first: Option<Instant>,
    /// The eye sizes the gate is waiting on, and since when they have held with the driver settled.
    steady: Option<(EyeSizes, Instant)>,
}

/// What the gate decided about one frame.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub(crate) enum Settle {
    /// Keep waiting: the eyes have not held their size long enough with the driver settled.
    Waiting,
    /// Fix the format at this frame's size: it held with the driver settled. `waited` is the time
    /// since the gate first saw the eyes.
    Settled { waited: Duration },
    /// Fix the format at this frame's size although it has not settled, as the timeout passed.
    TimedOut { waited: Duration },
}

impl FormatGate {
    /// A gate that wants the eye sizes held for `hold` with the driver settled, and gives up
    /// waiting `timeout` after the first frame it sees.
    pub(crate) fn new(hold: Duration, timeout: Duration) -> Self {
        Self {
            hold,
            timeout,
            first: None,
            steady: None,
        }
    }

    /// Observe a frame at `now` whose eyes render at `sizes`, with the native-resolution driver
    /// `settled` or not. A change of size, or a frame with the driver unsettled, restarts the hold.
    pub(crate) fn observe(&mut self, now: Instant, sizes: EyeSizes, settled: bool) -> Settle {
        let first = *self.first.get_or_insert(now);
        self.steady = match self.steady {
            _ if !settled => None,
            Some((held, since)) if held == sizes => Some((held, since)),
            _ => Some((sizes, now)),
        };
        let waited = now.saturating_duration_since(first);
        let held = self
            .steady
            .is_some_and(|(_, since)| now.saturating_duration_since(since) >= self.hold);
        if held {
            Settle::Settled { waited }
        } else if waited >= self.timeout {
            Settle::TimedOut { waited }
        } else {
            Settle::Waiting
        }
    }
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;

    const FLATSCREEN: EyeSizes = [(1920, 1080); 2];
    const HEADSET: EyeSizes = [(3584, 3561); 2];

    fn gate() -> FormatGate {
        FormatGate::new(Duration::from_secs(1), Duration::from_secs(10))
    }

    fn ms(ms: u64) -> Duration {
        Duration::from_millis(ms)
    }

    #[test]
    fn a_size_that_holds_with_the_driver_settled_fixes_the_format() {
        let start = Instant::now();
        let mut gate = gate();
        assert_eq!(gate.observe(start, HEADSET, true), Settle::Waiting);
        assert_eq!(
            gate.observe(start + ms(999), HEADSET, true),
            Settle::Waiting
        );
        assert_eq!(
            gate.observe(start + ms(1000), HEADSET, true),
            Settle::Settled { waited: ms(1000) }
        );
    }

    /// The take this gate exists for: the first eye views at the flatscreen size with the driver
    /// settled, the session's resize requested a millisecond later, serviced in two steps, and the
    /// headset's size from then on.
    #[test]
    fn a_session_starting_after_the_first_frame_fixes_the_headsets_size() {
        let start = Instant::now();
        let mut gate = gate();
        assert_eq!(gate.observe(start, FLATSCREEN, true), Settle::Waiting);
        for t in (1..424).step_by(13) {
            assert_eq!(
                gate.observe(start + ms(t), FLATSCREEN, false),
                Settle::Waiting
            );
        }
        for t in (424..532).step_by(13) {
            assert_eq!(gate.observe(start + ms(t), HEADSET, false), Settle::Waiting);
        }
        assert_eq!(
            gate.observe(start + ms(532), HEADSET, true),
            Settle::Waiting
        );
        assert_eq!(
            gate.observe(start + ms(1531), HEADSET, true),
            Settle::Waiting
        );
        assert_eq!(
            gate.observe(start + ms(1532), HEADSET, true),
            Settle::Settled { waited: ms(1532) }
        );
    }

    #[test]
    fn a_size_change_restarts_the_hold() {
        let start = Instant::now();
        let mut gate = gate();
        gate.observe(start, FLATSCREEN, true);
        assert_eq!(
            gate.observe(start + ms(900), HEADSET, true),
            Settle::Waiting
        );
        assert_eq!(
            gate.observe(start + ms(1000), HEADSET, true),
            Settle::Waiting
        );
        assert_eq!(
            gate.observe(start + ms(1900), HEADSET, true),
            Settle::Settled { waited: ms(1900) }
        );
    }

    #[test]
    fn one_eye_changing_restarts_the_hold() {
        let start = Instant::now();
        let mut gate = gate();
        gate.observe(start, HEADSET, true);
        let mixed = [HEADSET[0], FLATSCREEN[1]];
        assert_eq!(gate.observe(start + ms(500), mixed, true), Settle::Waiting);
        assert_eq!(gate.observe(start + ms(1000), mixed, true), Settle::Waiting);
        assert_eq!(
            gate.observe(start + ms(1500), mixed, true),
            Settle::Settled { waited: ms(1500) }
        );
    }

    /// A resize that lands a frame after the driver reports settled must not be fixed at the size
    /// before it: the hold counts only from the driver settling.
    #[test]
    fn the_hold_counts_from_the_driver_settling() {
        let start = Instant::now();
        let mut gate = gate();
        gate.observe(start, FLATSCREEN, false);
        assert_eq!(
            gate.observe(start + ms(5000), FLATSCREEN, true),
            Settle::Waiting
        );
        assert_eq!(
            gate.observe(start + ms(5013), HEADSET, true),
            Settle::Waiting
        );
        assert_eq!(
            gate.observe(start + ms(6013), HEADSET, true),
            Settle::Settled { waited: ms(6013) }
        );
    }

    #[test]
    fn a_driver_that_never_settles_times_out_at_the_current_size() {
        let start = Instant::now();
        let mut gate = gate();
        gate.observe(start, FLATSCREEN, false);
        assert_eq!(
            gate.observe(start + ms(9999), HEADSET, false),
            Settle::Waiting
        );
        assert_eq!(
            gate.observe(start + ms(10_000), HEADSET, false),
            Settle::TimedOut { waited: ms(10_000) }
        );
    }

    #[test]
    fn a_size_that_never_holds_times_out() {
        let start = Instant::now();
        let mut gate = gate();
        for i in 0..20u64 {
            let sizes = if i % 2 == 0 { FLATSCREEN } else { HEADSET };
            assert_eq!(
                gate.observe(start + ms(i * 500), sizes, true),
                Settle::Waiting
            );
        }
        assert_eq!(
            gate.observe(start + ms(10_000), FLATSCREEN, true),
            Settle::TimedOut { waited: ms(10_000) }
        );
    }

    #[test]
    fn a_zero_hold_settles_on_the_first_settled_frame() {
        let start = Instant::now();
        let mut gate = FormatGate::new(Duration::ZERO, Duration::from_secs(10));
        assert_eq!(gate.observe(start, FLATSCREEN, false), Settle::Waiting);
        assert_eq!(
            gate.observe(start + ms(13), FLATSCREEN, true),
            Settle::Settled { waited: ms(13) }
        );
    }

    #[test]
    fn a_clock_going_backwards_does_not_settle_early() {
        let start = Instant::now() + ms(1000);
        let mut gate = gate();
        gate.observe(start, HEADSET, true);
        assert_eq!(
            gate.observe(start - ms(500), HEADSET, true),
            Settle::Waiting
        );
        assert_eq!(
            gate.observe(start + ms(1000), HEADSET, true),
            Settle::Settled { waited: ms(1000) }
        );
    }
}
