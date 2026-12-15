//! The recording's notes that the tracking recorder takes on its own behalf: the settings in
//! effect, the frame-time breakdown, and the frames that hitched. Like every event, nothing is
//! built unless a recording or the lookback collects. The frame-time breakdown and the hitches
//! reach the recorder through the frame timing's sinks ([`register_frame_timing`]), so
//! `frame_timing` does not name the recorder.

use std::time::{Duration, Instant};

use jc3vr_core::{
    frame_timing,
    frame_timing::{Hitch, Report, Slot, ns_to_ms},
    published::Stamp,
};
use tracking_format::event::{Diagnostic, FrameTiming, Label, Settings, SlotTiming};

use crate::recorder::{events, events::EventKind};

/// Note the settings file's text, as a save writes it or a recording starts with it.
pub fn note_settings(toml: &str) {
    events::note_with(|| {
        EventKind::Settings(Box::new(Settings {
            toml: Label::Owned(toml.to_owned()),
        }))
    });
}

/// Hand every closed frame-timing window to [`note_frame_timing`], and every reported hitch to
/// [`note_hitch`]. Call once, before the first window closes.
pub fn register_frame_timing() {
    frame_timing::set_report_sink(note_frame_timing);
    frame_timing::set_hitch_sink(note_hitch);
}

/// Note a hitch as a `perf` diagnostic, with the report the log line carries as its detail and
/// stamped when the frame ended rather than when the report was built, so the recording's timeline
/// places it among the frames it stalled.
fn note_hitch(hitch: &Hitch) {
    let at = occurrence_instant(hitch.end_ns, Instant::now());
    events::note_with_at(
        || {
            EventKind::Diagnostic(Box::new(Diagnostic {
                source: Label::Borrowed("perf"),
                hand: None,
                what: Label::Borrowed("frame hitch"),
                detail: Some(Label::Owned(hitch.to_string())),
            }))
        },
        at,
    );
}

/// The instant the wall clock reading `end_ns` (nanoseconds since [`Stamp`]'s epoch) fell on,
/// measured against the current instant `now`.
fn occurrence_instant(end_ns: u64, now: Instant) -> Instant {
    let age_ns = Stamp::from_instant(now).as_nanos().saturating_sub(end_ns);
    now.checked_sub(Duration::from_nanos(age_ns)).unwrap_or(now)
}

/// Note a closed reporting window of the frame-time breakdown.
fn note_frame_timing(report: &Report) {
    events::note_with(|| {
        let totals = &report.totals;
        let slots = Slot::ALL
            .iter()
            .zip(&totals.slots)
            .filter(|(_, slot)| slot.calls > 0)
            .map(|(slot, totals_of)| SlotTiming {
                name: Label::Borrowed(slot.name()),
                self_ms: totals.per_frame_ms(totals_of.self_ns) as f32,
                max_ms: ns_to_ms(totals_of.max_ns) as f32,
                calls: u32::try_from(totals_of.calls).unwrap_or(u32::MAX),
            })
            .collect();
        EventKind::FrameTiming(Box::new(FrameTiming {
            window_s: report.window_s as f32,
            frames: u32::try_from(totals.frames).unwrap_or(u32::MAX),
            sim_ticks: u32::try_from(totals.sim_ticks).unwrap_or(u32::MAX),
            frame_ms: totals.mean_frame_ms() as f32,
            frame_max_ms: ns_to_ms(totals.frame_max_ns) as f32,
            slots,
        }))
    });
}

#[cfg(test)]
mod tests {
    use std::thread;

    use pretty_assertions::assert_eq;

    use super::*;

    #[test]
    fn a_hitch_occurrence_maps_back_to_the_instant_its_frame_ended() {
        // Establish the wall clock's epoch before taking the older occurrence instant.
        let _epoch = Stamp::now();
        thread::sleep(Duration::from_millis(20));
        let now = Instant::now();
        let occurred = now - Duration::from_millis(10);
        let end_ns = Stamp::from_instant(occurred).as_nanos();
        let at = occurrence_instant(end_ns, now);
        let error = at
            .saturating_duration_since(occurred)
            .max(occurred.saturating_duration_since(at));
        assert!(error <= Duration::from_millis(1), "{at:?} vs {occurred:?}");
        assert_eq!(now.saturating_duration_since(at), Duration::from_millis(10));
    }
}
