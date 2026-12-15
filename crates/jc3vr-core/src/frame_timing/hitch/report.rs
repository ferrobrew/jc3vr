//! A hitch's report: what the frame's history held, and the line it is written as.

use std::fmt;

use crate::frame_timing::{
    Cumulative, Slot, ThreadClass,
    hitch::history::{GpuEntry, History, gpu_pending},
    tuning::HitchTuning,
};

/// A frame reported as a hitch.
#[derive(Clone, Debug, PartialEq)]
pub struct Hitch {
    /// The frame's interval, milliseconds.
    pub frame_ms: f32,
    /// When the frame's interval ended, nanoseconds since [`Stamp`](crate::published::Stamp)'s
    /// epoch. The report is built a few frames later; this is when the hitch itself ended.
    pub end_ns: u64,
    /// The sim ticks the frame ran.
    pub ticks: u32,
    /// The hitches since the last report that went unreported for the rate limit.
    pub skipped: u32,
    /// The longest stretches that closed during the frame, longest first.
    pub scopes: Vec<LongScope>,
    /// The slots that took the most of the frame, as their self time, largest first.
    pub slots: Vec<HitchSlot>,
    /// The longest waits on a lock another thread held, longest first.
    pub waits: Vec<LockWait>,
    /// What the graphics card's frame markers said, when any came back.
    pub gpu: Option<GpuSummary>,
}

/// One stretch of the frame that ran long.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LongScope {
    pub slot: Slot,
    pub class: ThreadClass,
    /// The Windows thread that ran it.
    pub thread_id: u32,
    /// When it began, in milliseconds after the hitch's frame began; negative when it began
    /// before the frame.
    pub start_ms: f32,
    /// Its whole length, the scopes inside it included.
    pub len_ms: f32,
}

/// One slot's share of a hitch's frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HitchSlot {
    pub slot: Slot,
    /// Its self time over the frame, milliseconds.
    pub self_ms: f32,
    /// How many of its scopes closed.
    pub calls: u32,
}

/// A wait on a lock that another thread held when the wait began.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LockWait {
    /// The slot the wait was timed as.
    pub slot: Slot,
    /// The Windows thread that held the lock when the wait began, when it was known. A wait seen
    /// through `TryEnterCriticalSection` cannot read the owner safely, so it leaves this unset.
    pub owner_thread_id: Option<u32>,
    pub waited_ms: f32,
}

/// The graphics card's frame markers that came back for a hitch's frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GpuSummary {
    /// How many markers were issued during the frame and have come back.
    pub markers: u32,
    /// The longest time on the card between a marker and the one before it, milliseconds.
    pub period_max_ms: f32,
    /// The most frames the card had not finished when a marker was issued.
    pub in_flight_max: u32,
    /// How many markers had not come back when the hitch was reported.
    pub pending: u32,
}

impl fmt::Display for Hitch {
    /// The one-line report: the frame, then the longest stretches as
    /// `name[<thread class>:<thread>]=<length ms>@<start ms>` with the start taken from the frame's
    /// beginning, the slots as `name=<self ms>/<calls>`, the lock waits, and the card's markers.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "frame_ms={:.2} ticks={} skipped={} | longest:",
            self.frame_ms, self.ticks, self.skipped
        )?;
        for scope in &self.scopes {
            write!(
                f,
                " {}[{}:{}]={:.2}@{:+.2}",
                scope.slot.name(),
                scope.class.name(),
                scope.thread_id,
                scope.len_ms,
                scope.start_ms,
            )?;
        }
        write!(f, " | slots:")?;
        for share in &self.slots {
            write!(
                f,
                " {}={:.2}/{}",
                share.slot.name(),
                share.self_ms,
                share.calls
            )?;
        }
        write!(f, " | lock waits:")?;
        for wait in &self.waits {
            write!(f, " {}={:.2} ", wait.slot.name(), wait.waited_ms)?;
            match wait.owner_thread_id {
                Some(owner) => write!(f, "held by {owner}")?,
                None => write!(f, "held by another thread")?,
            }
        }
        match &self.gpu {
            Some(gpu) => write!(
                f,
                " | gpu: markers={} period_max_ms={:.2} in_flight_max={} pending={}",
                gpu.markers, gpu.period_max_ms, gpu.in_flight_max, gpu.pending,
            ),
            None => write!(f, " | gpu: no markers"),
        }
    }
}

/// What the tick knew when it found a hitch, which waits for the graphics card's timing before it
/// becomes a [`Hitch`].
pub(super) struct Found {
    pub(super) interval_ns: u64,
    pub(super) end_ns: u64,
    pub(super) ticks: u32,
    pub(super) skipped: u32,
    /// The typical frame's length, which the frame markers' window is widened by on each side:
    /// the marker of the frame before the hitch's interval can be the one that came back late.
    pub(super) margin_ns: u64,
    pub(super) slots: Vec<HitchSlot>,
}

impl Found {
    /// The report of the frame, from what the history holds of it now.
    pub(super) fn report(&self, tuning: &HitchTuning, history: &History) -> Hitch {
        let start_ns = self.end_ns.saturating_sub(self.interval_ns);
        let in_frame = |end_ns: u64| (start_ns..=self.end_ns).contains(&end_ns);

        let mut scopes: Vec<LongScope> = history
            .scopes
            .iter()
            .filter(|entry| in_frame(entry.end_ns))
            .map(|entry| LongScope {
                slot: entry.slot,
                class: entry.class,
                thread_id: entry.thread_id,
                start_ms: signed_ms(entry.end_ns.saturating_sub(entry.elapsed_ns), start_ns),
                len_ms: ns_to_ms(entry.elapsed_ns),
            })
            .collect();
        scopes.sort_by(|a, b| b.len_ms.total_cmp(&a.len_ms));
        scopes.truncate(tuning.listed);

        let mut waits: Vec<LockWait> = history
            .waits
            .iter()
            .filter(|entry| in_frame(entry.end_ns))
            .map(|entry| LockWait {
                slot: entry.slot,
                owner_thread_id: entry.owner_thread_id,
                waited_ms: ns_to_ms(entry.waited_ns),
            })
            .collect();
        waits.sort_by(|a, b| b.waited_ms.total_cmp(&a.waited_ms));
        waits.truncate(tuning.listed);

        let marker_window =
            start_ns.saturating_sub(self.margin_ns)..=self.end_ns.saturating_add(self.margin_ns);
        let markers: Vec<&GpuEntry> = history
            .gpu
            .iter()
            .filter(|entry| marker_window.contains(&entry.issued_ns))
            .collect();
        let gpu = (!markers.is_empty()).then(|| GpuSummary {
            markers: u32::try_from(markers.len()).unwrap_or(u32::MAX),
            period_max_ms: markers
                .iter()
                .map(|entry| ns_to_ms(entry.period_ns))
                .fold(0.0, f32::max),
            in_flight_max: markers
                .iter()
                .map(|entry| entry.in_flight)
                .max()
                .unwrap_or(0),
            pending: gpu_pending(),
        });

        Hitch {
            frame_ms: ns_to_ms(self.interval_ns),
            end_ns: self.end_ns,
            ticks: self.ticks,
            skipped: self.skipped,
            scopes,
            slots: self.slots.clone(),
            waits,
            gpu,
        }
    }
}

/// The slots whose self time over the frame reached the tuning's minimum, largest first and at
/// most the listed count.
pub(super) fn slot_shares(
    previous: &Cumulative,
    current: &Cumulative,
    tuning: &HitchTuning,
) -> Vec<HitchSlot> {
    let min_ns = tuning.min_slot_ns();
    let mut shares: Vec<(Slot, u64)> = Slot::ALL
        .iter()
        .map(|&slot| (slot, current.slot_since(previous, slot)))
        .filter(|&(_, ns)| ns > 0 && ns >= min_ns)
        .collect();
    shares.sort_by_key(|&(_, ns)| std::cmp::Reverse(ns));
    shares.truncate(tuning.listed);
    shares
        .into_iter()
        .map(|(slot, ns)| HitchSlot {
            slot,
            self_ms: ns_to_ms(ns),
            calls: u32::try_from(current.calls_since(previous, slot)).unwrap_or(u32::MAX),
        })
        .collect()
}

fn ns_to_ms(ns: u64) -> f32 {
    (ns as f64 / 1e6) as f32
}

/// `at_ns` less `origin_ns`, in milliseconds, negative when it is earlier.
fn signed_ms(at_ns: u64, origin_ns: u64) -> f32 {
    if at_ns >= origin_ns {
        ns_to_ms(at_ns - origin_ns)
    } else {
        -ns_to_ms(origin_ns - at_ns)
    }
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;

    #[test]
    fn the_report_reads_as_one_line() {
        let hitch = Hitch {
            frame_ms: 62.5,
            end_ns: 125_000_000,
            ticks: 1,
            skipped: 2,
            scopes: vec![LongScope {
                slot: Slot::Submit,
                class: ThreadClass::Tail,
                thread_id: 11,
                start_ms: -1.5,
                len_ms: 55.25,
            }],
            slots: vec![HitchSlot {
                slot: Slot::Submit,
                self_ms: 50.0,
                calls: 1,
            }],
            waits: vec![LockWait {
                slot: Slot::SubmitContextLock,
                owner_thread_id: Some(22),
                waited_ms: 48.0,
            }],
            gpu: None,
        };
        assert_eq!(
            hitch.to_string(),
            "frame_ms=62.50 ticks=1 skipped=2 | longest: submit[tail:11]=55.25@-1.50 \
             | slots: submit=50.00/1 | lock waits: submit_context_lock=48.00 held by 22 \
             | gpu: no markers"
        );
    }

    #[test]
    fn an_unattributed_lock_wait_reads_as_another_thread() {
        let hitch = Hitch {
            frame_ms: 62.5,
            end_ns: 125_000_000,
            ticks: 1,
            skipped: 0,
            scopes: Vec::new(),
            slots: Vec::new(),
            waits: vec![LockWait {
                slot: Slot::SubmitContextLock,
                owner_thread_id: None,
                waited_ms: 48.0,
            }],
            gpu: None,
        };
        assert!(hitch.to_string().ends_with(
            "| lock waits: submit_context_lock=48.00 held by another thread | gpu: no markers"
        ));
    }
}
