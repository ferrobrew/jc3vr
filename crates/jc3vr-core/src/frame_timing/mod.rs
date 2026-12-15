//! Always-on frame timing: where the game thread's frame goes, split between the mod's hooks, the
//! engine, the OpenXR runtime's calls, and waits, at a cost low enough to leave on in every build.
//!
//! The profiler (`crate::profiler`, behind the `profiler` feature) answers the same question in
//! detail but only while it collects, and a capture is something a player has to think to take. This
//! is the coarse version that is always running: a fixed set of [`Slot`]s, each a region of the frame
//! timed with a [`scope`], accumulated in static atomic counters, and reported every
//! [`LOG_WINDOW`] as one `perf: frame breakdown` log line, next to the VR frame-loop health line.
//! The debug UI's Performance tab shows the same breakdown over the last [`UI_WINDOW`] from
//! [`latest`].
//!
//! Scopes nest, and each records its *self* time: a scope's time minus the time of the scopes that
//! closed inside it on the same thread. So the engine's `Game::Update` scope measures the engine's own
//! work with the mod's hooks inside it taken out, and the self times on one thread add up to the
//! thread's covered wall time without double counting. Each self time is also added to a bucket by
//! the thread it ran on ([`ThreadClass`], from [`crate::thread_role`]) and by the slot's [`Kind`];
//! the game thread's buckets against the frame interval are the headline numbers. Whatever the game
//! thread spends outside every scope is reported as untracked. A stretch of a scope that no hooked
//! function bounds is timed with an [`interval`], which records into its slot as a child of the
//! enclosing scope.
//!
//! The cost is two clock reads, a few thread-local accesses, and seven relaxed atomic adds per scope,
//! with a few dozen scopes a frame; the clock is `QueryPerformanceCounter` through [`Instant`]. A
//! scope past the hitch history's minimum also takes a leaf lock ([`hitch`]), and the game
//! thread's once-a-frame [`frame_tick`] takes two locks, and a third once a second.
//!
//! The log windows are split where the game's phase changes ([`Phase`]: loading, the main menu,
//! play), so a load that runs at a frame rate of its own is not averaged with the play after it;
//! each report says which phase it covers.
//!
//! The frame tick also finds the hitches ([`Hitch`]): frames far longer than the frames around
//! them, which it reports with the long scopes of every thread that closed in them, and it
//! publishes each frame's own breakdown ([`last_breakdown`]).
//!
//! Threading: [`scope`] may be used on any thread. [`frame_tick`] must be called once per frame from
//! the game thread, and [`latest`] is read from the game thread's debug UI.

mod hitch;
mod phase;
mod report;
mod slot;
pub mod trace;
pub mod tuning;

use std::{
    cell::{Cell, RefCell},
    marker::PhantomData,
    sync::{
        OnceLock,
        atomic::{AtomicU32, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use parking_lot::Mutex;

pub use crate::frame_timing::{
    hitch::{
        FrameBreakdown, GpuSummary, Hitch, HitchSlot, LockWait, LongScope, enter_critical_section,
        last_breakdown, note_gpu_frame, set_gpu_pending, set_hitch_sink,
    },
    phase::Phase,
    report::{Report, TickLoad, Totals, ns_to_ms},
    slot::{Kind, Slot, ThreadClass},
};
use crate::{
    frame_timing::report::SlotTotals,
    published::Stamp,
    thread_role::{self, ThreadRole},
};

/// How often the breakdown is logged.
pub(crate) const LOG_WINDOW: Duration = Duration::from_secs(10);

/// How often the breakdown the debug UI shows is refreshed.
pub(crate) const UI_WINDOW: Duration = Duration::from_secs(1);

/// Time `slot` until the returned scope drops. Scopes on one thread must drop in the reverse order
/// they were opened, which holding them as locals guarantees.
#[must_use = "the region is timed only while the scope is held"]
pub fn scope(slot: Slot) -> Scope {
    let outer_child_ns = CHILD_NS.with(|c| c.replace(0));
    Scope {
        slot,
        start: Instant::now(),
        outer_child_ns,
        _thread_bound: PhantomData,
    }
}

/// A timed region opened by [`scope`]. Bound to its thread, since its nesting is per thread.
pub struct Scope {
    slot: Slot,
    start: Instant,
    /// The enclosing scope's child time so far, restored (plus this scope's time) on drop.
    outer_child_ns: u64,
    _thread_bound: PhantomData<*const ()>,
}

impl Drop for Scope {
    fn drop(&mut self) {
        let elapsed = duration_ns(self.start.elapsed());
        let children = CHILD_NS.with(|c| c.replace(self.outer_child_ns.saturating_add(elapsed)));
        record(
            self.slot,
            elapsed.saturating_sub(children),
            elapsed,
            self.start,
        );
    }
}

/// Start timing a stretch of the innermost open scope that no function boundary marks, such as
/// the part of a hooked function before the first hooked call inside it. Close it with
/// [`Interval::finish`] on the same thread, inside the same scope, and outside any scope opened
/// after it.
#[must_use = "the stretch is attributed only when the interval is finished"]
pub fn interval() -> Interval {
    Interval {
        start: Instant::now(),
        child_ns_at_start: CHILD_NS.with(Cell::get),
        _thread_bound: PhantomData,
    }
}

/// A stretch of the innermost open scope, opened by [`interval`]. Bound to its thread, since it
/// reads the thread's nesting.
pub struct Interval {
    start: Instant,
    /// The enclosing scope's child time when the interval opened, so the scopes that close inside
    /// the interval can be taken out of it.
    child_ns_at_start: u64,
    _thread_bound: PhantomData<*const ()>,
}

impl Interval {
    /// Attribute the stretch to `slot` as a child of the enclosing scope: its time minus the scopes
    /// that closed inside it becomes `slot`'s self time, and comes out of the enclosing scope's.
    pub fn finish(self, slot: Slot) {
        let elapsed = duration_ns(self.start.elapsed());
        let self_ns = CHILD_NS.with(|c| {
            let children = c.get().saturating_sub(self.child_ns_at_start);
            let self_ns = elapsed.saturating_sub(children);
            c.set(c.get().saturating_add(self_ns));
            self_ns
        });
        record(slot, self_ns, elapsed, self.start);
    }
}

/// Count a sim tick against the current game frame, so the breakdown can split the frames by how
/// many ticks they ran. Call at the start of each `Game::UpdateGame`, on the game thread.
pub fn note_sim_tick() {
    TICKS_THIS_FRAME.fetch_add(1, Ordering::Relaxed);
}

/// Mark the start of a game frame: records the interval since the previous call, and closes the
/// reporting windows that have run their length, publishing the debug UI's breakdown and logging
/// the long one. Call once per frame from the game thread, at the top of `Game::Update`.
pub fn frame_tick() {
    let now = Stamp::now().as_nanos();
    // A stall averages into its ten-second window as a frame time a few hundred milliseconds long,
    // which hides that it was one frame, so a frame past the threshold is also logged on its own;
    // the line's timestamp is when the stalled frame ended.
    let interval = LAST_TICK_NS
        .with(|last| last.replace(Some(now)))
        .map(|last| now.saturating_sub(last));
    if let Some(interval) = interval.filter(|&ns| ns >= STALL_LOG_NS) {
        tracing::warn!(
            target: "perf",
            frame_s = ns_to_ms(interval) / 1000.0,
            "perf: a game frame stalled",
        );
    }
    // The ticks counted since the last call belong to the frame that ends here.
    let ticks = TICKS_THIS_FRAME.swap(0, Ordering::Relaxed);
    LAST_FRAME_NS.store(interval.unwrap_or(0), Ordering::Relaxed);
    LAST_FRAME_TICKS.store(ticks, Ordering::Relaxed);
    hitch::on_frame(Stamp::from_nanos(now), interval, ticks, cumulative());
    let phase = Phase::current();
    let (ui, log) = WINDOWS.with_borrow_mut(|windows| windows.tick(now, ticks, phase, drain));
    if let Some(ui) = ui {
        if let Some(sink) = REPORT_SINK.get() {
            sink(&ui);
        }
        *LATEST.lock() = Some(ui);
    }
    if let Some(log) = log {
        tracing::info!(target: "perf", "{log}");
    }
}

/// Register the consumer of every closed [`UI_WINDOW`] breakdown, which [`frame_tick`] hands to it
/// on the game thread before publishing it to [`latest`]. Only one sink is held: the first
/// registration wins and a later one is refused with a warning.
pub fn set_report_sink(sink: fn(&Report)) {
    if REPORT_SINK.set(sink).is_err() {
        tracing::warn!("frame timing: a report sink is already registered; the new one is ignored");
    }
}

/// The last complete game frame's interval, `None` before the second frame, and the sim ticks it
/// ran. Lock-free, so any thread may read it.
pub fn last_frame() -> (Option<Duration>, u32) {
    let ns = LAST_FRAME_NS.load(Ordering::Relaxed);
    (
        (ns != 0).then(|| Duration::from_nanos(ns)),
        LAST_FRAME_TICKS.load(Ordering::Relaxed),
    )
}

/// The breakdown over the last complete [`UI_WINDOW`], or `None` before the first one closes.
pub fn latest() -> Option<Report> {
    LATEST.lock().clone()
}

/// Every slot's self time and call count, and every thread class's time by kind, summed since the
/// payload loaded and never reset. A caller that samples it twice takes the difference: the
/// benchmark (the capture crate's `testing::benchmark`) does so once per frame. Lock-free, so any
/// thread may read it; a scope closing on another thread while it is read lands in this sample or
/// the next.
pub fn cumulative() -> Cumulative {
    let mut result = Cumulative {
        slot_self_ns: [0; Slot::COUNT],
        slot_calls: [0; Slot::COUNT],
        buckets: [[0; Kind::COUNT]; ThreadClass::COUNT],
    };
    for (index, counters) in TOTALS.iter().enumerate() {
        result.slot_self_ns[index] = counters.self_ns.load(Ordering::Relaxed);
        result.slot_calls[index] = counters.calls.load(Ordering::Relaxed);
    }
    for (bucket, live) in result.buckets.iter_mut().zip(&TOTAL_BUCKETS) {
        for (ns, live) in bucket.iter_mut().zip(live) {
            *ns = live.load(Ordering::Relaxed);
        }
    }
    result
}

/// The never-reset totals [`cumulative`] returns, in nanoseconds of self time.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cumulative {
    pub slot_self_ns: [u64; Slot::COUNT],
    pub slot_calls: [u64; Slot::COUNT],
    /// Indexed by [`ThreadClass::index`], then [`Kind::index`].
    pub buckets: [[u64; Kind::COUNT]; ThreadClass::COUNT],
}

impl Cumulative {
    /// `slot`'s self time since `earlier`, a sample taken before this one.
    pub fn slot_since(&self, earlier: &Cumulative, slot: Slot) -> u64 {
        self.slot_self_ns[slot.index()].saturating_sub(earlier.slot_self_ns[slot.index()])
    }

    /// `slot`'s calls since `earlier`.
    pub fn calls_since(&self, earlier: &Cumulative, slot: Slot) -> u64 {
        self.slot_calls[slot.index()].saturating_sub(earlier.slot_calls[slot.index()])
    }

    /// The time `class` spent in `kind` since `earlier`.
    pub fn bucket_since(&self, earlier: &Cumulative, class: ThreadClass, kind: Kind) -> u64 {
        self.buckets[class.index()][kind.index()]
            .saturating_sub(earlier.buckets[class.index()][kind.index()])
    }
}

/// One slot's live counters.
struct SlotCounters {
    self_ns: AtomicU64,
    calls: AtomicU64,
    max_ns: AtomicU64,
}

impl SlotCounters {
    const fn new() -> Self {
        Self {
            self_ns: AtomicU64::new(0),
            calls: AtomicU64::new(0),
            max_ns: AtomicU64::new(0),
        }
    }
}

static SLOTS: [SlotCounters; Slot::COUNT] = [const { SlotCounters::new() }; Slot::COUNT];

static BUCKETS: [[AtomicU64; Kind::COUNT]; ThreadClass::COUNT] =
    [const { [const { AtomicU64::new(0) }; Kind::COUNT] }; ThreadClass::COUNT];

/// The never-reset counterparts of [`SLOTS`] and [`BUCKETS`], for [`cumulative`]. Their maxima are
/// unused.
static TOTALS: [SlotCounters; Slot::COUNT] = [const { SlotCounters::new() }; Slot::COUNT];
static TOTAL_BUCKETS: [[AtomicU64; Kind::COUNT]; ThreadClass::COUNT] =
    [const { [const { AtomicU64::new(0) }; Kind::COUNT] }; ThreadClass::COUNT];

/// The sim ticks the current game frame has run, counted by [`note_sim_tick`] and taken by
/// [`frame_tick`].
static TICKS_THIS_FRAME: AtomicU32 = AtomicU32::new(0);

/// The last complete frame's interval and ticks, for [`last_frame`].
static LAST_FRAME_NS: AtomicU64 = AtomicU64::new(0);
static LAST_FRAME_TICKS: AtomicU32 = AtomicU32::new(0);

/// The frame interval past which [`frame_tick`] logs the frame on its own.
const STALL_LOG_NS: u64 = 1_000_000_000;

thread_local! {
    /// When the game thread last ticked, in nanoseconds on the wall clock ([`Stamp`]).
    static LAST_TICK_NS: Cell<Option<u64>> = const { Cell::new(None) };
    /// The time of the scopes that have closed inside the innermost open scope on this thread.
    static CHILD_NS: Cell<u64> = const { Cell::new(0) };
    /// The reporting windows. Only the game thread ticks them.
    static WINDOWS: RefCell<Windows> = const { RefCell::new(Windows::new()) };
}

/// The consumer of each closed debug-UI window, set by [`set_report_sink`].
static REPORT_SINK: OnceLock<fn(&Report)> = OnceLock::new();

/// The breakdown over the last complete [`UI_WINDOW`].
static LATEST: Mutex<Option<Report>> = Mutex::new(None);

/// Add one closed region of `slot` that began at `start` to the live counters: `self_ns` of its own
/// time, and `elapsed` with its nested scopes for the maximum and the timeline.
fn record(slot: Slot, self_ns: u64, elapsed: u64, start: Instant) {
    let counters = &SLOTS[slot.index()];
    counters.self_ns.fetch_add(self_ns, Ordering::Relaxed);
    counters.calls.fetch_add(1, Ordering::Relaxed);
    counters.max_ns.fetch_max(elapsed, Ordering::Relaxed);
    let totals = &TOTALS[slot.index()];
    totals.self_ns.fetch_add(self_ns, Ordering::Relaxed);
    totals.calls.fetch_add(1, Ordering::Relaxed);
    let class = thread_class();
    let kind = slot.kind().index();
    BUCKETS[class.index()][kind].fetch_add(self_ns, Ordering::Relaxed);
    TOTAL_BUCKETS[class.index()][kind].fetch_add(self_ns, Ordering::Relaxed);
    trace::note(slot, start, elapsed, class);
    hitch::note_scope(slot, start, elapsed, class);
}

fn duration_ns(d: Duration) -> u64 {
    u64::try_from(d.as_nanos()).unwrap_or(u64::MAX)
}

/// The calling thread's class, from its role.
fn thread_class() -> ThreadClass {
    match thread_role::current() {
        ThreadRole::Game | ThreadRole::GameFrame | ThreadRole::GameDebugUi => ThreadClass::Game,
        ThreadRole::FrameTail => ThreadClass::Tail,
        // The input job runs on a fragment worker on most ticks; a stolen run on the game thread is
        // filed with the workers too, since the role no longer says which thread it is.
        ThreadRole::Unmarked | ThreadRole::InputJob => ThreadClass::Other,
    }
}

/// Take the live counters' totals and reset them. A scope closing on another thread while this
/// runs lands in this window or the next; nothing is lost.
fn drain() -> Totals {
    let mut totals = Totals::default();
    for (slot, counters) in totals.slots.iter_mut().zip(&SLOTS) {
        *slot = SlotTotals {
            self_ns: counters.self_ns.swap(0, Ordering::Relaxed),
            calls: counters.calls.swap(0, Ordering::Relaxed),
            max_ns: counters.max_ns.swap(0, Ordering::Relaxed),
        };
    }
    for (bucket, live) in totals.buckets.iter_mut().zip(&BUCKETS) {
        for (ns, live) in bucket.iter_mut().zip(live) {
            *ns = live.swap(0, Ordering::Relaxed);
        }
    }
    totals
}

/// The frame intervals and the two reporting windows, advanced once per frame. Times are
/// nanoseconds on the wall clock ([`Stamp`]).
struct Windows {
    last_frame_ns: Option<u64>,
    /// The frame intervals since the UI window opened; the scope totals are drained into it when
    /// it closes.
    pending: Totals,
    ui_start_ns: Option<u64>,
    log: Totals,
    log_start_ns: Option<u64>,
    /// The phase of the last frame, which the windows that close are tagged with.
    phase: Option<Phase>,
}

impl Windows {
    const fn new() -> Self {
        Self {
            last_frame_ns: None,
            pending: Totals::EMPTY,
            ui_start_ns: None,
            log: Totals::EMPTY,
            log_start_ns: None,
            phase: None,
        }
    }

    /// Record a frame starting at `now` in `phase`, the frame before it having run `ticks` sim
    /// ticks, and return the UI window's report and the log window's report for any window that
    /// closed. `drain` takes the scope totals since the last drain.
    ///
    /// A change of phase closes both windows at once, each tagged with the phase it covered, so
    /// that a load's frames and the play after it are not averaged together. A change before the
    /// log window has run one UI window's length does not: the short stretch joins the window of
    /// the new phase, so that a state that flaps does not log a line per flap.
    fn tick(
        &mut self,
        now: u64,
        ticks: u32,
        phase: Phase,
        drain: impl FnOnce() -> Totals,
    ) -> (Option<Report>, Option<Report>) {
        if let Some(last) = self.last_frame_ns.replace(now) {
            self.pending.add_frame(now.saturating_sub(last), ticks);
        }
        let ui_start = *self.ui_start_ns.get_or_insert(now);
        let log_start = *self.log_start_ns.get_or_insert(now);
        let previous = self.phase.replace(phase).unwrap_or(phase);
        let split = phase != previous && now.saturating_sub(log_start) >= duration_ns(UI_WINDOW);
        let tag = if split { previous } else { phase };
        if !split && now.saturating_sub(ui_start) < duration_ns(UI_WINDOW) {
            return (None, None);
        }

        let mut window = std::mem::take(&mut self.pending);
        window.absorb(&drain());
        self.log.absorb(&window);
        self.ui_start_ns = Some(now);
        let ui = Report {
            window_s: (now - ui_start) as f64 / 1e9,
            phase: tag,
            totals: window,
        };

        if !split && now.saturating_sub(log_start) < duration_ns(LOG_WINDOW) {
            return (Some(ui), None);
        }
        self.log_start_ns = Some(now);
        let log = Report {
            window_s: (now - log_start) as f64 / 1e9,
            phase: tag,
            totals: std::mem::take(&mut self.log),
        };
        (Some(ui), Some(log))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MS: u64 = 1_000_000;

    fn drained_with(slot: Slot, self_ns: u64) -> Totals {
        let mut t = Totals::default();
        t.slots[slot.index()] = SlotTotals {
            self_ns,
            calls: 1,
            max_ns: self_ns,
        };
        t
    }

    #[test]
    fn the_first_frame_has_no_interval() {
        let mut w = Windows::new();
        assert_eq!(
            w.tick(5 * MS, 0, Phase::Play, || panic!("not drained yet")),
            (None, None)
        );
        assert_eq!(w.pending.frames, 0);
        w.tick(19 * MS, 1, Phase::Play, || panic!("not drained yet"));
        assert_eq!(w.pending.frames, 1);
        assert_eq!(w.pending.frame_ns, 14 * MS);
        // The ticks the first frame ran belong to the interval that ends with the second.
        assert_eq!(w.pending.sim_ticks, 1);
        assert_eq!(w.pending.tick_load(TickLoad::One).frames, 1);
    }

    #[test]
    fn the_ui_window_closes_each_second_with_the_drained_scopes() {
        let mut w = Windows::new();
        let mut now = 0;
        let mut ui_reports = Vec::new();
        // 14 ms frames for a little over two seconds.
        while now <= 2_100 * MS {
            let (ui, log) = w.tick(now, 0, Phase::Play, || drained_with(Slot::DebugUi, MS));
            assert!(log.is_none());
            ui_reports.extend(ui);
            now += 14 * MS;
        }
        assert_eq!(ui_reports.len(), 2);
        let first = &ui_reports[0];
        assert!((first.window_s - 1.008).abs() < 1e-9, "{}", first.window_s);
        assert_eq!(first.totals.frames, 72);
        assert_eq!(first.totals.frame_ns, 72 * 14 * MS);
        assert_eq!(first.totals.slot(Slot::DebugUi).self_ns, MS);
    }

    #[test]
    fn the_log_window_sums_the_ui_windows_it_spans() {
        let mut w = Windows::new();
        let mut now = 0;
        let mut ui_frames = 0;
        let mut drains = 0;
        let log = loop {
            let (ui, log) = w.tick(now, 1, Phase::Play, || {
                drains += 1;
                drained_with(Slot::VrWaitFrame, 2 * MS)
            });
            ui_frames += ui.map_or(0, |r| r.totals.frames);
            if let Some(log) = log {
                break log;
            }
            now += 10 * MS;
        };
        assert_eq!(log.totals.frames, ui_frames);
        assert_eq!(log.totals.sim_ticks, ui_frames);
        assert_eq!(log.totals.tick_load(TickLoad::One).frames, ui_frames);
        assert_eq!(log.totals.frame_ns, 1000 * 10 * MS);
        assert_eq!(log.totals.slot(Slot::VrWaitFrame).self_ns, drains * 2 * MS);
        assert_eq!(log.totals.slot(Slot::VrWaitFrame).calls, drains);
        assert!((log.window_s - 10.0).abs() < 1e-9, "{}", log.window_s);
        // The next log window starts empty.
        assert_eq!(w.log, Totals::default());
    }

    /// Tick `windows` once a `period` from `start` until `end` (all milliseconds), in `phase`,
    /// returning the log windows that closed.
    fn tick_through(
        windows: &mut Windows,
        range: std::ops::Range<u64>,
        period: u64,
        phase: Phase,
    ) -> Vec<Report> {
        let mut logs = Vec::new();
        let mut now = range.start;
        while now < range.end {
            let (_, log) = windows.tick(now * MS, 1, phase, || drained_with(Slot::DebugUi, MS));
            logs.extend(log);
            now += period;
        }
        logs
    }

    #[test]
    fn a_change_of_phase_closes_the_log_window_tagged_with_the_phase_it_covered() {
        let mut w = Windows::new();
        // Four seconds of a load at 25 fps, then play at 75 fps for the ten seconds that close
        // the play's own window.
        let mut logs = tick_through(&mut w, 0..4_000, 40, Phase::Loading);
        logs.extend(tick_through(&mut w, 4_000..15_000, 13, Phase::Play));

        let phases: Vec<_> = logs.iter().map(|log| log.phase).collect();
        assert_eq!(phases, [Phase::Loading, Phase::Play]);
        // The load's window closed at the first play frame, with the load's frames alone in it.
        let (load, play) = (&logs[0], &logs[1]);
        assert!((load.window_s - 4.0).abs() < 0.05, "{}", load.window_s);
        assert!((load.totals.mean_frame_ms() - 40.0).abs() < 1e-6);
        assert!(load.to_string().contains(" phase=loading "));
        // The play's window holds the play's frames alone.
        assert!((play.totals.mean_frame_ms() - 13.0).abs() < 0.5);
        assert!(play.to_string().contains(" phase=play "));
    }

    #[test]
    fn a_change_of_phase_in_the_first_second_joins_the_new_phase() {
        let mut w = Windows::new();
        // Half a second of the load, then play: not worth a line of its own.
        assert!(tick_through(&mut w, 0..500, 40, Phase::Loading).is_empty());
        let logs = tick_through(&mut w, 500..11_000, 13, Phase::Play);
        assert_eq!(logs.len(), 1);
        assert_eq!(logs[0].phase, Phase::Play);
        assert!(logs[0].window_s > 10.0, "{}", logs[0].window_s);
    }

    #[test]
    fn the_ui_window_closes_with_the_phase_so_the_log_window_takes_all_of_it() {
        let mut w = Windows::new();
        // A load of 2.5 s, whose last half second is the open UI window when the phase changes.
        tick_through(&mut w, 0..2_480, 40, Phase::Loading);
        let (ui, log) = w.tick(2_500 * MS, 1, Phase::Play, || {
            drained_with(Slot::DebugUi, MS)
        });
        let (ui, log) = (
            ui.expect("the UI window closes"),
            log.expect("so does the log's"),
        );
        assert_eq!((ui.phase, log.phase), (Phase::Loading, Phase::Loading));
        // The log window holds every frame of the load: the 61 intervals between 62 ticks, and the
        // interval of the frame the change ended.
        assert_eq!(log.totals.frames, 62);
        assert!(ui.window_s < 1.0, "{}", ui.window_s);
    }

    #[test]
    fn nested_scopes_record_self_time() {
        // The only test that opens scopes, so it has these two slots' counters to itself.
        std::thread::spawn(|| {
            {
                let _outer = scope(Slot::Tail);
                std::thread::sleep(Duration::from_millis(2));
                let _inner = scope(Slot::TailDrain);
                std::thread::sleep(Duration::from_millis(20));
            }
            let outer = &SLOTS[Slot::Tail.index()];
            let inner = &SLOTS[Slot::TailDrain.index()];
            assert_eq!(outer.calls.load(Ordering::Relaxed), 1);
            assert_eq!(inner.calls.load(Ordering::Relaxed), 1);
            let outer_self = outer.self_ns.load(Ordering::Relaxed);
            let inner_self = inner.self_ns.load(Ordering::Relaxed);
            assert!(inner_self >= 20 * MS, "{inner_self}");
            assert!((2 * MS..15 * MS).contains(&outer_self), "{outer_self}");
            // The outer scope's maximum is its whole length, the inner one included.
            assert!(outer.max_ns.load(Ordering::Relaxed) >= outer_self + inner_self);
            // An unmarked thread's time lands in the other-threads buckets by the slots' kinds.
            let other = &BUCKETS[ThreadClass::Other.index()];
            assert!(other[Kind::Wait.index()].load(Ordering::Relaxed) >= inner_self);
            assert!(other[Kind::Mod.index()].load(Ordering::Relaxed) >= outer_self);
        })
        .join()
        .unwrap();
    }

    #[test]
    fn an_interval_is_a_child_of_its_scope() {
        // Spin until the clock has advanced, so every region has a nonzero length whatever the
        // load; the checks are identities between the lengths, which hold at any speed.
        fn tick() {
            let start = Instant::now();
            while start.elapsed() < Duration::from_micros(1) {}
        }

        // The only test that uses these three slots, so it has their counters to itself.
        std::thread::spawn(|| {
            {
                let _outer = scope(Slot::SimTick);
                let head = interval();
                tick();
                {
                    let _inner = scope(Slot::SimOnline);
                    tick();
                }
                head.finish(Slot::SimHead);
                tick();
            }
            let counters = |slot: Slot| {
                let counters = &SLOTS[slot.index()];
                (
                    counters.calls.load(Ordering::Relaxed),
                    counters.self_ns.load(Ordering::Relaxed),
                    counters.max_ns.load(Ordering::Relaxed),
                )
            };
            let (outer_calls, outer_self, outer_total) = counters(Slot::SimTick);
            let (head_calls, head_self, head_total) = counters(Slot::SimHead);
            let (inner_calls, inner_self, inner_total) = counters(Slot::SimOnline);
            assert_eq!((outer_calls, head_calls, inner_calls), (1, 1, 1));
            assert!(inner_self >= 1_000, "{inner_self}");
            assert_eq!(inner_self, inner_total);
            // The interval's own time excludes the scope that closed inside it.
            assert_eq!(head_total, head_self + inner_total);
            // The enclosing scope keeps only the time outside the interval.
            assert_eq!(outer_total, outer_self + head_total);
        })
        .join()
        .unwrap();
    }
}
