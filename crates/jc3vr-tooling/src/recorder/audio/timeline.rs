#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Placement {
    pub(crate) silence: u64,
    pub(crate) skip: u64,
}

#[derive(Debug)]
pub(crate) struct Timeline {
    written: u64,
    tolerance: u64,
    hold_back: u64,
    trust: u64,
}

impl Timeline {
    pub(crate) fn new(rate: u32) -> Self {
        let rate = u64::from(rate.max(1));
        Self {
            written: 0,
            tolerance: rate / 50,
            hold_back: rate / 5,
            trust: rate * 2,
        }
    }

    pub(crate) fn place(&mut self, start: Option<u64>, len: u64) -> Placement {
        let placement = match start {
            Some(start) if start.abs_diff(self.written) > self.trust => Placement::default(),
            Some(start) if start > self.written + self.tolerance => Placement {
                silence: start - self.written,
                skip: 0,
            },
            Some(start) if start + self.tolerance < self.written => Placement {
                silence: 0,
                skip: (self.written - start).min(len),
            },
            _ => Placement::default(),
        };
        self.written += placement.silence + (len - placement.skip);
        placement
    }

    pub(crate) fn written(&self) -> u64 {
        self.written
    }

    pub(crate) fn finish_to(&mut self, now: u64) -> u64 {
        let silence = now.saturating_sub(self.written);
        self.written += silence;
        silence
    }

    pub(crate) fn fill_to(&mut self, now: u64) -> u64 {
        let target = now.saturating_sub(self.hold_back);
        let silence = target.saturating_sub(self.written);
        self.written += silence;
        silence
    }
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;

    const RATE: u32 = 48_000;

    fn placement(silence: u64, skip: u64) -> Placement {
        Placement { silence, skip }
    }

    #[test]
    fn contiguous_packets_and_small_jitter_are_written_as_they_come() {
        let mut timeline = Timeline::new(RATE);
        assert_eq!(timeline.place(Some(0), 480), placement(0, 0));
        assert_eq!(timeline.place(Some(480 + 100), 480), placement(0, 0));
        assert_eq!(timeline.place(Some(960 - 300), 480), placement(0, 0));
        assert_eq!(timeline.place(None, 480), placement(0, 0));
    }

    #[test]
    fn a_gap_is_filled_with_silence_and_an_overlap_skipped() {
        let mut timeline = Timeline::new(RATE);
        timeline.place(Some(0), 480);
        assert_eq!(timeline.place(Some(24_480), 480), placement(24_000, 0));
        assert_eq!(timeline.fill_to(24_960 + 9_600 + 2_000), 2_000);
        assert_eq!(timeline.place(Some(24_960), 4_800), placement(0, 2_000));
        let mut timeline = Timeline::new(RATE);
        timeline.fill_to(48_000);
        assert_eq!(timeline.place(Some(10_000), 480), placement(0, 480));
    }

    #[test]
    fn the_fill_holds_back_from_the_present() {
        let mut timeline = Timeline::new(RATE);
        assert_eq!(timeline.fill_to(5_000), 0);
        assert_eq!(timeline.fill_to(48_000), 48_000 - 9_600);
        assert_eq!(timeline.fill_to(48_000), 0);
    }

    #[test]
    fn a_wild_timestamp_is_taken_as_contiguous() {
        let mut timeline = Timeline::new(RATE);
        timeline.place(Some(0), 480);
        assert_eq!(timeline.place(Some(10 * 48_000), 480), placement(0, 0));
        assert_eq!(timeline.place(Some(u64::MAX / 2), 480), placement(0, 0));
    }

    #[test]
    fn the_samples_written_track_the_wall_clock_through_idle_and_bursts() {
        let mut timeline = Timeline::new(RATE);
        let mut written = 0u64;
        let mut t = 0u64;
        while t < 10 * 48_000 {
            let playing = !(3 * 48_000..7 * 48_000).contains(&t);
            if playing && (t / 480) % 5 == 4 {
                for k in 0..5 {
                    let start = t - 4 * 480 + k * 480;
                    let p = timeline.place(Some(start), 480);
                    written += p.silence + 480 - p.skip;
                }
            } else if playing && t < 3 * 48_000 {
                let p = timeline.place(Some(t), 480);
                written += p.silence + 480 - p.skip;
            }
            written += timeline.fill_to(t + 480);
            t += 480;
        }
        assert!(
            written.abs_diff(t) <= 48_000 / 5 + 480,
            "{written} against {t}"
        );
    }
}
