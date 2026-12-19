//! The diagnostic notes: the recording's [`Diagnostic`] events, for a refusal or another moment a
//! playtest needs explained and for a sample of a continuous stream.
//!
//! What belongs where follows how often a thing happens. A moment, a change, or a refusal is
//! [`report`]ed: one line in the session log and one event carrying the same text. A sample of
//! something that runs every frame or every tick is [`record`]ed: the event alone, since the log
//! would carry it by the thousand and the recording is the place to read a stream. A stream whose
//! start the log should still name is a [`Stream`]: the first sample after a quiet spell is
//! reported, the rest recorded.
//!
//! Nothing is built unless a recording or the lookback collects, bar what a log line needs.

use std::time::Duration;

use jc3vr_core::published::{Stamp, Window};
use jc3vr_input::frame::Hand;
use parking_lot::Mutex;
use tracking_format::event::{Diagnostic, Label};

use crate::{
    recorder::{
        events::{self, EventKind},
        format::hand_to_file,
    },
    tuning::RECORDER_TUNING,
};

/// Report a refusal or another diagnostic moment from `source`: one line in the session log and,
/// while a recording or the lookback collects, one diagnostic event carrying the same text.
pub fn report(
    source: &'static str,
    hand: Option<Hand>,
    what: &'static str,
    detail: impl FnOnce() -> Option<String>,
) {
    let detail = detail();
    match &detail {
        Some(detail) => tracing::info!(
            target: "controllers",
            hand = hand.map(Hand::label),
            "{source}: {what}: {detail}"
        ),
        None => tracing::info!(
            target: "controllers",
            hand = hand.map(Hand::label),
            "{source}: {what}"
        ),
    }
    note(source, hand, what, detail);
}

/// Record a sample of a continuous stream from `source`: one diagnostic event while a recording or
/// the lookback collects, and no line in the session log. `detail` is built only while one does.
pub fn record(
    source: &'static str,
    hand: Option<Hand>,
    what: &'static str,
    detail: impl FnOnce() -> Option<String>,
) {
    if events::collecting() {
        note(source, hand, what, detail());
    }
}

/// A stream of diagnostic samples that runs every frame or tick while its condition holds, such as
/// a reel's pitch limit or a swing the view turns through. Each sample is recorded; the first one
/// after the stream has been quiet for the tuning's `recorder.stream_quiet_s` is reported as well,
/// so the session log names when the stream began and the recording holds the rest.
pub struct Stream {
    last: Mutex<Option<Stamp>>,
}

impl Stream {
    pub const fn new() -> Self {
        Self {
            last: Mutex::new(None),
        }
    }

    /// Take a sample of the stream: reported when it begins a run, recorded otherwise.
    pub fn sample(
        &self,
        source: &'static str,
        hand: Option<Hand>,
        what: &'static str,
        detail: impl FnOnce() -> Option<String>,
    ) {
        let quiet = Window::new(Duration::from_secs_f32(
            RECORDER_TUNING.get().recorder.stream_quiet_s,
        ));
        if begins_run(&mut self.last.lock(), Stamp::now(), quiet) {
            report(source, hand, what, detail);
        } else {
            record(source, hand, what, detail);
        }
    }
}

impl Default for Stream {
    fn default() -> Self {
        Self::new()
    }
}

/// Whether a sample at `now` begins a run, given the stamp of the stream's previous sample, which
/// this replaces with `now`: the first sample, or one more than `quiet` after the one before.
fn begins_run(last: &mut Option<Stamp>, now: Stamp, quiet: Window) -> bool {
    let begins = !quiet.holds(*last, now);
    *last = Some(now);
    begins
}

fn note(source: &'static str, hand: Option<Hand>, what: &'static str, detail: Option<String>) {
    events::note_with(|| {
        EventKind::Diagnostic(Box::new(Diagnostic {
            source: Label::Borrowed(source),
            hand: hand.map(hand_to_file),
            what: Label::Borrowed(what),
            detail: detail.map(Label::Owned),
        }))
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    const QUIET: Window = Window::from_millis(500);

    fn at(ms: u64) -> Stamp {
        Stamp::from_nanos(ms * 1_000_000)
    }

    #[test]
    fn a_run_begins_at_its_first_sample_and_after_a_quiet_spell() {
        let mut last = None;
        assert!(begins_run(&mut last, at(1000), QUIET));
        for ms in [1040, 1080, 1120, 1500] {
            assert!(!begins_run(&mut last, at(ms), QUIET), "{ms}");
        }
        // A sample exactly the window after the one before still continues the run.
        assert!(!begins_run(&mut last, at(2000), QUIET));
        assert!(begins_run(&mut last, at(2501), QUIET));
        assert!(!begins_run(&mut last, at(2541), QUIET));
    }

    #[test]
    fn the_quiet_spell_is_measured_from_the_last_sample_not_the_first() {
        let mut last = None;
        let mut begins = 0;
        for tick in 0..100 {
            begins += u32::from(begins_run(&mut last, at(tick * 400), QUIET));
        }
        assert_eq!(begins, 1);
        assert_eq!(QUIET.duration(), Duration::from_millis(500));
    }
}
