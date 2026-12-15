//! Which frames are hitches: a frame long against the median of the last frames, rate limited.

use crate::frame_timing::tuning::HitchTuning;

/// What the detector made of a frame.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Verdict {
    /// Not a hitch.
    Normal,
    /// A hitch to report, after `skipped` that the rate limit swallowed.
    Hitch { skipped: u32 },
    /// A hitch the rate limit swallowed.
    Skipped,
}

/// Decides which frames are hitches from their intervals alone.
pub(super) struct Detector {
    recent: [u64; MEDIAN_FRAMES],
    filled: usize,
    next: usize,
    tokens: Option<f32>,
    last_ns: Option<u64>,
    skipped: u32,
}

impl Detector {
    pub(super) const fn new() -> Self {
        Self {
            recent: [0; MEDIAN_FRAMES],
            filled: 0,
            next: 0,
            tokens: None,
            last_ns: None,
            skipped: 0,
        }
    }

    /// Judge the frame that began at `now_ns` after an interval of `interval_ns`.
    pub(super) fn observe(
        &mut self,
        now_ns: u64,
        interval_ns: u64,
        tuning: &HitchTuning,
    ) -> Verdict {
        let interval_ms = interval_ns as f32 / 1e6;
        let is_hitch = interval_ms >= tuning.min_frame_ms
            && (interval_ms >= tuning.always_frame_ms
                || self.filled < MIN_TYPICAL_SAMPLES
                || interval_ms >= tuning.typical_ratio * self.median_ms());
        self.recent[self.next] = interval_ns;
        self.next = (self.next + 1) % MEDIAN_FRAMES;
        self.filled = (self.filled + 1).min(MEDIAN_FRAMES);

        let burst = tuning.burst as f32;
        let tokens = self.tokens.get_or_insert(burst);
        if let Some(last) = self.last_ns.replace(now_ns) {
            let elapsed_s = now_ns.saturating_sub(last) as f32 / 1e9;
            *tokens = (*tokens + elapsed_s / tuning.refill_s).min(burst);
        }
        if !is_hitch {
            return Verdict::Normal;
        }
        if *tokens >= 1.0 {
            *tokens -= 1.0;
            Verdict::Hitch {
                skipped: std::mem::take(&mut self.skipped),
            }
        } else {
            self.skipped = self.skipped.saturating_add(1);
            Verdict::Skipped
        }
    }

    /// The median of the intervals seen, nanoseconds, or zero before any.
    pub(super) fn median_ns(&self) -> u64 {
        if self.filled == 0 {
            return 0;
        }
        let mut sorted = [0u64; MEDIAN_FRAMES];
        let seen = &mut sorted[..self.filled];
        seen.copy_from_slice(&self.recent[..self.filled]);
        *seen.select_nth_unstable(self.filled / 2).1
    }

    /// The median of the intervals seen, milliseconds, or zero before any.
    fn median_ms(&self) -> f32 {
        self.median_ns() as f32 / 1e6
    }
}

/// How many frames' intervals the typical frame is the median of.
const MEDIAN_FRAMES: usize = 64;

/// How many intervals must have been seen before the typical frame is trusted. Until then any
/// frame past the shortest hitch counts, so the first frames of a boot are reported.
const MIN_TYPICAL_SAMPLES: usize = 8;

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;
    use crate::frame_timing::hitch::test_support::{MS, tuning};

    /// Feed `intervals` (milliseconds) at their own cadence, returning the verdicts.
    fn run(detector: &mut Detector, start_ns: u64, intervals: &[u64]) -> Vec<Verdict> {
        let mut now = start_ns;
        intervals
            .iter()
            .map(|&ms| {
                now += ms * MS;
                detector.observe(now, ms * MS, &tuning())
            })
            .collect()
    }

    #[test]
    fn a_long_frame_among_steady_ones_is_a_hitch() {
        let mut detector = Detector::new();
        let mut intervals = vec![13; 20];
        intervals.push(60);
        let verdicts = run(&mut detector, 0, &intervals);
        assert!(verdicts[..20].iter().all(|v| *v == Verdict::Normal));
        assert_eq!(verdicts[20], Verdict::Hitch { skipped: 0 });
    }

    #[test]
    fn a_frame_under_the_shortest_hitch_is_never_one() {
        let mut detector = Detector::new();
        let mut intervals = vec![5; 20];
        intervals.push(25);
        let verdicts = run(&mut detector, 0, &intervals);
        assert_eq!(verdicts[20], Verdict::Normal);
    }

    #[test]
    fn a_steady_slow_stretch_is_not_a_string_of_hitches() {
        let mut detector = Detector::new();
        let verdicts = run(&mut detector, 0, &[40; 40]);
        // The first frames have no typical frame to compare with, so they count; the rate limit
        // keeps the reports to the burst, and once the median is known none is a hitch.
        let reported = verdicts
            .iter()
            .filter(|v| matches!(v, Verdict::Hitch { .. }))
            .count();
        assert_eq!(reported, 2);
        assert!(
            verdicts[MIN_TYPICAL_SAMPLES..]
                .iter()
                .all(|v| *v == Verdict::Normal),
            "{verdicts:?}"
        );
    }

    #[test]
    fn a_stall_in_a_slow_stretch_is_a_hitch_against_that_stretch() {
        let mut detector = Detector::new();
        // Long enough that the burst the first frames used has refilled.
        let mut intervals = vec![40; 60];
        intervals.extend([70, 100]);
        let verdicts = run(&mut detector, 100 * 1_000 * MS, &intervals);
        // 70 ms is under twice the 40 ms typical frame; 100 ms is over.
        assert_eq!(verdicts[60], Verdict::Normal);
        // The report counts the six first frames the burst did not cover.
        assert_eq!(verdicts[61], Verdict::Hitch { skipped: 6 });
    }

    #[test]
    fn a_very_long_frame_is_a_hitch_whatever_came_before() {
        let mut detector = Detector::new();
        let mut intervals = vec![200; 20];
        intervals.push(200);
        let verdicts = run(&mut detector, 0, &intervals);
        assert!(matches!(verdicts[20], Verdict::Hitch { .. }));
    }

    #[test]
    fn the_rate_limit_counts_what_it_skips_and_refills_with_time() {
        let mut detector = Detector::new();
        let mut now = 0;
        let steady = |detector: &mut Detector, now: &mut u64| {
            for _ in 0..20 {
                *now += 13 * MS;
                detector.observe(*now, 13 * MS, &tuning());
            }
        };
        steady(&mut detector, &mut now);
        let hitch = |detector: &mut Detector, now: &mut u64| {
            *now += 60 * MS;
            detector.observe(*now, 60 * MS, &tuning())
        };
        // A burst of two, then the third and fourth are skipped.
        assert_eq!(
            hitch(&mut detector, &mut now),
            Verdict::Hitch { skipped: 0 }
        );
        assert_eq!(
            hitch(&mut detector, &mut now),
            Verdict::Hitch { skipped: 0 }
        );
        assert_eq!(hitch(&mut detector, &mut now), Verdict::Skipped);
        assert_eq!(hitch(&mut detector, &mut now), Verdict::Skipped);
        // Two seconds of steady frames refill one report, which carries the count.
        for _ in 0..160 {
            now += 13 * MS;
            detector.observe(now, 13 * MS, &tuning());
        }
        assert_eq!(
            hitch(&mut detector, &mut now),
            Verdict::Hitch { skipped: 2 }
        );
    }
}
