//! One take's thread: the per-frame sidecar and the video writer.
//!
//! The thread owns `frames.jsonl` in the take's folder and appends one JSON line per [`Record`] in
//! the order the records were sent, so take markers land between the frames they fall between. It
//! also owns the video writer ([`crate::recorder::stream`]), which encodes the eye-view frames into
//! `video.mkv`. When the recorder drops the record channel the thread flushes the sidecar, finishes
//! the video file, and exits.

use std::{
    fs::File,
    io::{BufWriter, Write},
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
        mpsc::{self, Receiver, RecvTimeoutError, Sender},
    },
    thread::JoinHandle,
    time::Duration,
};

use anyhow::Context as _;
use jc3vr_core::{
    frame_timing::{FrameBreakdown, Kind},
    session::RecordingFile,
};
use jc3vr_view::vr::{CaptureEyeView, CaptureViews};
use parking_lot::Mutex;
use serde::Serialize;

use crate::{
    director::markers::Marker,
    recorder::{
        Capture,
        stream::{VideoChannel, Writer},
    },
};

/// What a take's thread needs at spawn.
pub(crate) struct TakeRequest {
    /// The take's stamp, which names its folder.
    pub(crate) stamp: String,
    /// The take's folder as the payload opens it.
    pub(crate) folder: PathBuf,
}

/// One sidecar line.
pub(crate) enum Record {
    /// A rendered frame. Boxed, since it carries both eyes' views.
    Frame(Box<FrameRecord>),
    /// A take marker, before frame `frame`.
    Marker { frame: u32, marker: Marker },
}

/// What the render thread knows about a frame when it finishes rendering.
#[derive(Clone, Copy, Debug)]
pub(crate) struct FrameRecord {
    /// The take's frame ordinal, from zero.
    pub(crate) frame: u32,
    pub(crate) unix_ms: i64,
    pub(crate) game_run_time_us: Option<u64>,
    pub(crate) views: Option<CaptureViews>,
    /// How the game frame that ended as this one began spent its time, `None` before the second
    /// frame.
    pub(crate) timing: Option<FrameBreakdown>,
    /// The render camera outside play, `None` in play or while no camera has been placed.
    pub(crate) camera: Option<PoseSample>,
    /// The room panel while the full-screen UI is held in the room, `None` otherwise.
    pub(crate) panel: Option<PanelSample>,
}

/// A pose as the sidecar writes it: a position, then an orientation as `x, y, z, w`.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub(crate) struct PoseSample {
    pub(crate) position: [f32; 3],
    pub(crate) orientation: [f32; 4],
}

/// The room panel as the sidecar writes it, in the tracking space the views are in.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub(crate) struct PanelSample {
    /// The panel's centre, metres, and its orientation as `x, y, z, w`; its front faces along the
    /// orientation's `+Z`.
    pub(crate) center: [f32; 3],
    pub(crate) orientation: [f32; 4],
    /// The panel's width and height, metres.
    pub(crate) size_m: [f32; 2],
    /// The fade's opacity, `0` (dark) to `1` (clear).
    pub(crate) opacity: f32,
}

/// The take thread's handle, owned by the recorder state.
pub(crate) struct Take {
    sender: Option<Sender<Record>>,
    handle: Option<JoinHandle<()>>,
    shared: Arc<Shared>,
    /// The render thread's end of the video.
    video: Option<Arc<VideoChannel>>,
    capture: Option<Arc<Mutex<Option<Capture>>>>,
}

impl Take {
    /// Create the sidecar and video writer, and spawn the thread.
    pub(crate) fn spawn(request: TakeRequest) -> anyhow::Result<Self> {
        let path = request.folder.join(RecordingFile::Frames.name());
        let sidecar = File::create(&path).with_context(|| {
            format!(
                "recorder: could not create the sidecar at {}",
                path.display()
            )
        })?;
        let writer = Writer::spawn(&request.folder, request.stamp)?;
        let video = Some(Arc::clone(writer.channel()));
        let capture = Some(writer.capture_handle());
        let mut take = Self::spawn_thread(move |records, shared| {
            TakeThread {
                sidecar: BufWriter::new(sidecar),
                sidecar_failed: false,
                writer: Some(writer),
                shared,
            }
            .run(records);
        })?;
        take.video = video;
        take.capture = capture;
        Ok(take)
    }

    fn spawn_thread(
        run: impl FnOnce(Receiver<Record>, Arc<Shared>) + Send + 'static,
    ) -> anyhow::Result<Self> {
        let (sender, receiver) = mpsc::channel();
        let shared = Arc::new(Shared {
            error: Mutex::new(None),
            lines: AtomicU32::new(0),
        });
        let thread_shared = Arc::clone(&shared);
        let handle = std::thread::Builder::new()
            .name("jc3vr-recorder".to_owned())
            .spawn(move || run(receiver, thread_shared))
            .context("recorder: could not spawn the take thread")?;
        Ok(Self {
            sender: Some(sender),
            handle: Some(handle),
            shared,
            video: None,
            capture: None,
        })
    }

    /// Queue a sidecar line. Never blocks; hands the record back when the take is finishing or its
    /// thread has exited.
    pub(crate) fn send(&self, record: Record) -> Result<(), Record> {
        let Some(sender) = self.sender.as_ref() else {
            return Err(record);
        };
        sender
            .send(record)
            .map_err(|mpsc::SendError(record)| record)
    }

    /// The sidecar lines written so far.
    pub(crate) fn lines(&self) -> u32 {
        self.shared.lines.load(Ordering::Relaxed)
    }

    /// The take's error, if the encoder or the sidecar failed.
    pub(crate) fn error(&self) -> Option<String> {
        self.shared.error.lock().clone()
    }

    /// The video channel, for the render thread.
    pub(crate) fn video(&self) -> Option<&Arc<VideoChannel>> {
        self.video.as_ref()
    }

    /// What the encoder reported, once it opened.
    pub(crate) fn capture(&self) -> Option<Capture> {
        self.capture
            .as_ref()
            .and_then(|capture| capture.lock().clone())
    }

    /// Close the record channel and the video queue, so the thread flushes the sidecar, finishes
    /// the file, and exits.
    pub(crate) fn finish(&mut self) {
        self.sender = None;
        if let Some(video) = &self.video {
            video.close();
        }
    }

    pub(super) fn is_finished(&self) -> bool {
        self.handle.as_ref().is_some_and(JoinHandle::is_finished)
    }

    /// A pending result keeps the join handle owned.
    pub(super) fn poll_completion(&mut self) -> Option<Completion> {
        if !self.is_finished() {
            return None;
        }
        let result = self
            .handle
            .take()
            .expect("recorder: a finished take has its handle")
            .join();
        let error = if result.is_err() {
            Some("recorder: the take thread panicked".to_owned())
        } else {
            self.shared.error.lock().clone()
        };
        Some(Completion { error })
    }

    #[cfg(test)]
    pub(super) fn spawn_controlled(
        run: impl FnOnce(Receiver<Record>) -> Result<(), String> + Send + 'static,
    ) -> Self {
        Self::spawn_thread(move |records, shared| {
            if let Err(error) = run(records) {
                *shared.error.lock() = Some(error);
            }
        })
        .expect("recorder: controlled take spawn")
    }
}

pub(super) struct Completion {
    pub(super) error: Option<String>,
}

/// How long the thread waits for a record before checking its writer.
const POLL: Duration = Duration::from_millis(20);
/// How long the writer has to encode what is queued and finish the file.
const WRITER_FINISH_TIMEOUT: Duration = Duration::from_secs(8);

struct Shared {
    error: Mutex<Option<String>>,
    lines: AtomicU32,
}

impl Shared {
    /// Record `message` as the take's error unless an earlier one explains it already.
    fn fail(&self, message: String) {
        tracing::error!("recorder: {message}");
        self.error.lock().get_or_insert(message);
    }
}

struct TakeThread {
    sidecar: BufWriter<File>,
    sidecar_failed: bool,
    writer: Option<Writer>,
    shared: Arc<Shared>,
}

impl TakeThread {
    fn run(mut self, records: Receiver<Record>) {
        loop {
            match records.recv_timeout(POLL) {
                Ok(record) => {
                    self.append(&record);
                    for record in records.try_iter() {
                        self.append(&record);
                    }
                    self.flush();
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break,
            }
        }
        self.flush();
        if let Some(mut writer) = self.writer.take() {
            if !writer.finish(WRITER_FINISH_TIMEOUT) {
                self.shared
                    .fail("the video writer did not finish within its budget".to_owned());
                // Dropping the writer joins it rather than detaching a thread that runs payload
                // code. The take thread then stays alive, and recorder shutdown keeps the DLL
                // mapped until the encoder returns.
            }
            if let Some(error) = writer.error() {
                self.shared.fail(error);
            }
        }
        tracing::info!(
            "recorder: take finished with {} sidecar lines",
            self.shared.lines.load(Ordering::Relaxed)
        );
    }

    fn append(&mut self, record: &Record) {
        if self.sidecar_failed {
            return;
        }
        match write_record(&mut self.sidecar, record) {
            Ok(()) => {
                self.shared.lines.fetch_add(1, Ordering::Relaxed);
            }
            Err(error) => self.sidecar_error(error),
        }
    }

    fn flush(&mut self) {
        if !self.sidecar_failed
            && let Err(error) = self.sidecar.flush()
        {
            self.sidecar_error(error);
        }
    }

    fn sidecar_error(&mut self, error: std::io::Error) {
        self.sidecar_failed = true;
        self.shared
            .fail(format!("sidecar: could not write frames.jsonl: {error}"));
    }
}

/// Append `record` to the sidecar as one JSON line.
fn write_record(out: &mut impl Write, record: &Record) -> std::io::Result<()> {
    match record {
        Record::Frame(frame) => serde_json::to_writer(&mut *out, &FrameLine::new(frame)),
        Record::Marker { frame, marker } => serde_json::to_writer(
            &mut *out,
            &MarkerLine {
                frame: *frame,
                marker,
            },
        ),
    }
    .map_err(std::io::Error::other)?;
    out.write_all(b"\n")
}

#[derive(Serialize)]
struct FrameLine<'a> {
    frame: u32,
    unix_ms: i64,
    game_run_time_us: Option<u64>,
    predicted_display_time_ns: Option<i64>,
    views: Option<[ViewLine<'a>; 2]>,
    timing: Option<TimingLine>,
    /// Outside play: the render camera's pose in the world, before the per-eye offset, which is
    /// the game's own camera or, in a load, the loading view's head-tracked copy of it. With the
    /// views and the panel it shows a swing in the view while a load or the menu is up.
    #[serde(skip_serializing_if = "Option::is_none")]
    camera: Option<&'a PoseSample>,
    /// While the full-screen UI is held in the room: where its panel stands.
    #[serde(skip_serializing_if = "Option::is_none")]
    panel: Option<&'a PanelSample>,
}

impl<'a> FrameLine<'a> {
    fn new(frame: &'a FrameRecord) -> Self {
        Self {
            frame: frame.frame,
            unix_ms: frame.unix_ms,
            game_run_time_us: frame.game_run_time_us,
            predicted_display_time_ns: frame.views.map(|v| v.predicted_display_time_ns),
            views: frame
                .views
                .as_ref()
                .map(|v| [ViewLine::new(&v.eyes[0]), ViewLine::new(&v.eyes[1])]),
            timing: frame.timing.as_ref().map(TimingLine::new),
            camera: frame.camera.as_ref(),
            panel: frame.panel.as_ref(),
        }
    }
}

/// The game frame that ended as a sidecar frame began, which covers the stretch before the
/// tracking recording starts, when the loading screens run at a frame rate of their own. Times
/// are milliseconds to the hundredth.
#[derive(Serialize)]
struct TimingLine {
    /// The frame's interval, and the sim ticks it ran.
    frame_ms: f32,
    ticks: u32,
    /// The game thread's time in the mod's work, the runtime's calls, the engine's work, and waits.
    mod_ms: f32,
    xr_ms: f32,
    engine_ms: f32,
    wait_ms: f32,
    /// The frame tail's time outside its waits.
    tail_ms: f32,
    /// The slot with the most self time (not counting the pacing wait), and that time.
    top: Option<&'static str>,
    top_ms: Option<f32>,
}

impl TimingLine {
    fn new(breakdown: &FrameBreakdown) -> Self {
        Self {
            frame_ms: hundredths_of_ms(breakdown.interval_ns),
            ticks: breakdown.ticks,
            mod_ms: hundredths_of_ms(breakdown.game_ns[Kind::Mod.index()]),
            xr_ms: hundredths_of_ms(breakdown.game_ns[Kind::Runtime.index()]),
            engine_ms: hundredths_of_ms(breakdown.game_ns[Kind::Engine.index()]),
            wait_ms: hundredths_of_ms(breakdown.game_ns[Kind::Wait.index()]),
            tail_ms: hundredths_of_ms(breakdown.tail_work_ns),
            top: breakdown.top.map(|(slot, _)| slot.name()),
            top_ms: breakdown.top.map(|(_, ns)| hundredths_of_ms(ns)),
        }
    }
}

/// `ns` in milliseconds, rounded to the hundredth.
fn hundredths_of_ms(ns: u64) -> f32 {
    ((ns as f64 / 10_000.0).round() / 100.0) as f32
}

#[derive(Serialize)]
struct ViewLine<'a> {
    position: &'a [f32; 3],
    orientation: &'a [f32; 4],
    fov: &'a [f32; 4],
}

impl<'a> ViewLine<'a> {
    fn new(eye: &'a CaptureEyeView) -> Self {
        Self {
            position: &eye.position,
            orientation: &eye.orientation,
            fov: &eye.fov,
        }
    }
}

#[derive(Serialize)]
struct MarkerLine<'a> {
    frame: u32,
    marker: &'a Marker,
}

#[cfg(test)]
mod tests;
