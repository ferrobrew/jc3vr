//! The deferred frame tail: a dedicated worker thread that drains the final dispatch, blits the
//! eyes, presents the mirror, and submits the XR frame, so the main thread returns to the next
//! frame's sim tick instead of serializing behind the draw thread and the GPU.
//!
//! The profiler measured the cost of the inline tail as the frame-boundary "GPU idle" bubble
//! (~8.5 ms/frame at 56% GPU utilization): after the last dispatch, the main thread drains the
//! draw thread, blits, submits, and then runs the whole inter-frame relay (sim, engine render
//! update, `xrWaitFrame`) while the GPU has nothing queued. Deferring the tail overlaps the relay
//! with the draw thread's eye-1 walk and the GPU's tail.
//!
//! Synchronization is by construction rather than by flushing:
//!
//! - The [`crate::vr::FrameContext`] in the job holds the VR submit side (`parking_lot` with
//!   `send_guard` makes the guard movable). The next frame blocks on it before it dispatches --
//!   at its `WaitedFrame::begin`, or, in the serial ordering, at the top of its render update -- so
//!   neither the next frame's `xrBeginFrame` nor its dispatches can start before the tail submits.
//!   With the render update overlapped, the next frame's `xrWaitFrame`, view location, and render
//!   update do run alongside the tail; what they publish for the draw task is kept per frame
//!   ([`jc3vr_core::render_frame`]), so the draw the tail drains keeps reading its own frame.
//! - The blit and mirror are recorded on the engine's immediate context under the context mutex
//!   *before* the lock is released, so the next frame's `PostDraw` capture copies cannot overwrite
//!   the eye textures the tail reads.
//! - The worker drains the draw thread itself (CPU-side submission completeness) before recording
//!   the blit, preserving same-context command order for the eyes.
//! - Once drained, the worker issues the frame's marker on the graphics card
//!   ([`crate::vr::blit_timer::FrameMarker`]), whose timing the frame timing's hitch reports carry.
//!
//! The worker must be stopped ([`shutdown`]) before the DLL unloads; a live thread in an unmapped
//! image is a process crash.

use std::{
    sync::{OnceLock, mpsc},
    thread::JoinHandle,
    time::{Duration, Instant},
};

use jc3gi::{cpu_fragment::CpuPrimaryCount, graphics_engine::graphics_engine::GraphicsEngine};
use jc3vr_core::{frame_timing, frame_timing::Slot, thread_role, thread_role::ThreadRole};
use parking_lot::Mutex;
use windows::Win32::{
    Foundation::HANDLE,
    System::Threading::{LeaveCriticalSection, WaitForSingleObject},
};

use crate::{
    stereo::dispatch,
    vr::{FrameContext, blit_timer::FrameMarker, config::VrConfig, pacing, pacing::PacingWindow},
};

/// One deferred frame tail.
pub struct TailJob {
    /// The frame to submit; carries the VR submit side.
    pub frame: FrameContext,
    /// The frame's VR config snapshot (blit gamma, mirror settings).
    pub vr_cfg: VrConfig,
    /// Whether to present the desktop mirror (a VR session is running and the mirror is on).
    pub mirror: bool,
}

enum Message {
    Job(Box<TailJob>),
    Quit,
}

static SENDER: OnceLock<mpsc::Sender<Message>> = OnceLock::new();

/// Emit a VR frame-loop health line about once every [`VR_HEALTH_INTERVAL`]: the mean submitted
/// frame time over the window, the fraction of frames the runtime asked to render, and how the
/// runtime paced them (the display period, how many frames' predicted display time advanced by
/// one, two, or more periods, and how long `xrWaitFrame` blocked; see [`pacing`]). Logs are the
/// only diagnostics a headset playtest has, so this stays cheap and steady rather than per-frame.
pub fn log_vr_frame_health(should_render: bool) {
    let mut health = VR_FRAME_HEALTH.lock();
    let now = Instant::now();
    health.frames += 1;
    if should_render {
        health.rendered += 1;
    }
    let last = *health.last_log.get_or_insert(now);
    let elapsed = now.duration_since(last);
    if elapsed < VR_HEALTH_INTERVAL {
        return;
    }
    let frames = health.frames.max(1);
    let mean_frame_ms = elapsed.as_secs_f32() * 1000.0 / frames as f32;
    let PacingWindow {
        display_period_ms,
        periods_advanced: [one_period, two_periods, more_periods],
        wait_mean_ms,
        wait_max_ms,
    } = pacing::take();
    tracing::info!(
        target: "vr",
        frames,
        rendered = health.rendered,
        mean_frame_ms,
        display_period_ms,
        one_period,
        two_periods,
        more_periods,
        wait_mean_ms,
        wait_max_ms,
        "VR frame-loop health",
    );
    *health = VrFrameHealth {
        last_log: Some(now),
        frames: 0,
        rendered: 0,
    };
}

/// Hands the frame tail to the worker, spawning it on first use. Returns the job back to the
/// caller (to run inline) if the worker is unavailable (shutting down).
pub fn submit(job: Box<TailJob>) -> Result<(), Box<TailJob>> {
    let sender = SENDER.get_or_init(|| {
        let (tx, rx) = mpsc::channel();
        let (exited_tx, exited) = mpsc::channel::<()>();
        let handle = std::thread::Builder::new()
            .name("jc3vr-frame-tail".to_owned())
            .spawn(move || {
                // Dropped when the worker returns or unwinds, which is what `shutdown` waits for.
                let _exited = exited_tx;
                worker(rx);
            })
            .expect("spawning the frame-tail worker");
        *WORKER.lock() = Some(WorkerThread { handle, exited });
        tx
    });
    sender.send(Message::Job(job)).map_err(|e| {
        let Message::Job(job) = e.0 else {
            unreachable!()
        };
        job
    })
}

/// Stops the worker and joins it. Called on shutdown before the hooks are torn down; the in-flight
/// job (if any) finishes first because the channel is drained in order.
///
/// Returns whether the worker exited. **A `false` return means the payload must not unload**: a
/// thread still executing in an image that then unmaps has no return address, so it parks forever
/// holding whatever locks it took, and the process wedges with no runnable threads and nothing in
/// the log. That failure was observed after the tail timed out draining the draw dispatch signal,
/// and it is unrecoverable -- there is no thread left able to resolve it. Waiting longer is strictly
/// better than unloading underneath a live thread.
#[must_use = "a tail that did not stop means the payload must stay mapped"]
pub fn shutdown() -> bool {
    let Some(sender) = SENDER.get() else {
        return true; // never spawned
    };
    let _ = sender.send(Message::Quit);
    let Some(WorkerThread { handle, exited }) = WORKER.lock().take() else {
        return true; // already joined
    };
    // The standard join has no timeout, so wait for the worker's exit signal first and join only a
    // thread that is already returning.
    if let Err(mpsc::RecvTimeoutError::Timeout) = exited.recv_timeout(SHUTDOWN_BUDGET) {
        tracing::error!(
            target: "vr",
            "the frame-tail worker did not stop within {} s; leaving the payload mapped rather than \
             unmapping under a live thread",
            SHUTDOWN_BUDGET.as_secs(),
        );
        return false;
    }
    if handle.join().is_err() {
        tracing::error!(target: "vr", "the frame-tail worker panicked; it has exited");
    }
    true
}

/// How long [`shutdown`] waits for the worker. Generous on purpose: the tail can be mid-submit
/// against a compositor that is itself pacing, and the cost of waiting too long is a slow eject,
/// while the cost of waiting too little is an unrecoverable wedge.
const SHUTDOWN_BUDGET: Duration = Duration::from_secs(5);

/// The worker's handle and the receiver its exit closes.
struct WorkerThread {
    handle: JoinHandle<()>,
    exited: mpsc::Receiver<()>,
}

static WORKER: Mutex<Option<WorkerThread>> = Mutex::new(None);

fn worker(rx: mpsc::Receiver<Message>) {
    thread_role::mark_thread(ThreadRole::FrameTail);
    #[cfg(feature = "profiler")]
    jc3vr_core::profiler::label_thread("tail");
    while let Ok(message) = rx.recv() {
        match message {
            Message::Job(job) => run_tail(*job),
            Message::Quit => break,
        }
    }
}

/// How long the tail waits on any one draw-completion signal before proceeding anyway. A stuck
/// draw thread has already lost the frame; proceeding lets the submit release the VR lock rather
/// than wedging the whole loop behind it.
const DRAIN_TIMEOUT: Duration = Duration::from_millis(500);

/// Spin-waits `signal` non-zero with a yield per iteration, giving up at `deadline`.
///
/// # Safety
/// `signal` must point to a live `u32` for the duration of the poll.
unsafe fn poll_signal(signal: *const u32, deadline: Instant, what: &str) {
    while unsafe { std::ptr::read_volatile(signal) } == 0 {
        if Instant::now() > deadline {
            tracing::warn!(target: "vr", "the frame tail timed out draining the {what} signal");
            return;
        }
        std::thread::yield_now();
    }
}

fn run_tail(job: TailJob) {
    #[cfg(feature = "profiler")]
    puffin::profile_scope!("Frame tail");
    let _timing = frame_timing::scope(Slot::Tail);

    // Drain the draw thread (CPU submission completeness) so the blit records after the last
    // eye's commands on the immediate context.
    //
    // Deliberately NOT `WaitForCPUDrawToFinish` + `drain_draw_thread_fragment`: both funnel into
    // `CpuFragmentWaitUntilSignalIsNonZero`, whose wait loop is *work-stealing* -- it pops queued
    // fragments and runs them on the calling thread. This thread is not registered with the
    // fragment system, so executing engine jobs here faults instantly (the first tail-defer
    // crash). Instead, observe the same completion state directly: poll the outstanding
    // fragment's signal, wait the finished event, and poll the draw-dispatch work signal.
    // SAFETY: reads the live graphics-engine singleton's fields; no engine code runs.
    unsafe {
        if let Some(ge) = GraphicsEngine::get() {
            #[cfg(feature = "profiler")]
            puffin::profile_scope!("WaitForCPUDraw + drain (tail)");
            let _timing = frame_timing::scope(Slot::TailDrain);
            let deadline = Instant::now() + DRAIN_TIMEOUT;

            let fragment_signal = ge.m_DrawFragmentSignal;
            if !fragment_signal.is_null() {
                poll_signal(fragment_signal, deadline, "draw fragment");
            }
            if !ge.m_CPUDrawFinished && !ge.m_CPUFinishedDrawingEvent.is_null() {
                WaitForSingleObject(
                    HANDLE(ge.m_CPUFinishedDrawingEvent),
                    DRAIN_TIMEOUT.as_millis() as u32,
                );
            }
            if CpuPrimaryCount() > 1 {
                poll_signal(
                    &raw const ge.m_DrawThreadWorkSignal,
                    deadline,
                    "draw dispatch",
                );
            }
        }
    }

    // The final dispatch is now fully drained, so the per-dispatch stereo state it read is no
    // longer live: reset it here rather than on the main thread, which would race the in-flight
    // eye-1 render (freezing the right eye -- see the deferred-reset note in `game_update_render`).
    dispatch::reset_dispatch_state();

    mark_gpu_frame();

    // Mirror before the submit: both must be recorded before the submit side is released, and
    // the submit releasing it is what keeps the next frame off the capture textures. The
    // flat overlay was rendered into its texture on the last dispatch's post-draw, which the drain
    // above waited for, so the mirror only composites it -- safe off-thread.
    if job.mirror {
        #[cfg(feature = "profiler")]
        puffin::profile_scope!("Desktop mirror (tail)");
        let _timing = frame_timing::scope(Slot::Mirror);
        crate::vr::present_mirror(job.vr_cfg.mirror_view);
    }

    let should_render = job.frame.should_render();
    {
        #[cfg(feature = "profiler")]
        puffin::profile_scope!("VR present + submit (tail)");
        let _timing = frame_timing::scope(Slot::Submit);
        crate::vr::present_and_submit(job.frame);
    }
    log_vr_frame_health(should_render);
}

/// Issue the frame's marker on the graphics card, now that every command of the frame is
/// submitted, so a hitch report can say how long the card took over it and how many frames it had
/// queued ([`FrameMarker`]).
fn mark_gpu_frame() {
    // SAFETY: reads the live graphics-engine singleton's device and context pointers.
    let Some((device, context)) = (unsafe {
        GraphicsEngine::get().and_then(|ge| {
            let device = ge.m_Device.as_ref()?;
            Some((device, device.m_Context.as_ref()?))
        })
    }) else {
        return;
    };
    // SAFETY: the engine's context and its mutex are live for the session; the section is entered
    // here and left below, and the marker's queries belong to the device that owns the context.
    unsafe {
        frame_timing::enter_critical_section(context.m_Mutex, Slot::TailMark);
        FRAME_MARKER
            .lock()
            .mark(&device.m_Device, &context.m_Context);
        LeaveCriticalSection(context.m_Mutex);
    }
}

/// The frame markers, used by the frame tail alone.
static FRAME_MARKER: Mutex<FrameMarker> = Mutex::new(FrameMarker::new());

/// Rolling counters for [`log_vr_frame_health`].
struct VrFrameHealth {
    last_log: Option<Instant>,
    frames: u32,
    rendered: u32,
}

static VR_FRAME_HEALTH: Mutex<VrFrameHealth> = Mutex::new(VrFrameHealth {
    last_log: None,
    frames: 0,
    rendered: 0,
});

/// How often [`log_vr_frame_health`] emits a health line.
const VR_HEALTH_INTERVAL: Duration = Duration::from_secs(5);
