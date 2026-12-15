//! What the runtime's frame pacing did over a window of frames, for the frame-loop health line.
//!
//! `xrWaitFrame` returns the display time the runtime predicts for the frame and the display's
//! period. How many periods that time advances from one frame to the next says how the runtime
//! paces the session: one period a frame is the display's rate, two is every other refresh (a
//! compositor that halves the rate of an application missing its deadline), and a mix is a
//! session that sometimes misses. Together with how long the wait itself blocked, that explains a
//! frame interval the frame breakdown only reports as time spent waiting.

use std::time::Duration;

use parking_lot::Mutex;

use crate::vr::is_running_published;

/// The pacing of the frames waited for since the last [`take`].
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct PacingWindow {
    /// The display period the runtime last reported, milliseconds.
    pub(crate) display_period_ms: f32,
    /// How many frames' predicted display time advanced by one period, by two, and by three or
    /// more from the frame before.
    pub(crate) periods_advanced: [u32; 3],
    /// The mean time `xrWaitFrame` blocked, milliseconds.
    pub(crate) wait_mean_ms: f32,
    /// The longest time `xrWaitFrame` blocked, milliseconds.
    pub(crate) wait_max_ms: f32,
}

/// Record one `xrWaitFrame`: how long it blocked, and the display time and period it predicted.
pub(crate) fn note_wait(waited: Duration, predicted_display_time_ns: i64, period_ns: i64) {
    let mut pacing = PACING.lock();
    if let Some(previous) = pacing.last_display_time_ns
        && let Some(periods) = periods_advanced(previous, predicted_display_time_ns, period_ns)
    {
        pacing.periods_advanced[(periods.min(3) - 1) as usize] += 1;
    }
    pacing.last_display_time_ns = Some(predicted_display_time_ns);
    pacing.period_ns = period_ns;
    pacing.waits += 1;
    pacing.waited += waited;
    pacing.longest = pacing.longest.max(waited);
}

/// The display's refresh period as the runtime last reported it, while a session runs. `None`
/// without a running session or before its first `xrWaitFrame`.
pub fn display_period() -> Option<Duration> {
    if !is_running_published() {
        return None;
    }
    let period_ns = PACING.lock().period_ns;
    u64::try_from(period_ns)
        .ok()
        .filter(|&period_ns| period_ns > 0)
        .map(Duration::from_nanos)
}

/// The window since the last call, which this ends.
pub(crate) fn take() -> PacingWindow {
    let mut pacing = PACING.lock();
    let window = PacingWindow {
        display_period_ms: pacing.period_ns as f32 / 1.0e6,
        periods_advanced: pacing.periods_advanced,
        wait_mean_ms: if pacing.waits == 0 {
            0.0
        } else {
            pacing.waited.as_secs_f32() * 1000.0 / pacing.waits as f32
        },
        wait_max_ms: pacing.longest.as_secs_f32() * 1000.0,
    };
    // The last display time stays, so the first frame of the next window counts its advance.
    *pacing = Pacing {
        last_display_time_ns: pacing.last_display_time_ns,
        period_ns: pacing.period_ns,
        ..Pacing::new()
    };
    window
}

/// How many display periods lie between two predicted display times, to the nearest whole one and
/// at least one, or `None` when the period is not positive or the time did not advance.
fn periods_advanced(previous_ns: i64, current_ns: i64, period_ns: i64) -> Option<u32> {
    let advanced = current_ns.checked_sub(previous_ns)?;
    if period_ns <= 0 || advanced <= 0 {
        return None;
    }
    let periods = (advanced + period_ns / 2) / period_ns;
    Some(u32::try_from(periods.max(1)).unwrap_or(u32::MAX))
}

struct Pacing {
    last_display_time_ns: Option<i64>,
    period_ns: i64,
    periods_advanced: [u32; 3],
    waits: u32,
    waited: Duration,
    longest: Duration,
}

impl Pacing {
    const fn new() -> Self {
        Self {
            last_display_time_ns: None,
            period_ns: 0,
            periods_advanced: [0; 3],
            waits: 0,
            waited: Duration::ZERO,
            longest: Duration::ZERO,
        }
    }
}

static PACING: Mutex<Pacing> = Mutex::new(Pacing::new());

#[cfg(test)]
mod tests {
    use test_case::test_case;

    use super::*;

    const PERIOD_NS: i64 = 13_888_889;

    #[test_case(PERIOD_NS, Some(1); "one period")]
    #[test_case(PERIOD_NS + 400_000, Some(1); "one period and some drift")]
    #[test_case(2 * PERIOD_NS - 300_000, Some(2); "nearly two periods")]
    #[test_case(5 * PERIOD_NS, Some(5); "five periods")]
    #[test_case(PERIOD_NS / 4, Some(1); "less than half a period still advanced")]
    #[test_case(0, None; "no advance")]
    #[test_case(-PERIOD_NS, None; "time went back")]
    fn the_advance_is_counted_in_whole_periods(advance_ns: i64, expected: Option<u32>) {
        assert_eq!(
            periods_advanced(1_000_000_000, 1_000_000_000 + advance_ns, PERIOD_NS),
            expected
        );
    }

    #[test]
    fn a_period_that_is_not_positive_counts_nothing() {
        assert_eq!(periods_advanced(0, PERIOD_NS, 0), None);
    }
}
