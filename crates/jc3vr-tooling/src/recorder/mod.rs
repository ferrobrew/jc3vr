//! The session recorder's video half: a take's per-frame sidecar and the eye views encoded into the
//! take's folder inside the game process.
//!
//! ## What records what
//!
//! With the in-process encoder (`in-process-recording`, a default feature of the payload) the video
//! writer owns a static FFmpeg encoder (`encoder`) and writes H.264 with AAC audio in Matroska. On
//! the render thread, once both eyes of a frame are final, [`capture_frame`] draws them side by side
//! into one planar-YUV frame on the GPU, each eye scaled to the configured width with its aspect
//! kept (`layout`, `convert`), and reads the frame back through a staging ring without stalling.
//! The frame size is fixed once the eye views' size has settled (`settle`), so a take that starts
//! as the VR session does is not fixed at the flatscreen size; a later size change is fitted into
//! the fixed frame with black bars. The take's video writer (`stream`) encodes the frames as they
//! arrive, paced to a constant rate by the display's predicted time or else the wall clock
//! (`pacing`), with audio from WASAPI loopback (`audio`).
//!
//! The payload writes the take's sidecar, `frames.jsonl`: one line per rendered frame with the wall
//! clock, the engine's game time, and the located HMD views, plus lines for take markers ([`mark`]).
//! The encoder writes `stream.json` beside it with the wall-clock time of the video's first frame,
//! which is what lines the two up.
//!
//! ## Threads and shutdown
//!
//! Each take has one thread (`take`) that writes the sidecar and owns the video writer, which
//! encodes the frames. Active and finishing takes share a bounded owner; completed threads are
//! joined before their slots are reused. [`shutdown`] waits for every retained thread and keeps the
//! DLL mapped if any has not exited.

use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use jc3vr_core::{config::ConfigSlot, session::CaptureFolder};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use windows::Win32::Graphics::Direct3D11::{ID3D11Device, ID3D11DeviceContext, ID3D11Texture2D};

use crate::{
    director::markers::Marker,
    recorder::{
        convert::{Converter, Readback, texture_size},
        layout::{
            DEFAULT_EYE_WIDTH, EyeSizes, PixelBudget, StreamLayout, clamp_eye_width, size_label,
        },
        owners::{Completion, Takes},
        pacing::{Backlog, DisplayPacer, Pacer, Repeats, whole_periods},
        settle::{FormatGate, Settle},
        stream::{FrameStamp, QueueError, VideoChannel, VideoFrame},
        take::{FrameRecord, PanelSample, PoseSample, Record, Take, TakeRequest},
    },
    tuning::TOOLING,
};

#[cfg(feature = "static-ffmpeg")]
mod audio;
mod convert;
#[cfg(feature = "static-ffmpeg")]
mod encoder;
pub(crate) mod layout;
mod owners;
mod pacing;
pub mod session_recording;
mod settle;
mod stream;
mod take;

pub(crate) use crate::recorder::layout::VideoFormat;
pub use crate::recorder::layout::{Arrangement, MAX_EYE_WIDTH, MIN_EYE_WIDTH};

/// The video recorder's settings, at `recorder` in the settings file; the payload binds the slot at
/// startup.
pub static RECORDER_CONFIG: ConfigSlot<RecorderConfig> = ConfigSlot::new("recorder");

/// The recorder's settings. Read at the start of a recording; changes apply to the next one.
#[derive(Clone, Serialize, Deserialize)]
pub struct RecorderConfig {
    /// The width each eye is scaled to in the encoded frame, keeping its aspect.
    pub eye_width: u32,
    /// How the two eyes share the encoded frame.
    pub arrangement: Arrangement,
    /// Encode at the headset display's refresh rate, the rate the game renders at in VR. Without a
    /// VR session when the take fixes its format, [`frame_rate`](Self::frame_rate) applies.
    pub follow_display: bool,
    /// The encoded frame rate when the take does not follow the display, held by the wall clock
    /// whatever the game renders at.
    pub frame_rate: u32,
}
impl RecorderConfig {
    pub const fn new() -> Self {
        Self {
            eye_width: DEFAULT_EYE_WIDTH,
            arrangement: Arrangement::SideBySide,
            follow_display: true,
            frame_rate: DEFAULT_FRAME_RATE,
        }
    }
}

impl Default for RecorderConfig {
    fn default() -> Self {
        Self::new()
    }
}

/// A live snapshot of the recorder for the debug tab.
#[derive(Clone, Debug)]
pub struct Status {
    pub recording: bool,
    /// The encoder's state for the running take, or `None` when none runs.
    pub capture: Option<Capture>,
    /// The sidecar lines the running take has written.
    pub lines: u32,
    /// The last take's error, if the encoder or the sidecar failed.
    pub error: Option<String>,
    /// The session-relative folder of the current or last recording.
    pub folder: Option<String>,
    /// The running take's encoded video.
    pub video: Option<VideoStatus>,
}

/// A take's state for the debug UI.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct VideoStatus {
    /// The frame size, once the eye views' size has settled and fixed it.
    pub size: Option<(u32, u32)>,
    /// The encoded frame rate, once it is known: a take that follows the display learns it as the
    /// format is fixed.
    pub frame_rate: Option<u32>,
    pub arrangement: Arrangement,
    /// Fresh images queued to the writer.
    pub captured: u32,
    /// Video frames written, fresh and repeated.
    pub written: u32,
    /// Stream frames that repeat the previous image.
    pub repeated: u32,
    /// Frames the writer's queue could not take, or the writer could not send.
    pub dropped: u32,
    /// Stream frames given up because the encoder fell more than a second behind.
    pub given_up: u32,
    /// Frames waiting in the writer's queue.
    pub queued: u32,
}

/// What the encoder reported when it opened.
#[derive(Clone, Debug, PartialEq)]
pub struct Capture {
    /// The video file's path.
    pub file: String,
    /// The wall-clock time of the video's first frame, once it is written.
    pub video_start_unix_ms: Option<f64>,
    /// The video encoder.
    pub encoder: Option<String>,
    /// What the audio comes from, or why it records none.
    pub audio: Option<String>,
}

/// Start a recording whose folder is stamped `stamp`, so a session recording's tracking half lands
/// in the same folder. Any thread. A no-op while one runs.
pub(crate) fn start_stamped(stamp: &str) {
    if is_recording() || jc3vr_core::is_shutting_down() {
        return;
    }
    let cfg = RECORDER_CONFIG.lock().clone();
    let mut state = STATE.lock();
    state.reap();
    if state.recording {
        return;
    }
    let folder = CaptureFolder::Recording
        .relative(stamp)
        .display()
        .to_string();
    let spawn = || {
        Take::spawn(TakeRequest {
            stamp: stamp.to_owned(),
            folder: jc3vr_core::session::capture_folder(CaptureFolder::Recording, stamp)?,
        })
    };
    let (completions, result) = state.takes.start(folder.clone(), spawn);
    state.report(completions);
    match result {
        Ok(()) => {
            state.recording = true;
            state.folder = Some(folder.clone());
            state.error = None;
            state.frame_index = 0;
            state.stream = Some(StreamSettings {
                eye_width: cfg.eye_width,
                arrangement: cfg.arrangement,
                follow_display: cfg.follow_display,
                frame_rate: cfg.frame_rate.clamp(MIN_FRAME_RATE, MAX_FRAME_RATE),
            });
            RECORDING.store(true, Ordering::Release);
            tracing::info!(
                "recorder: encoding the eye views to {folder}, up to {} wide each, {:?}, at {}",
                cfg.eye_width,
                cfg.arrangement,
                if cfg.follow_display {
                    format!("the display's rate ({} fps without one)", cfg.frame_rate)
                } else {
                    format!("{} fps", cfg.frame_rate)
                }
            );
        }
        Err(e) => {
            state.error = Some(format!("{e:#}"));
            tracing::error!("recorder: could not start: {e:#}");
        }
    }
}

/// Stop the recording, if any. Any thread. The take's thread flushes the sidecar and finishes the
/// video file.
pub fn stop() {
    let mut state = STATE.lock();
    state.reap();
    if !state.recording {
        return;
    }
    RECORDING.store(false, Ordering::Release);
    state.recording = false;
    if let Some(video) = state.takes.active().and_then(Take::video) {
        let stats = video.stats();
        tracing::info!(
            "recorder: the encoder wrote {} frames ({} repeated: {}) from {} captured, with {} \
             rendered frames not captured; {} dropped, {} given up",
            stats.written.load(Ordering::Relaxed),
            stats.repeated.load(Ordering::Relaxed),
            stats.repeats().describe(),
            stats.captured.load(Ordering::Relaxed),
            stats.skipped.load(Ordering::Relaxed),
            stats.dropped.load(Ordering::Relaxed),
            stats.given_up.load(Ordering::Relaxed),
        );
    }
    state.takes.stop();
    tracing::info!("recorder: stopped after {} frames", state.frame_index);
}

/// Put a take marker into the running recording's sidecar, before the next rendered frame. Any
/// thread. Hands the marker back when no recording is running (or its take is finishing), so the
/// caller can record it elsewhere.
pub fn mark(marker: Marker) -> Result<(), Marker> {
    let state = STATE.lock();
    let Some(take) = state.takes.active().filter(|_| state.recording) else {
        return Err(marker);
    };
    take.send(Record::Marker {
        frame: state.frame_index,
        marker,
    })
    .map_err(|record| match record {
        Record::Marker { marker, .. } => marker,
        _ => unreachable!("recorder: a refused marker comes back as a marker"),
    })
}

/// Whether a recording is running. Cheap; read from the render thread each frame.
pub fn is_recording() -> bool {
    RECORDING.load(Ordering::Acquire)
}

/// Whether a running take streams the eye views, so both eyes' captures must be copied every frame
/// even where the eyes go straight to the headset. Cheap; read from the render thread each frame.
pub fn wants_eye_captures() -> bool {
    is_recording()
}

/// The live status for the debug tab.
pub fn status() -> Status {
    let mut state = STATE.lock();
    state.reap();
    let active = state.takes.active().filter(|_| state.recording);
    let video = active
        .and_then(Take::video)
        .zip(state.stream)
        .map(|(channel, settings)| video_status(channel, settings));
    Status {
        recording: state.recording,
        capture: active.and_then(Take::capture),
        lines: active.map_or(0, Take::lines),
        error: active.and_then(Take::error).or_else(|| state.error.clone()),
        folder: state.folder.clone(),
        video,
    }
}

/// Note a rendered frame, from `render_engine_post_draw` on the frame's last near dispatch, when
/// every eye image of the frame is final. Returns the frame's take ordinal, which a take's
/// [`capture_frame`] tags its image with. A no-op unless recording.
pub fn frame_rendered() -> Option<u32> {
    if !is_recording() {
        return None;
    }
    let unix_ms = jiff::Timestamp::now().as_millisecond();
    // SAFETY: a read of the clock singleton's counters, which the render thread only reads.
    let game_run_time_us = unsafe { jc3gi::clock::Clock::get().map(|c| c.m_GameRunTimeMicro) };
    let views = jc3vr_view::vr::capture_views();
    let mut state = STATE.lock();
    let frame = state.frame_index;
    let take = state.takes.active().filter(|_| state.recording)?;
    let sent = take.send(Record::Frame(Box::new(FrameRecord {
        frame,
        unix_ms,
        game_run_time_us,
        views,
        timing: jc3vr_core::frame_timing::last_breakdown(),
        camera: render_camera(),
        panel: room_panel(),
    })));
    if sent.is_ok() {
        state.frame_index = frame.saturating_add(1);
        Some(frame)
    } else {
        drop(state);
        fail("the take thread has exited".to_owned());
        None
    }
}

/// The render camera's pose outside play, where the game's camera and the loading view's differ
/// from the headset's, so a swing shows in the sidecar before the tracking recording exists. In
/// play the tracking recording's controller state carries it.
fn render_camera() -> Option<PoseSample> {
    if jc3vr_core::hooks::in_gameplay() {
        return None;
    }
    let camera = jc3vr_view::hud::panel::rendered_camera()?;
    Some(PoseSample {
        position: camera.head.position.to_array(),
        orientation: camera.head.orientation.to_array(),
    })
}

/// Where the room panel stands, while the full-screen UI is held in the room.
fn room_panel() -> Option<PanelSample> {
    let panel = jc3vr_view::vr::room_panel::frame()?;
    Some(PanelSample {
        center: panel.center.to_array(),
        orientation: panel.rotation.to_array(),
        size_m: panel.size_m.to_array(),
        opacity: panel.opacity,
    })
}

/// The render thread's half of a take, called from `render_engine_post_draw` right after
/// [`frame_rendered`] on the frame's last near dispatch, when both eyes' captures hold the frame,
/// under the engine's context critical section. `frame` is the ordinal [`frame_rendered`] returned,
/// or `None` outside a take. Until the eye views' size settles, only watches it; then fixes the
/// take's format, and from there draws both eyes into the encoded frame when the pacing says one
/// is due, and queues the frame read back from an earlier capture. A no-op unless a take runs;
/// releases the GPU resources once none does.
///
/// # Safety
/// `device` and `context` must be the live engine device and immediate context, and `eyes` live
/// textures on that device whose GPU writes for this frame are submitted.
pub unsafe fn capture_frame(
    device: &ID3D11Device,
    context: &ID3D11DeviceContext,
    eyes: [&ID3D11Texture2D; 2],
    frame: Option<u32>,
) {
    let active = frame.and_then(|frame| {
        let state = STATE.lock();
        let channel = state
            .takes
            .active()
            .filter(|_| state.recording)
            .and_then(Take::video)
            .cloned()?;
        Some((channel, state.stream?, frame))
    });
    // `fail` takes only the state lock, so holding this one across it cannot deadlock.
    let mut guard = CAPTURE.lock();
    let Some((channel, settings, frame)) = active else {
        // Release the GPU resources on the thread that made them.
        guard.take();
        return;
    };
    let state = match guard.take() {
        Some(state) if Arc::ptr_eq(state.channel(), &channel) => state,
        _ => TakeCapture::Settling {
            channel,
            gate: format_gate(),
        },
    };
    let mut capture = match state {
        TakeCapture::Streaming(capture) => capture,
        TakeCapture::Settling { channel, mut gate } => {
            let sizes = eyes.map(texture_size);
            let resolution = jc3vr_view::vr::resolution_progress();
            match gate.observe(Instant::now(), sizes, resolution.settled()) {
                Settle::Waiting => {
                    *guard = Some(TakeCapture::Settling { channel, gate });
                    return;
                }
                Settle::Settled { waited } => tracing::info!(
                    "recorder: the eye views settled at {} after {:.2} s",
                    size_label(sizes),
                    waited.as_secs_f32()
                ),
                Settle::TimedOut { waited } => tracing::warn!(
                    "recorder: the eye views had not settled after {:.2} s (the native-resolution \
                     driver {}); fixing the frame for their {} and fitting any later size into it",
                    waited.as_secs_f32(),
                    if resolution.settled() {
                        "settled, but the size kept changing"
                    } else {
                        "still resizing"
                    },
                    size_label(sizes)
                ),
            }
            match StreamCapture::new(device, eyes, sizes, channel, settings) {
                Ok(built) => Box::new(built),
                Err(error) => {
                    fail(format!("could not set up the eye-view capture: {error:#}"));
                    return;
                }
            }
        }
    };
    // SAFETY: forwarded from the caller's contract.
    let result = unsafe { capture.capture(device, context, eyes, frame) };
    *guard = Some(TakeCapture::Streaming(capture));
    if let Err(error) = result {
        fail(format!("the eye-view capture failed: {error:#}"));
    }
}

/// Release the eye-view capture's GPU resources once no take runs. Render thread, from
/// the post-draw on frames that do not capture.
pub fn release_capture() {
    if !wants_eye_captures() {
        CAPTURE.lock().take();
    }
}

/// Stop the recording and wait for the take's thread to exit, for eject. Returns whether every take
/// thread is confirmed stopped; `false` means the payload must stay mapped (see
/// `jc3vr_render::image_writer::shutdown`).
#[must_use = "a take thread that did not finish means the payload must stay mapped"]
pub fn shutdown() -> bool {
    stop();
    let mut state = STATE.lock();
    let result = state.takes.shutdown(SHUTDOWN_BUDGET);
    state.report(result.completions);
    if !result.stopped {
        tracing::error!(
            "recorder: take threads have not exited; leaving the payload mapped rather than \
             unmapping under a live thread"
        );
    }
    result.stopped
}

/// The default encoded frame rate when a take does not follow the display.
pub(crate) const DEFAULT_FRAME_RATE: u32 = 30;
/// The slowest encoded frame rate the config accepts.
pub const MIN_FRAME_RATE: u32 = 10;
/// The fastest encoded frame rate, set or followed from the display.
pub const MAX_FRAME_RATE: u32 = 144;

/// How long eject waits for the take's thread to finish encoding and exit.
const SHUTDOWN_BUDGET: Duration = Duration::from_secs(10);

static RECORDING: AtomicBool = AtomicBool::new(false);

/// A take's frame settings, fixed at its start.
#[derive(Clone, Copy, Debug)]
struct StreamSettings {
    eye_width: u32,
    arrangement: Arrangement,
    follow_display: bool,
    frame_rate: u32,
}

impl StreamSettings {
    /// The take's frame rate once its format is fixed: the display's, from its refresh `period`,
    /// when the take follows the display and a session reports one, and the set rate otherwise.
    fn resolve_rate(self, period: Option<Duration>) -> u32 {
        period
            .filter(|_| self.follow_display)
            .map(|period| (1.0 / period.as_secs_f64()).round() as u32)
            .unwrap_or(self.frame_rate)
            .clamp(MIN_FRAME_RATE, MAX_FRAME_RATE)
    }

    /// The frame rate before the format is fixed, when it is already known.
    fn known_rate(self) -> Option<u32> {
        (!self.follow_display).then_some(self.frame_rate)
    }
}

fn video_status(channel: &VideoChannel, settings: StreamSettings) -> VideoStatus {
    let stats = channel.stats();
    let format = channel.format();
    VideoStatus {
        size: format.map(|format| (format.layout.width, format.layout.height)),
        frame_rate: format.map_or(settings.known_rate(), |format| Some(format.frame_rate)),
        arrangement: settings.arrangement,
        captured: stats.captured.load(Ordering::Relaxed),
        written: stats.written.load(Ordering::Relaxed),
        repeated: stats.repeated.load(Ordering::Relaxed),
        dropped: stats.dropped.load(Ordering::Relaxed),
        given_up: stats.given_up.load(Ordering::Relaxed),
        queued: stats.queued.load(Ordering::Relaxed),
    }
}

/// A take's render-thread state: waiting for its format, then streaming.
enum TakeCapture {
    /// The format is not fixed yet; the gate watches the eye views' size.
    Settling {
        channel: Arc<VideoChannel>,
        gate: FormatGate,
    },
    /// The format is fixed and published.
    Streaming(Box<StreamCapture>),
}

impl TakeCapture {
    /// The take's video channel, which identifies the take.
    fn channel(&self) -> &Arc<VideoChannel> {
        match self {
            Self::Settling { channel, .. } => channel,
            Self::Streaming(capture) => &capture.channel,
        }
    }
}

/// A new take's format gate, from the recording tuning.
fn format_gate() -> FormatGate {
    let tuning = TOOLING.get().recording;
    FormatGate::new(
        Duration::from_secs_f32(tuning.format_settle_s),
        Duration::from_secs_f32(tuning.format_settle_timeout_s),
    )
}

/// A take's streaming state: the converter built for its layout, and its pacing.
struct StreamCapture {
    channel: Arc<VideoChannel>,
    converter: Converter,
    frame_rate: u32,
    /// Whether the take paces on the display's predicted time (see [`crate::recorder::pacing`]):
    /// it follows the display, and a session reported the display's period when its format was
    /// fixed. Otherwise, and for a frame with no display time, the wall clock paces it.
    on_display: bool,
    display_pacer: DisplayPacer,
    pacer: Pacer,
    backlog: Backlog,
    /// When the stream's first frame was due, once the encoder is ready for frames.
    origin: Option<Instant>,
    /// When the last frame came to be captured, which tells a slow frame from the clock's phase
    /// when the wall clock paces.
    last_frame: Option<Instant>,
}

impl StreamCapture {
    /// Build the converter for the eyes' settled `sizes` and publish the frame format, which the
    /// writer waits for before it opens the encoder. The layout follows the left eye; a right eye
    /// of another size is fitted into its rectangle. The rate follows the display when the take
    /// does and a session runs, and the eye width is narrowed to keep the encoder within the
    /// recording tuning's pixel budget at that rate.
    fn new(
        device: &ID3D11Device,
        eyes: [&ID3D11Texture2D; 2],
        sizes: EyeSizes,
        channel: Arc<VideoChannel>,
        settings: StreamSettings,
    ) -> anyhow::Result<Self> {
        let (width, height) = sizes[0];
        let display_period = jc3vr_view::vr::display_period();
        let frame_rate = settings.resolve_rate(display_period);
        let budget = PixelBudget {
            frame_rate,
            pixels_per_second: f64::from(TOOLING.get().recording.encoder_pixel_rate_mpx) * 1e6,
        };
        let layout = StreamLayout::within_budget(
            width,
            height,
            settings.eye_width,
            settings.arrangement,
            budget,
        )?;
        let converter = Converter::new(device, eyes, layout, sizes)?;
        tracing::info!(
            "recorder: streaming {}x{} at {} fps ({:?}) from {} eyes, {} wide each{}",
            layout.width,
            layout.height,
            frame_rate,
            layout.arrangement,
            size_label(sizes),
            layout.eyes[0].width,
            if layout.eyes[0].width < clamp_eye_width(settings.eye_width) {
                format!(
                    " (narrowed from {} to keep the encoder within its budget)",
                    settings.eye_width
                )
            } else {
                String::new()
            }
        );
        let on_display = settings.follow_display && display_period.is_some();
        tracing::info!(
            "recorder: pacing the stream on {}",
            if on_display {
                "the display's predicted time: one stream frame for each display period"
            } else {
                "the wall clock"
            }
        );
        channel.publish(VideoFormat { layout, frame_rate });
        Ok(Self {
            channel,
            converter,
            frame_rate,
            on_display,
            display_pacer: DisplayPacer::new(),
            pacer: Pacer::new(frame_rate),
            backlog: Backlog::new(frame_rate),
            origin: None,
            last_frame: None,
        })
    }

    /// # Safety
    /// As [`capture_frame`].
    unsafe fn capture(
        &mut self,
        device: &ID3D11Device,
        context: &ID3D11DeviceContext,
        eyes: [&ID3D11Texture2D; 2],
        frame: u32,
    ) -> anyhow::Result<()> {
        // Frames converted before the encoder is ready would only be dropped.
        if !self.channel.streaming() {
            return Ok(());
        }
        let now = Instant::now();
        let origin = *self.origin.get_or_insert(now);
        let (due, slow) = self.due(now - origin, now);
        let stats = self.channel.stats();
        if due == 0 {
            stats.skipped.fetch_add(1, Ordering::Relaxed);
            return Ok(());
        }
        let mut buffer = self
            .channel
            .take_buffer(self.converter.layout().frame_len());
        let stamp = FrameStamp {
            frame,
            unix_ms: jiff::Timestamp::now().as_millisecond(),
        };
        // SAFETY: forwarded from the caller's contract.
        let readback = unsafe {
            self.converter
                .convert(device, context, eyes, &mut buffer, stamp)?
        };
        let image = match readback {
            Readback::Fresh(source) => Some((buffer, source)),
            Readback::Priming | Readback::Pending => {
                self.channel.recycle(buffer);
                None
            }
        };
        let fresh = u32::from(image.is_some());
        let message = VideoFrame {
            repeats: Repeats {
                backlog: self.backlog.take(),
                ..Repeats::of_frame(due, fresh, slow)
            },
            image,
        };
        let frames = message.repeats.total() + fresh;
        match self.channel.send(message) {
            Ok(()) => {
                stats.captured.fetch_add(fresh, Ordering::Relaxed);
            }
            Err(QueueError::Full(refused)) => {
                if let Some((buffer, _)) = refused.image {
                    self.channel.recycle(buffer);
                }
                stats.dropped.fetch_add(1, Ordering::Relaxed);
                let given_up = self.backlog.owe(frames);
                if given_up > 0 {
                    let total = stats.given_up.fetch_add(given_up, Ordering::Relaxed) + given_up;
                    // Once a second of video at most: the backlog stays at its limit until the
                    // encoder catches up.
                    if total / self.frame_rate != (total - given_up) / self.frame_rate {
                        tracing::warn!(
                            "recorder: the encoder is more than a second behind; {total} stream \
                             frames given up so far, so the video runs short of the take"
                        );
                    }
                }
            }
            Err(QueueError::Closed) => anyhow::bail!("the video writer has exited"),
        }
        Ok(())
    }

    /// How many stream frames this frame is due, and whether it came a stream period or more
    /// late (so that its extra frames are a missed period and not the clock's phase).
    ///
    /// The wall clock's count advances on every frame, whoever paces it, so that a frame it paces
    /// after a run the display paced owes only the time since the frame before.
    fn due(&mut self, elapsed: Duration, now: Instant) -> (u32, bool) {
        let by_clock = self.pacer.due(elapsed);
        let since_last = self.last_frame.replace(now).map(|last| now - last);
        let display = self.on_display.then(display_clock).flatten();
        match display {
            Some((display_ns, period_ns)) => {
                let due = self.display_pacer.due(display_ns, period_ns);
                (due, due >= 2)
            }
            None => {
                self.display_pacer.restart();
                let period_ns = 1_000_000_000 / i64::from(self.frame_rate);
                let slow = since_last.is_some_and(|since| {
                    let since_ns = i64::try_from(since.as_nanos()).unwrap_or(i64::MAX);
                    whole_periods(since_ns, period_ns) >= 2
                });
                (by_clock, slow)
            }
        }
    }
}

/// The frame in flight's predicted display time and the display's period, nanoseconds, while the
/// session renders VR frames.
fn display_clock() -> Option<(i64, i64)> {
    let views = jc3vr_view::vr::capture_views()?;
    let period = jc3vr_view::vr::display_period()?;
    Some((
        views.predicted_display_time_ns,
        i64::try_from(period.as_nanos()).ok()?,
    ))
}

/// The take's render-thread state, created on the first captured frame and released on the render
/// thread once no take runs.
static CAPTURE: Mutex<Option<TakeCapture>> = Mutex::new(None);

struct State {
    recording: bool,
    takes: Takes,
    frame_index: u32,
    /// The running take's frame settings.
    stream: Option<StreamSettings>,
    error: Option<String>,
    folder: Option<String>,
}

impl State {
    fn reap(&mut self) {
        let completions = self.takes.reap();
        self.report(completions);
    }

    fn report(&mut self, completions: Vec<Completion>) {
        for completion in completions {
            if self.folder.as_ref() == Some(&completion.folder) && completion.error.is_some() {
                self.error = completion.error;
            }
        }
    }
}

static STATE: Mutex<State> = Mutex::new(State {
    recording: false,
    takes: Takes::new(),
    frame_index: 0,
    stream: None,
    error: None,
    folder: None,
});

/// Stop the recording on an error, recording it for the debug tab.
fn fail(message: String) {
    tracing::error!("recorder: {message}; stopping");
    STATE.lock().error = Some(format!("recorder: {message}"));
    stop();
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;
    use test_case::test_case;

    use super::*;

    fn settings(follow_display: bool) -> StreamSettings {
        StreamSettings {
            eye_width: DEFAULT_EYE_WIDTH,
            arrangement: Arrangement::SideBySide,
            follow_display,
            frame_rate: DEFAULT_FRAME_RATE,
        }
    }

    #[test_case(true, Some(Duration::from_nanos(13_333_333)), 75 ; "a 75 Hz display")]
    #[test_case(true, Some(Duration::from_nanos(11_111_111)), 90 ; "a 90 Hz display")]
    #[test_case(true, Some(Duration::from_nanos(4_166_667)), MAX_FRAME_RATE ; "a 240 Hz display is capped")]
    #[test_case(true, None, DEFAULT_FRAME_RATE ; "no session takes the set rate")]
    #[test_case(false, Some(Duration::from_nanos(13_333_333)), DEFAULT_FRAME_RATE ; "not following takes the set rate")]
    fn the_rate_follows_the_display_when_asked(
        follow_display: bool,
        period: Option<Duration>,
        expected: u32,
    ) {
        assert_eq!(settings(follow_display).resolve_rate(period), expected);
    }

    #[test]
    fn a_take_that_follows_the_display_knows_its_rate_only_once_fixed() {
        assert_eq!(settings(true).known_rate(), None);
        assert_eq!(settings(false).known_rate(), Some(DEFAULT_FRAME_RATE));
    }
}
