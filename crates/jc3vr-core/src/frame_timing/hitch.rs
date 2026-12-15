//! Hitches: single frames far longer than the frames around them, and what the frame's long
//! stretches were.
//!
//! The ten-second breakdown averages a stall away and its slot maxima cannot be matched to a
//! frame, so a hitch is caught as it happens. Every scope that closes after at least
//! [`HitchTuning::min_scope_ms`] is kept in a short history with its thread, its end, and its
//! length ([`note_scope`]); the graphics card's frame markers ([`note_gpu_frame`]) and the waits
//! on a lock another thread held ([`enter_critical_section`]) are kept beside it. Each frame's
//! tick compares its interval with the median of the last frames, and a frame at least
//! [`HitchTuning::typical_ratio`] times as long is reported a few frames later, once the card's
//! timing for it has come back: the longest stretches it held, the slots that took its time, the
//! lock waits, and the card's view of it.
//!
//! The reports are rate limited ([`HitchTuning::burst`], [`HitchTuning::refill_s`]), so a loading
//! screen's string of long frames or a stalled game does not fill the log; the reports skipped are
//! counted in the next one.
//!
//! The tick also publishes a small breakdown of every frame ([`last_breakdown`]), which the
//! session recording's sidecar writes beside the frame, so the stretch before the tracking
//! recording starts is covered frame by frame.
//!
//! Threading: [`note_scope`], [`note_gpu_frame`], and [`enter_critical_section`] may be used on any
//! thread, and take only this module's leaf locks. The frame tick runs on the game thread.

use std::{
    cell::RefCell,
    fmt,
    sync::{
        OnceLock,
        atomic::{AtomicU32, AtomicU64, Ordering},
    },
    time::Instant,
};

use parking_lot::Mutex;
use windows::Win32::System::Threading::{
    CRITICAL_SECTION, EnterCriticalSection, GetCurrentThreadId, TryEnterCriticalSection,
};

use crate::{
    frame_timing::{
        Cumulative, Kind, Slot, ThreadClass, scope,
        tuning::{FRAME_TIMING, HitchTuning},
    },
    published::Stamp,
};

/// A frame reported as a hitch.
#[derive(Clone, Debug, PartialEq)]
pub struct Hitch {
    /// The frame's interval, milliseconds.
    pub frame_ms: f32,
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
    /// The Windows thread that held the lock when the wait began.
    pub owner_thread_id: u32,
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

/// What one game frame's scopes added up to, published once a frame for the recording's sidecar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FrameBreakdown {
    /// The game frame's interval, which ended as the next frame began.
    pub interval_ns: u64,
    /// The sim ticks the frame ran.
    pub ticks: u32,
    /// The game thread's self time in each kind of work, indexed by [`Kind::index`].
    pub game_ns: [u64; Kind::COUNT],
    /// The frame tail's self time outside its waits.
    pub tail_work_ns: u64,
    /// The slot with the most self time, the pacing wait of `xrWaitFrame` aside, and that time.
    pub top: Option<(Slot, u64)>,
}

/// Hand every hitch that comes due to `sink`, on the game thread, after it is logged. Only one
/// sink is held: the first registration wins and a later one is refused with a warning.
pub fn set_hitch_sink(sink: fn(&Hitch)) {
    if HITCH_SINK.set(sink).is_err() {
        tracing::warn!("frame timing: a hitch sink is already registered; the new one is ignored");
    }
}

/// The breakdown of the last complete game frame, `None` before the second frame.
pub fn last_breakdown() -> Option<FrameBreakdown> {
    *LAST_BREAKDOWN.lock()
}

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

/// Keep scopes at least `min_ns` long. Published by the frame tick from the tuning, so a reload
/// applies; nothing is kept before the first tick.
fn set_min_scope_ns(min_ns: u64) {
    MIN_SCOPE_NS.store(min_ns, Ordering::Relaxed);
}

/// Keep a closed scope for the hitch history when it was long enough. Called for every closing
/// scope, so the common case is one relaxed load.
#[inline]
pub(crate) fn note_scope(slot: Slot, start: Instant, elapsed_ns: u64, class: ThreadClass) {
    if elapsed_ns >= MIN_SCOPE_NS.load(Ordering::Relaxed) {
        keep_scope(slot, start, elapsed_ns, class);
    }
}

/// Advance the hitch state by one game frame, on the game thread: publish the frame's breakdown,
/// decide whether it was a hitch, and report the hitches that have waited long enough.
///
/// `now` is the frame's start and `interval` the time since the previous one; `cumulative` is the
/// scope totals now, and `ticks` the sim ticks the finished frame ran.
pub(crate) fn on_frame(now: Stamp, interval: Option<u64>, ticks: u32, cumulative: Cumulative) {
    let tuning = FRAME_TIMING.get().hitch;
    set_min_scope_ns(millis_to_ns(tuning.min_scope_ms));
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
        *LAST_BREAKDOWN.lock() = breakdown;
        reports
    });
    for hitch in reports {
        tracing::info!(target: "perf", "frame hitch: {hitch}");
        if let Some(sink) = HITCH_SINK.get() {
            sink(&hitch);
        }
    }
}

/// The scopes the history keeps, which at the shipped minimum is a few a frame; a few dozen frames
/// are held.
const SCOPE_HISTORY: usize = 512;
/// The frame markers and lock waits the history keeps.
const GPU_HISTORY: usize = 64;
const WAIT_HISTORY: usize = 32;

/// How many frames' intervals the typical frame is the median of.
const MEDIAN_FRAMES: usize = 64;

/// How many intervals must have been seen before the typical frame is trusted. Until then any
/// frame past the shortest hitch counts, so the first frames of a boot are reported.
const MIN_TYPICAL_SAMPLES: usize = 8;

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
            .map(|(interval_ns, previous)| breakdown(previous, current, interval_ns, frame.ticks));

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

/// What the tick knew when it found a hitch.
struct Found {
    interval_ns: u64,
    end_ns: u64,
    ticks: u32,
    skipped: u32,
    /// The typical frame's length, which the frame markers' window is widened by on each side:
    /// the marker of the frame before the hitch's interval can be the one that came back late.
    margin_ns: u64,
    slots: Vec<HitchSlot>,
}

impl Found {
    fn report(&self, tuning: &HitchTuning, history: &History) -> Hitch {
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
                len_ms: ns_to_ms_f32(entry.elapsed_ns),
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
                waited_ms: ns_to_ms_f32(entry.waited_ns),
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
                .map(|entry| ns_to_ms_f32(entry.period_ns))
                .fold(0.0, f32::max),
            in_flight_max: markers
                .iter()
                .map(|entry| entry.in_flight)
                .max()
                .unwrap_or(0),
            pending: GPU_PENDING.load(Ordering::Relaxed),
        });

        Hitch {
            frame_ms: ns_to_ms_f32(self.interval_ns),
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
fn slot_shares(
    previous: &Cumulative,
    current: &Cumulative,
    tuning: &HitchTuning,
) -> Vec<HitchSlot> {
    let min_ns = millis_to_ns(tuning.min_slot_ms);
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
            self_ms: ns_to_ms_f32(ns),
            calls: u32::try_from(current.calls_since(previous, slot)).unwrap_or(u32::MAX),
        })
        .collect()
}

/// The breakdown of the frame that ran from `previous` to `current`.
fn breakdown(
    previous: &Cumulative,
    current: &Cumulative,
    interval_ns: u64,
    ticks: u32,
) -> FrameBreakdown {
    let game_ns = Kind::ALL.map(|kind| current.bucket_since(previous, ThreadClass::Game, kind));
    let tail_work_ns = [Kind::Mod, Kind::Runtime, Kind::Engine]
        .into_iter()
        .map(|kind| current.bucket_since(previous, ThreadClass::Tail, kind))
        .sum();
    let top = Slot::ALL
        .iter()
        .filter(|&&slot| slot != Slot::VrWaitFrame)
        .map(|&slot| (slot, current.slot_since(previous, slot)))
        .filter(|&(_, ns)| ns > 0)
        .max_by_key(|&(_, ns)| ns);
    FrameBreakdown {
        interval_ns,
        ticks,
        game_ns,
        tail_work_ns,
        top,
    }
}

/// Decides which frames are hitches: long against the median of the last frames, rate limited.
struct Detector {
    recent: [u64; MEDIAN_FRAMES],
    filled: usize,
    next: usize,
    tokens: Option<f32>,
    last_ns: Option<u64>,
    skipped: u32,
}

/// What the detector made of a frame.
#[derive(Debug, PartialEq, Eq)]
enum Verdict {
    /// Not a hitch.
    Normal,
    /// A hitch to report, after `skipped` that the rate limit swallowed.
    Hitch { skipped: u32 },
    /// A hitch the rate limit swallowed.
    Skipped,
}

impl Detector {
    const fn new() -> Self {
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
    fn observe(&mut self, now_ns: u64, interval_ns: u64, tuning: &HitchTuning) -> Verdict {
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

    /// The median of the intervals seen, milliseconds, or zero before any.
    fn median_ms(&self) -> f32 {
        self.median_ns() as f32 / 1e6
    }

    /// The median of the intervals seen, nanoseconds, or zero before any.
    fn median_ns(&self) -> u64 {
        if self.filled == 0 {
            return 0;
        }
        let mut sorted = [0u64; MEDIAN_FRAMES];
        let seen = &mut sorted[..self.filled];
        seen.copy_from_slice(&self.recent[..self.filled]);
        *seen.select_nth_unstable(self.filled / 2).1
    }
}

/// What the scope, frame marker, and lock wait histories hold. Behind one lock, so a report sees
/// them together.
struct History {
    scopes: Ring<ScopeEntry, SCOPE_HISTORY>,
    gpu: Ring<GpuEntry, GPU_HISTORY>,
    waits: Ring<WaitEntry, WAIT_HISTORY>,
}

impl History {
    const fn new() -> Self {
        Self {
            scopes: Ring::new(),
            gpu: Ring::new(),
            waits: Ring::new(),
        }
    }
}

/// A scope that ran long.
#[derive(Clone, Copy)]
struct ScopeEntry {
    slot: Slot,
    class: ThreadClass,
    thread_id: u32,
    end_ns: u64,
    elapsed_ns: u64,
}

/// A frame marker the graphics card returned.
#[derive(Clone, Copy)]
struct GpuEntry {
    issued_ns: u64,
    period_ns: u64,
    in_flight: u32,
}

/// A wait on a lock another thread held.
#[derive(Clone, Copy)]
struct WaitEntry {
    slot: Slot,
    owner_thread_id: u32,
    end_ns: u64,
    waited_ns: u64,
}

/// A fixed-capacity history that overwrites its oldest entry once full.
struct Ring<T, const N: usize> {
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

    fn push(&mut self, item: T) {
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

    fn iter(&self) -> impl Iterator<Item = &T> {
        self.items.iter()
    }
}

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

fn millis_to_ns(ms: f32) -> u64 {
    (f64::from(ms) * 1e6) as u64
}

fn ns_to_ms_f32(ns: u64) -> f32 {
    (ns as f64 / 1e6) as f32
}

/// `at_ns` less `origin_ns`, in milliseconds, negative when it is earlier.
fn signed_ms(at_ns: u64, origin_ns: u64) -> f32 {
    if at_ns >= origin_ns {
        ns_to_ms_f32(at_ns - origin_ns)
    } else {
        -ns_to_ms_f32(origin_ns - at_ns)
    }
}

static HITCH_SINK: OnceLock<fn(&Hitch)> = OnceLock::new();

static LAST_BREAKDOWN: Mutex<Option<FrameBreakdown>> = Mutex::new(None);

static HISTORY: Mutex<History> = Mutex::new(History::new());

/// The shortest scope the history keeps. Nothing is kept until the first frame tick publishes the
/// tuning's value.
static MIN_SCOPE_NS: AtomicU64 = AtomicU64::new(u64::MAX);

static GPU_PENDING: AtomicU32 = AtomicU32::new(0);

thread_local! {
    /// The hitch state. Only the game thread ticks it.
    static STATE: RefCell<State> = const { RefCell::new(State::new()) };
}

impl fmt::Display for Hitch {
    /// The one-line report: the frame, then the longest stretches as
    /// `name[<thread class>:<thread>]=<length ms>@<start ms>` with the start taken from the frame's
    /// beginning, the slots as `name=<self ms>`, the lock waits, and the card's markers.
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
            write!(
                f,
                " {}={:.2} held by {}",
                wait.slot.name(),
                wait.waited_ms,
                wait.owner_thread_id,
            )?;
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

#[cfg(test)]
mod tests {
    use std::sync::mpsc;

    use pretty_assertions::assert_eq;
    use windows::Win32::System::Threading::{
        DeleteCriticalSection, InitializeCriticalSection, LeaveCriticalSection,
    };

    use super::*;

    const MS: u64 = 1_000_000;

    fn tuning() -> HitchTuning {
        HitchTuning {
            min_frame_ms: 30.0,
            always_frame_ms: 150.0,
            typical_ratio: 2.0,
            report_delay_frames: 2,
            burst: 2,
            refill_s: 2.0,
            min_scope_ms: 2.0,
            min_slot_ms: 1.0,
            listed: 3,
        }
    }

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

    fn cumulative() -> Cumulative {
        Cumulative {
            slot_self_ns: [0; Slot::COUNT],
            slot_calls: [0; Slot::COUNT],
            buckets: [[0; Kind::COUNT]; ThreadClass::COUNT],
        }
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
            owner_thread_id: 22,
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
        assert_eq!(hitch.waits[0].owner_thread_id, 22);
        let gpu = hitch.gpu.expect("the marker came back");
        assert_eq!(gpu.markers, 1);
        assert_eq!(gpu.period_max_ms, 58.0);
        assert_eq!(gpu.in_flight_max, 3);
    }

    #[test]
    fn the_breakdown_splits_the_game_thread_by_kind_and_names_the_top_slot() {
        let previous = cumulative();
        let mut current = cumulative();
        current.buckets[ThreadClass::Game.index()][Kind::Engine.index()] = 20 * MS;
        current.buckets[ThreadClass::Game.index()][Kind::Wait.index()] = 9 * MS;
        current.buckets[ThreadClass::Tail.index()][Kind::Mod.index()] = 2 * MS;
        current.buckets[ThreadClass::Tail.index()][Kind::Wait.index()] = 30 * MS;
        current.slot_self_ns[Slot::VrWaitFrame.index()] = 25 * MS;
        current.slot_self_ns[Slot::SimHead.index()] = 15 * MS;
        current.slot_self_ns[Slot::EngineUpdate.index()] = 5 * MS;

        let breakdown = breakdown(&previous, &current, 40 * MS, 1);
        assert_eq!(breakdown.interval_ns, 40 * MS);
        assert_eq!(breakdown.ticks, 1);
        assert_eq!(breakdown.game_ns[Kind::Engine.index()], 20 * MS);
        assert_eq!(breakdown.game_ns[Kind::Wait.index()], 9 * MS);
        // The frame tail's own waits are not its work.
        assert_eq!(breakdown.tail_work_ns, 2 * MS);
        // The pacing wait is left out of the top slot.
        assert_eq!(breakdown.top, Some((Slot::SimHead, 15 * MS)));
    }

    #[test]
    fn the_report_reads_as_one_line() {
        let hitch = Hitch {
            frame_ms: 62.5,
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
                owner_thread_id: 22,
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
                std::thread::sleep(std::time::Duration::from_millis(30));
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
