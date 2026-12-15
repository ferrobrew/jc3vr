//! The log of a debug panel that stays up without either side owning the controls.
//!
//! The panel hands the controls to editing (or back to gameplay) only once every input reads
//! neutral, and the bindings' own policy re-arms its chords on the same proof. A neutral that never
//! comes leaves the panel unusable and its close chord dead, which from the headset looks like a
//! hang. The log names what keeps the wait going, once the wait is longer than a routine release
//! and then at an interval, the same way the masked-hand log (`MaskLog`) does for
//! a masked hand.

use std::time::{Duration, Instant};

/// Why the panel's wait for neutral controls ended.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub(super) enum EndReason {
    /// The controls were observed neutral, so the wait stopped.
    Neutral,
    /// The panel was hidden while it waited.
    PanelHidden,
    /// The debug UI stopped publishing a capture update.
    Unavailable,
    /// Editing took the controls without an observed neutral sample.
    Editing,
    /// Gameplay took the controls without an observed neutral sample.
    Gameplay,
}

/// One tick of the panel's wait, when it has something to log or has ended.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub(super) enum Step {
    /// The wait is due to be logged, having lasted this long.
    Log(Duration),
    /// The wait ended, having lasted this long (at least [`LOG_DELAY`]), for `reason`.
    Ended { waited: Duration, reason: EndReason },
}

/// When a wait is due to be logged.
pub(super) struct CaptureWait {
    since: Option<Instant>,
    /// When the wait is next due to be logged, relative to `since`.
    next_log: Duration,
}

impl CaptureWait {
    pub(super) const fn new() -> Self {
        Self {
            since: None,
            next_log: LOG_DELAY,
        }
    }

    /// Fold in one tick. `end` is `Some` when the wait ended this tick for that reason, or `None`
    /// while it continues. Returns the wait's length when it is due to be logged, or when a wait
    /// that had run at least [`LOG_DELAY`] ends.
    pub(super) fn step(&mut self, end: Option<EndReason>, now: Instant) -> Option<Step> {
        if let Some(reason) = end {
            let waited = self
                .since
                .take()
                .map(|since| now.saturating_duration_since(since));
            self.next_log = LOG_DELAY;
            return waited
                .filter(|&waited| waited >= LOG_DELAY)
                .map(|waited| Step::Ended { waited, reason });
        }
        let since = *self.since.get_or_insert(now);
        let waited = now.saturating_duration_since(since);
        if waited < self.next_log {
            return None;
        }
        self.next_log = waited + LOG_INTERVAL;
        Some(Step::Log(waited))
    }
}

/// How long the panel waits before the wait is logged: past a release that takes a moment.
const LOG_DELAY: Duration = Duration::from_secs(2);
/// How often a wait that goes on is logged again.
const LOG_INTERVAL: Duration = Duration::from_secs(10);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn logs_a_long_wait_once_then_at_the_interval() {
        let start = Instant::now();
        let mut wait = CaptureWait::new();
        assert_eq!(wait.step(None, start), None);
        assert_eq!(wait.step(None, start + Duration::from_secs(1)), None);
        assert_eq!(
            wait.step(None, start + Duration::from_secs(2)),
            Some(Step::Log(Duration::from_secs(2)))
        );
        assert_eq!(wait.step(None, start + Duration::from_secs(5)), None);
        assert_eq!(
            wait.step(None, start + Duration::from_secs(12)),
            Some(Step::Log(Duration::from_secs(12)))
        );
    }

    #[test]
    fn an_ended_wait_reports_its_length_and_starts_over() {
        let start = Instant::now();
        let mut wait = CaptureWait::new();
        wait.step(None, start);
        assert_eq!(
            wait.step(Some(EndReason::Neutral), start + Duration::from_secs(3)),
            Some(Step::Ended {
                waited: Duration::from_secs(3),
                reason: EndReason::Neutral,
            })
        );
        // A second ended tick has no wait to report.
        assert_eq!(
            wait.step(Some(EndReason::PanelHidden), start + Duration::from_secs(5)),
            None
        );
        assert_eq!(wait.step(None, start + Duration::from_secs(4)), None);
        assert_eq!(
            wait.step(None, start + Duration::from_secs(6)),
            Some(Step::Log(Duration::from_secs(2)))
        );
    }

    #[test]
    fn a_short_ended_wait_is_not_logged() {
        let start = Instant::now();
        let mut wait = CaptureWait::new();
        wait.step(None, start);
        assert_eq!(
            wait.step(Some(EndReason::Neutral), start + Duration::from_secs(1)),
            None
        );
    }
}
