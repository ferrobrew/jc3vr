//! A timeline of the frame breakdown's scopes, recorded only while a consumer arms it: every scope
//! and interval that closes, with the thread it ran on and its start and length on the wall clock
//! ([`Stamp`]). The benchmark arms it for a run that asks for a timeline, so a frame's critical
//! path can be read across the game thread, the draw task, the frame tail, and the workers on one
//! clock, which the per-slot totals cannot say.
//!
//! A closing scope pays one relaxed load while the timeline is disarmed. Armed, it takes a leaf
//! lock to append its event; a frame closes about a hundred scopes, so the lock is uncontended in
//! practice. Past the capacity the arming caller chose, events are counted and dropped.
//!
//! Threading: any thread may close a scope; [`start`] and [`stop`] are called by the consumer.

use std::{
    cell::Cell,
    sync::atomic::{AtomicBool, AtomicU64, Ordering},
    time::Instant,
};

use parking_lot::Mutex;
use windows::Win32::System::Threading::GetCurrentThreadId;

use crate::{
    frame_timing::{Slot, ThreadClass},
    published::Stamp,
};

/// One closed scope or interval.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TraceEvent {
    pub slot: Slot,
    /// The Windows thread ID of the thread it ran on.
    pub thread_id: u32,
    /// The thread's class when the scope closed.
    pub class: ThreadClass,
    pub start: Stamp,
    /// Its whole length, the scopes nested in it included.
    pub elapsed_ns: u64,
}

/// The events a timeline gathered, and how many it dropped past its capacity.
#[derive(Debug, Default)]
pub struct Trace {
    pub events: Vec<TraceEvent>,
    pub dropped: u64,
}

/// Start recording, discarding anything an earlier recording left, keeping at most `capacity`
/// events.
pub fn start(capacity: usize) {
    let mut events = EVENTS.lock();
    events.clear();
    events.reserve(capacity);
    CAPACITY.store(capacity as u64, Ordering::Relaxed);
    DROPPED.store(0, Ordering::Relaxed);
    ARMED.store(true, Ordering::Relaxed);
}

/// Stop recording and take what was recorded. A scope closing on another thread while this runs
/// may land in the next recording's discarded events, never in a later one's.
pub fn stop() -> Trace {
    ARMED.store(false, Ordering::Relaxed);
    Trace {
        events: std::mem::take(&mut *EVENTS.lock()),
        dropped: DROPPED.swap(0, Ordering::Relaxed),
    }
}

/// File a closed region of `slot` that began at `start` and lasted `elapsed_ns`, while armed.
#[inline]
pub(crate) fn note(slot: Slot, start: Instant, elapsed_ns: u64, class: ThreadClass) {
    if ARMED.load(Ordering::Relaxed) {
        note_armed(slot, start, elapsed_ns, class);
    }
}

static ARMED: AtomicBool = AtomicBool::new(false);
static EVENTS: Mutex<Vec<TraceEvent>> = Mutex::new(Vec::new());
static CAPACITY: AtomicU64 = AtomicU64::new(0);
static DROPPED: AtomicU64 = AtomicU64::new(0);

thread_local! {
    /// The calling thread's ID, read once per thread.
    static THREAD_ID: Cell<Option<u32>> = const { Cell::new(None) };
}

#[inline(never)]
fn note_armed(slot: Slot, start: Instant, elapsed_ns: u64, class: ThreadClass) {
    let thread_id = THREAD_ID.with(|id| match id.get() {
        Some(tid) => tid,
        None => {
            // SAFETY: takes no arguments and reads the calling thread's own ID.
            let tid = unsafe { GetCurrentThreadId() };
            id.set(Some(tid));
            tid
        }
    });
    let event = TraceEvent {
        slot,
        thread_id,
        class,
        start: Stamp::from_instant(start),
        elapsed_ns,
    };
    let mut events = EVENTS.lock();
    if (events.len() as u64) < CAPACITY.load(Ordering::Relaxed) {
        events.push(event);
    } else {
        DROPPED.fetch_add(1, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::frame_timing::scope;

    #[test]
    fn an_armed_timeline_files_each_closed_scope_with_its_thread_and_start() {
        // The only test that uses this slot, so its events here are this test's own.
        let before = Stamp::now();
        let thread_id = std::thread::spawn(|| {
            start(1_000);
            {
                let _scope = scope(Slot::Mirror);
                std::thread::sleep(Duration::from_millis(2));
            }
            // SAFETY: takes no arguments and reads the calling thread's own ID.
            unsafe { GetCurrentThreadId() }
        })
        .join()
        .unwrap();
        let trace = stop();
        let event = trace
            .events
            .iter()
            .find(|event| event.slot == Slot::Mirror && event.thread_id == thread_id)
            .expect("the scope was filed");
        assert!(event.elapsed_ns >= 2_000_000, "{}", event.elapsed_ns);
        assert!(event.start >= before);
        assert_eq!(event.class, ThreadClass::Other);
        // Disarmed, a closing scope files nothing.
        drop(scope(Slot::Mirror));
        assert!(stop().events.is_empty());
    }
}
