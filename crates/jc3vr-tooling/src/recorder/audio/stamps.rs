//! How old the loopback's packet timestamps are when the capture thread reads the packets.
//!
//! The audio is placed on the take's timeline by each packet's capture timestamp. A runtime that
//! stamps a packet with the time it handed it over, rather than the time its first frame was
//! captured, puts the audio late by the capture buffer's latency, and the age of each stamp (the
//! time since it, when the packet is read) shows it: a stamp as old as the capture's period is
//! honest, and one that is always nearly now is late by the buffer.

/// The packets read since the window was last taken.
#[derive(Debug, Default, Copy, Clone, PartialEq)]
pub(crate) struct StampWindow {
    /// The packets read with a usable timestamp.
    pub(crate) stamped: u32,
    /// The packets read with none, or with the runtime's timestamp-error flag.
    pub(crate) unstamped: u32,
    total_100ns: i128,
    least_100ns: i64,
    greatest_100ns: i64,
}

impl StampWindow {
    /// Count a packet read `age_100ns` after its timestamp.
    pub(crate) fn stamped(&mut self, age_100ns: i64) {
        if self.stamped == 0 {
            self.least_100ns = age_100ns;
            self.greatest_100ns = age_100ns;
        } else {
            self.least_100ns = self.least_100ns.min(age_100ns);
            self.greatest_100ns = self.greatest_100ns.max(age_100ns);
        }
        self.stamped = self.stamped.saturating_add(1);
        self.total_100ns += i128::from(age_100ns);
    }

    /// Count a packet without a usable timestamp.
    pub(crate) fn unstamped(&mut self) {
        self.unstamped = self.unstamped.saturating_add(1);
    }

    /// The mean, least, and greatest age of the stamped packets, `None` for a window of none.
    pub(crate) fn ages(&self) -> Option<StampAges> {
        if self.stamped == 0 {
            return None;
        }
        Some(StampAges {
            mean_ms: self.total_100ns as f64 / f64::from(self.stamped) / 1.0e4,
            least_ms: self.least_100ns as f64 / 1.0e4,
            greatest_ms: self.greatest_100ns as f64 / 1.0e4,
        })
    }
}

/// A window's packet timestamp ages, in milliseconds.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(crate) struct StampAges {
    /// The mean age; negative when the stamps lie ahead of the clock they are read against.
    pub(crate) mean_ms: f64,
    pub(crate) least_ms: f64,
    pub(crate) greatest_ms: f64,
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;

    #[test]
    fn a_window_reports_the_ages_it_saw() {
        let mut window = StampWindow::default();
        assert_eq!(window.ages(), None);
        for age_ms in [10.0, 40.0, 25.0] {
            window.stamped((age_ms * 1.0e4) as i64);
        }
        window.unstamped();
        let ages = window.ages().unwrap();
        assert_eq!((window.stamped, window.unstamped), (3, 1));
        assert!((ages.mean_ms - 25.0).abs() < 1e-9);
        assert_eq!((ages.least_ms, ages.greatest_ms), (10.0, 40.0));
    }

    #[test]
    fn stamps_ahead_of_the_clock_show_as_negative() {
        let mut window = StampWindow::default();
        window.stamped(-50_000);
        let ages = window.ages().unwrap();
        assert_eq!(ages.least_ms, -5.0);
        assert_eq!(ages.mean_ms, -5.0);
    }
}
