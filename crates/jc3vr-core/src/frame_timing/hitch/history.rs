//! The history a hitch report is built from: the scopes that ran long, the graphics card's frame
//! markers, and the waits on a lock another thread held.
//!
//! Every scope that closes after at least
//! [`min_scope_ms`](crate::frame_timing::tuning::HitchTuning::min_scope_ms) is kept with its slot,
//! its thread, and its end and length ([`note_scope`]), so the history holds the longest stretches of
//! the last few dozen frames across the game thread, the frame tail, and the workers. The frame
//! markers ([`note_gpu_frame`]) and the lock waits ([`enter_critical_section`]) are kept beside
//! them. Each list is a fixed-size ring that overwrites its oldest entry, so nothing grows with the
//! length of a session.
//!
//! Threading: everything here may be called from any thread, and takes only the history's one leaf
//! lock.

use std::{
    sync::atomic::{AtomicU32, AtomicU64, Ordering},
    time::Instant,
};

use parking_lot::Mutex;
use windows::Win32::System::Threading::{
    CRITICAL_SECTION, EnterCriticalSection, GetCurrentThreadId, TryEnterCriticalSection,
};

use crate::{
    frame_timing::{Slot, ThreadClass, scope},
    published::Stamp,
};

/// File a frame marker the graphics card has returned: it was issued on the CPU at `issued`, the
/// card reached it `period_ns` after the marker before it, and `in_flight` frames were unfinished
/// when it was issued. Any thread.
pub fn note_gpu_frame(issued: Stamp, period_ns: u64, in_flight: u32) {
    HISTORY.lock().gpu.push(GpuEntry {
        issued_ns: issued.as_nanos(),
        period_ns,
        in_flight,
    });
}

/// Publish how many frame markers the graphics card has not returned yet.
pub fn set_gpu_pending(pending: u32) {
    GPU_PENDING.store(pending, Ordering::Relaxed);
}

/// Enter `section`, timing the wait as `slot`; when another thread holds it, the wait also goes
/// into the hitch history with that thread's ID, so a hitch that is a wait on the engine's context
/// names the thread that kept it. The caller leaves the section as it would after an
/// `EnterCriticalSection`.
///
/// # Safety
/// `section` must point to a live, initialized critical section.
pub unsafe fn enter_critical_section(section: *mut CRITICAL_SECTION, slot: Slot) {
    let _timing = scope(slot);
    // SAFETY: as the caller guarantees. The owner is read before the blocking enter, when it is
    // the thread that is making this one wait.
    unsafe {
        if TryEnterCriticalSection(section).as_bool() {
            return;
        }
        let owner = (*section).OwningThread.0 as usize as u32;
        let started = Instant::now();
        EnterCriticalSection(section);
        note_wait(slot, owner, started);
    }
}

/// Keep a closed scope for the hitch history when it was long enough. Called for every closing
/// scope, so the common case is one relaxed load.
#[inline]
pub(crate) fn note_scope(slot: Slot, start: Instant, elapsed_ns: u64, class: ThreadClass) {
    if elapsed_ns >= MIN_SCOPE_NS.load(Ordering::Relaxed) {
        keep_scope(slot, start, elapsed_ns, class);
    }
}

/// Keep scopes at least `min_ns` long. Published by the frame tick from the tuning, so a reload
/// applies; nothing is kept before the first tick.
pub(super) fn set_min_scope_ns(min_ns: u64) {
    MIN_SCOPE_NS.store(min_ns, Ordering::Relaxed);
}

/// How many frame markers had not come back at the last [`set_gpu_pending`].
pub(super) fn gpu_pending() -> u32 {
    GPU_PENDING.load(Ordering::Relaxed)
}

/// What the scope, frame marker, and lock wait histories hold. Behind one lock, so a report sees
/// them together.
pub(super) struct History {
    pub(super) scopes: Ring<ScopeEntry, SCOPE_HISTORY>,
    pub(super) gpu: Ring<GpuEntry, GPU_HISTORY>,
    pub(super) waits: Ring<WaitEntry, WAIT_HISTORY>,
}

impl History {
    pub(super) const fn new() -> Self {
        Self {
            scopes: Ring::new(),
            gpu: Ring::new(),
            waits: Ring::new(),
        }
    }
}

/// A scope that ran long.
#[derive(Clone, Copy)]
pub(super) struct ScopeEntry {
    pub(super) slot: Slot,
    pub(super) class: ThreadClass,
    pub(super) thread_id: u32,
    pub(super) end_ns: u64,
    pub(super) elapsed_ns: u64,
}

/// A frame marker the graphics card returned.
#[derive(Clone, Copy)]
pub(super) struct GpuEntry {
    pub(super) issued_ns: u64,
    pub(super) period_ns: u64,
    pub(super) in_flight: u32,
}

/// A wait on a lock another thread held.
#[derive(Clone, Copy)]
pub(super) struct WaitEntry {
    pub(super) slot: Slot,
    pub(super) owner_thread_id: u32,
    pub(super) end_ns: u64,
    pub(super) waited_ns: u64,
}

/// A fixed-capacity history that overwrites its oldest entry once full.
pub(super) struct Ring<T, const N: usize> {
    items: Vec<T>,
    next: usize,
}

impl<T: Copy, const N: usize> Ring<T, N> {
    const fn new() -> Self {
        Self {
            items: Vec::new(),
            next: 0,
        }
    }

    pub(super) fn push(&mut self, item: T) {
        if self.items.len() < N {
            if self.items.capacity() == 0 {
                self.items.reserve_exact(N);
            }
            self.items.push(item);
        } else {
            self.items[self.next] = item;
            self.next = (self.next + 1) % N;
        }
    }

    /// The entries, in no particular order.
    pub(super) fn iter(&self) -> impl Iterator<Item = &T> {
        self.items.iter()
    }
}

pub(super) static HISTORY: Mutex<History> = Mutex::new(History::new());

#[cold]
fn keep_scope(slot: Slot, start: Instant, elapsed_ns: u64, class: ThreadClass) {
    let end_ns = Stamp::from_instant(start)
        .as_nanos()
        .saturating_add(elapsed_ns);
    // SAFETY: takes no arguments and reads the calling thread's own ID.
    let thread_id = unsafe { GetCurrentThreadId() };
    HISTORY.lock().scopes.push(ScopeEntry {
        slot,
        class,
        thread_id,
        end_ns,
        elapsed_ns,
    });
}

/// Keep a lock wait that ended now and began at `started`, when it was long enough.
fn note_wait(slot: Slot, owner_thread_id: u32, started: Instant) {
    let waited_ns = u64::try_from(started.elapsed().as_nanos()).unwrap_or(u64::MAX);
    if waited_ns < MIN_SCOPE_NS.load(Ordering::Relaxed) {
        return;
    }
    HISTORY.lock().waits.push(WaitEntry {
        slot,
        owner_thread_id,
        end_ns: Stamp::now().as_nanos(),
        waited_ns,
    });
}

/// The scopes the history keeps, which at the shipped minimum is a few a frame; a few dozen frames
/// are held.
const SCOPE_HISTORY: usize = 512;
/// The frame markers and lock waits the history keeps.
const GPU_HISTORY: usize = 64;
const WAIT_HISTORY: usize = 32;

/// The shortest scope the history keeps. Nothing is kept until the first frame tick publishes the
/// tuning's value.
static MIN_SCOPE_NS: AtomicU64 = AtomicU64::new(u64::MAX);

static GPU_PENDING: AtomicU32 = AtomicU32::new(0);

#[cfg(test)]
mod tests {
    use std::{sync::mpsc, time::Duration};

    use pretty_assertions::assert_eq;
    use windows::Win32::System::Threading::{
        DeleteCriticalSection, InitializeCriticalSection, LeaveCriticalSection,
    };

    use super::*;
    use crate::frame_timing::hitch::test_support::MS;

    #[test]
    fn a_ring_overwrites_its_oldest_entry_once_full() {
        let mut ring = Ring::<u32, 3>::new();
        for value in 1..=5 {
            ring.push(value);
        }
        let mut kept: Vec<_> = ring.iter().copied().collect();
        kept.sort_unstable();
        assert_eq!(kept, [3, 4, 5]);
    }

    #[test]
    fn a_wait_on_a_lock_another_thread_holds_names_that_thread() {
        // The only test that publishes the minimum, so it has the wait history to itself.
        set_min_scope_ns(MS);
        let mut section = CRITICAL_SECTION::default();
        // SAFETY: the section lives until the end of the test, after the holder thread has left.
        unsafe { InitializeCriticalSection(&mut section) };
        let address = &raw mut section as usize;
        let (held_tx, held_rx) = mpsc::channel();
        let holder = std::thread::spawn(move || {
            let section = address as *mut CRITICAL_SECTION;
            // SAFETY: as above.
            unsafe {
                EnterCriticalSection(section);
                held_tx.send(GetCurrentThreadId()).unwrap();
                std::thread::sleep(Duration::from_millis(30));
                LeaveCriticalSection(section);
            }
        });
        let owner = held_rx.recv().unwrap();
        // SAFETY: as above.
        unsafe {
            enter_critical_section(&raw mut section, Slot::SubmitContextLock);
            LeaveCriticalSection(&raw mut section);
        }
        holder.join().unwrap();
        // SAFETY: nothing holds the section now.
        unsafe { DeleteCriticalSection(&raw mut section) };

        let history = HISTORY.lock();
        let wait = history
            .waits
            .iter()
            .find(|wait| wait.owner_thread_id == owner)
            .expect("the contended wait was kept");
        assert_eq!(wait.slot, Slot::SubmitContextLock);
        assert!(wait.waited_ns >= 5 * MS, "{}", wait.waited_ns);
    }
}
