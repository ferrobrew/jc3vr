//! Hitches: single frames far longer than the frames around them, and what the frame's long
//! stretches were.
//!
//! The ten-second breakdown averages a stall away and its slot maxima cannot be matched to a
//! frame, so a hitch is caught as it happens. Every scope that closes after at least
//! [`HitchTuning::min_scope_ms`] is kept in a short history with its thread, its end, and its
//! length ([`note_scope`], in `history`); the graphics card's frame markers ([`note_gpu_frame`])
//! and the waits on a lock another thread held ([`enter_critical_section`]) are kept beside it.
//! Each frame's tick compares its interval with the median of the last frames (`detector`), and a
//! frame at least [`HitchTuning::typical_ratio`] times as long is reported a few frames later,
//! once the card's timing for it has come back (`report`): the longest stretches it held, the
//! slots that took its time, the lock waits, and the card's view of it.
//!
//! The reports are rate limited ([`HitchTuning::burst`], [`HitchTuning::refill_s`]), so a loading
//! screen's string of long frames or a stalled game does not fill the log; the reports skipped are
//! counted in the next one.
//!
//! The tick also publishes a small breakdown of every frame ([`last_breakdown`], in `breakdown`),
//! which the session recording's sidecar writes beside the frame, so the stretch before the
//! tracking recording starts is covered frame by frame.
//!
//! Threading: [`note_scope`], [`note_gpu_frame`], and [`enter_critical_section`] may be used on any
//! thread, and take only the history's leaf lock. The frame tick runs on the game thread.

mod breakdown;
mod detector;
mod history;
mod report;
#[cfg(test)]
mod test_support;

use std::{cell::RefCell, sync::OnceLock};

pub(crate) use crate::frame_timing::hitch::history::note_scope;
pub use crate::frame_timing::hitch::{
    breakdown::{FrameBreakdown, last_breakdown},
    history::{enter_critical_section, note_gpu_frame, set_gpu_pending},
    report::{GpuSummary, Hitch, HitchSlot, LockWait, LongScope},
};
use crate::{
    frame_timing::{
        Cumulative,
        hitch::{
            detector::{Detector, Verdict},
            history::{HISTORY, History, set_min_scope_ns},
            report::{Found, slot_shares},
        },
        tuning::{FRAME_TIMING, HitchTuning},
    },
    published::Stamp,
};

/// Hand every hitch that comes due to `sink`, on the game thread, after it is logged. Only one
/// sink is held: the first registration wins and a later one is refused with a warning.
pub fn set_hitch_sink(sink: fn(&Hitch)) {
    if HITCH_SINK.set(sink).is_err() {
        tracing::warn!("frame timing: a hitch sink is already registered; the new one is ignored");
    }
}

/// Advance the hitch state by one game frame, on the game thread: publish the frame's breakdown,
/// decide whether it was a hitch, and report the hitches that have waited long enough.
///
/// `now` is the frame's start and `interval` the time since the previous one; `cumulative` is the
/// scope totals now, and `ticks` the sim ticks the finished frame ran.
pub(crate) fn on_frame(now: Stamp, interval: Option<u64>, ticks: u32, cumulative: Cumulative) {
    let tuning = FRAME_TIMING.get().hitch;
    set_min_scope_ns(tuning.min_scope_ns());
    let reports = STATE.with_borrow_mut(|state| {
        let (breakdown, reports) = {
            let history = HISTORY.lock();
            state.advance(
                Frame {
                    now,
                    interval,
                    ticks,
                },
                cumulative,
                &tuning,
                &history,
            )
        };
        breakdown::publish(breakdown);
        reports
    });
    for hitch in reports {
        tracing::info!(target: "perf", "frame hitch: {hitch}");
        if let Some(sink) = HITCH_SINK.get() {
            sink(&hitch);
        }
    }
}

/// One frame as the tick sees it.
#[derive(Clone, Copy)]
struct Frame {
    now: Stamp,
    interval: Option<u64>,
    ticks: u32,
}

/// The game thread's hitch state.
struct State {
    detector: Detector,
    previous: Option<Cumulative>,
    pending: Vec<Pending>,
}

impl State {
    const fn new() -> Self {
        Self {
            detector: Detector::new(),
            previous: None,
            pending: Vec::new(),
        }
    }

    /// Take one frame, returning its breakdown and the hitches that are due.
    fn advance(
        &mut self,
        frame: Frame,
        cumulative: Cumulative,
        tuning: &HitchTuning,
        history: &History,
    ) -> (Option<FrameBreakdown>, Vec<Hitch>) {
        let previous = self.previous.replace(cumulative);
        let current = self.previous.as_ref().expect("the totals were just stored");
        let breakdown = frame
            .interval
            .zip(previous.as_ref())
            .map(|(interval_ns, previous)| {
                FrameBreakdown::between(previous, current, interval_ns, frame.ticks)
            });

        if let (Some(interval_ns), Some(previous)) = (frame.interval, previous.as_ref())
            && let Verdict::Hitch { skipped } =
                self.detector
                    .observe(frame.now.as_nanos(), interval_ns, tuning)
        {
            self.pending.push(Pending {
                frames_left: tuning.report_delay_frames,
                found: Found {
                    interval_ns,
                    end_ns: frame.now.as_nanos(),
                    ticks: frame.ticks,
                    skipped,
                    margin_ns: self.detector.median_ns(),
                    slots: slot_shares(previous, current, tuning),
                },
            });
        }

        let mut due = Vec::new();
        self.pending.retain_mut(|pending| {
            if pending.frames_left == 0 {
                due.push(pending.found.report(tuning, history));
                return false;
            }
            pending.frames_left -= 1;
            true
        });
        (breakdown, due)
    }
}

/// A hitch found and waiting for the graphics card's timing.
struct Pending {
    frames_left: u32,
    found: Found,
}

static HITCH_SINK: OnceLock<fn(&Hitch)> = OnceLock::new();

thread_local! {
    /// The hitch state. Only the game thread ticks it.
    static STATE: RefCell<State> = const { RefCell::new(State::new()) };
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;
    use crate::frame_timing::{
        Slot, ThreadClass,
        hitch::{
            history::{GpuEntry, ScopeEntry, WaitEntry},
            test_support::{MS, cumulative, tuning},
        },
    };

    #[test]
    fn a_hitch_is_reported_after_the_delay_with_its_longest_stretches() {
        let mut state = State::new();
        let mut history = History::new();
        let tuning = tuning();
        let mut totals = cumulative();
        let mut now = 1_000 * MS;
        for _ in 0..20 {
            now += 13 * MS;
            let (_, due) = state.advance(
                Frame {
                    now: Stamp::from_nanos(now),
                    interval: Some(13 * MS),
                    ticks: 1,
                },
                totals.clone(),
                &tuning,
                &history,
            );
            assert!(due.is_empty());
        }

        // The hitch's frame ran 60 ms; its tail's submit and the game thread's render update both
        // closed inside it, with the submit's lock wait and a frame marker beside them.
        let frame_start = now;
        now += 60 * MS;
        let at = |ms: u64| frame_start + ms * MS;
        for (slot, class, thread_id, end_ms, len_ms) in [
            (Slot::Submit, ThreadClass::Tail, 11, 58, 56),
            (Slot::EngineUpdateRender, ThreadClass::Game, 22, 57, 52),
            (Slot::DrawTask, ThreadClass::Other, 33, 20, 6),
            (Slot::TailDrain, ThreadClass::Tail, 11, 8, 5),
            // Before the frame, so not listed.
            (Slot::Mirror, ThreadClass::Tail, 11, 0, 3),
        ] {
            history.scopes.push(ScopeEntry {
                slot,
                class,
                thread_id,
                end_ns: if end_ms == 0 {
                    frame_start - MS
                } else {
                    at(end_ms)
                },
                elapsed_ns: len_ms * MS,
            });
        }
        history.waits.push(WaitEntry {
            slot: Slot::SubmitContextLock,
            owner_thread_id: Some(22),
            end_ns: at(55),
            waited_ns: 50 * MS,
        });
        history.gpu.push(GpuEntry {
            issued_ns: at(5),
            period_ns: 58 * MS,
            in_flight: 3,
        });
        totals.slot_self_ns[Slot::Submit.index()] = 56 * MS;
        totals.slot_calls[Slot::Submit.index()] = 1;
        totals.slot_self_ns[Slot::DrawTask.index()] = 6 * MS;
        totals.slot_self_ns[Slot::DebugUi.index()] = MS / 2;

        let mut reported = Vec::new();
        for frames_after in 0..=tuning.report_delay_frames {
            let (breakdown, due) = state.advance(
                Frame {
                    now: Stamp::from_nanos(now),
                    interval: Some(if frames_after == 0 { 60 * MS } else { 13 * MS }),
                    ticks: 1,
                },
                totals.clone(),
                &tuning,
                &history,
            );
            assert!(breakdown.is_some());
            reported.extend(due);
            now += 13 * MS;
        }

        assert_eq!(reported.len(), 1, "{reported:?}");
        let hitch = &reported[0];
        assert_eq!(hitch.frame_ms, 60.0);
        assert_eq!(hitch.end_ns, frame_start + 60 * MS);
        assert_eq!(hitch.skipped, 0);
        // Longest first, capped at the listed count, and the scope from before the frame left out.
        let listed: Vec<_> = hitch.scopes.iter().map(|s| (s.slot, s.thread_id)).collect();
        assert_eq!(
            listed,
            [
                (Slot::Submit, 11),
                (Slot::EngineUpdateRender, 22),
                (Slot::DrawTask, 33),
            ]
        );
        // The submit began 2 ms into the frame (58 - 56).
        assert!(
            (hitch.scopes[0].start_ms - 2.0).abs() < 1e-3,
            "{:?}",
            hitch.scopes[0]
        );
        let slots: Vec<_> = hitch.slots.iter().map(|s| (s.slot, s.calls)).collect();
        assert_eq!(slots, [(Slot::Submit, 1), (Slot::DrawTask, 0)]);
        assert_eq!(hitch.waits.len(), 1);
        assert_eq!(hitch.waits[0].owner_thread_id, Some(22));
        let gpu = hitch.gpu.expect("the marker came back");
        assert_eq!(gpu.markers, 1);
        assert_eq!(gpu.period_max_ms, 58.0);
        assert_eq!(gpu.in_flight_max, 3);
    }
}
