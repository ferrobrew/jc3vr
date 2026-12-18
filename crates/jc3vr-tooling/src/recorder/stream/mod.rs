//! A take's video writer: eye-view frames on their way into the take's Matroska file.
//!
//! The render thread converts and reads back each due frame ([`crate::recorder::convert`]) and
//! queues it here as a [`VideoFrame`] without blocking; a full queue refuses the frame, and the
//! render thread owes its stream frames to the next one ([`crate::recorder::pacing`]). The writer
//! waits for the stream format, opens the local FFmpeg encoder, and for each queued frame writes
//! the previous image again for each repeat the message carries, then the fresh image.
//!
//! Each stream frame gets a line in `frame_map.jsonl` beside the take's sidecar: `stream_frame`,
//! the frame's number in the video, `frame`, the take frame ordinal of the image it shows (the
//! sidecar's `frame`), and `repeat`, whether it repeats the previous stream frame's image.
//!
//! `stream.json`'s `video_start_unix_ms` is the wall-clock time the first stream frame's image was
//! drawn, which it carries with it ([`FrameStamp`]), not the time the writer got to it: the readback
//! ring and the encoder hold an image for a few frames, and the stream's pacing starts from the
//! draw. The video can start well after the take does (the format waits for the eye views to
//! settle, `crate::recorder::settle`), and this time and the frame map place it against the
//! sidecar either way.
//!
//! Frames that arrive before the encoder is ready, or after it failed, are dropped and counted.
//! When the take ends the render thread's sender is closed; the writer writes what is queued,
//! flushes the encoder, and exits. The take's thread joins it.
//!
//! A take that ends in a crash never reaches that end, so the writer keeps up as it goes
//! ([`progress`]): it flushes the frame map every
//! [`sidecar_flush_s`](crate::tuning::RecordingTuning::sidecar_flush_s), so a crash loses about that
//! much of it, and logs the counts and the encode times every
//! [`stats_log_s`](crate::tuning::RecordingTuning::stats_log_s).

#[cfg(feature = "static-ffmpeg")]
mod progress;

#[cfg(feature = "static-ffmpeg")]
use std::{
    fs::File,
    io::{BufWriter, Write},
    sync::mpsc::{self, RecvTimeoutError},
};
use std::{
    path::Path,
    sync::{
        Arc, OnceLock,
        atomic::{AtomicBool, AtomicU32, Ordering},
        mpsc::{Receiver, SyncSender, TrySendError},
    },
    thread::JoinHandle,
    time::{Duration, Instant},
};

#[cfg(feature = "static-ffmpeg")]
use anyhow::Context as _;
#[cfg(feature = "static-ffmpeg")]
use jc3vr_core::session::RecordingFile;
use parking_lot::Mutex;
#[cfg(feature = "static-ffmpeg")]
use serde::Serialize;

#[cfg(feature = "static-ffmpeg")]
use crate::recorder::pacing::RepeatCause;
use crate::recorder::{Capture, VideoFormat, pacing::Repeats};
#[cfg(feature = "static-ffmpeg")]
use crate::{
    recorder::{
        audio::{AudioChunk, AudioInput, Format as AudioFormat, Latency, align, clock_100ns},
        encoder::{AudioConfig, Encoder, EncoderConfig},
        stream::progress::{AudioReport, Cadence, Counts, EncodeWindow, describe},
    },
    tuning::TOOLING,
};

/// One message to the writer: `repeats` stream frames of the previous image, then `image`, the
/// planar bytes of a fresh frame with the stamp of the frame it was converted from.
#[derive(Debug)]
pub(crate) struct VideoFrame {
    pub(crate) repeats: Repeats,
    pub(crate) image: Option<(Vec<u8>, FrameStamp)>,
}

/// Which rendered frame an image was converted from, and when.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub(crate) struct FrameStamp {
    /// The take frame ordinal (the sidecar's `frame`).
    pub(crate) frame: u32,
    /// The wall-clock time the image was drawn, milliseconds since the Unix epoch.
    pub(crate) unix_ms: i64,
}

#[derive(Debug)]
pub(crate) enum QueueError {
    Full(VideoFrame),
    Closed,
}

#[derive(Debug, Default)]
pub(crate) struct VideoStats {
    pub(crate) captured: AtomicU32,
    pub(crate) written: AtomicU32,
    /// The stream frames that repeat the image before them, all causes.
    pub(crate) repeated: AtomicU32,
    /// The repeats that followed a slow rendered frame.
    pub(crate) repeated_slow: AtomicU32,
    /// The repeats made while the readback ring had no image.
    pub(crate) repeated_readback: AtomicU32,
    /// The repeats owed by frames the writer's queue could not take.
    pub(crate) repeated_backlog: AtomicU32,
    /// The repeats from the wall clock's phase against the game's frames.
    pub(crate) repeated_clock: AtomicU32,
    /// The rendered frames that were not captured, because no stream frame fell due at them.
    pub(crate) skipped: AtomicU32,
    pub(crate) dropped: AtomicU32,
    pub(crate) given_up: AtomicU32,
    pub(crate) queued: AtomicU32,
}

impl VideoStats {
    /// Count a repeat written for `cause`.
    #[cfg(feature = "static-ffmpeg")]
    pub(crate) fn note_repeat(&self, cause: RepeatCause) {
        self.repeated.fetch_add(1, Ordering::Relaxed);
        let counter = match cause {
            RepeatCause::SlowFrame => &self.repeated_slow,
            RepeatCause::Readback => &self.repeated_readback,
            RepeatCause::Backlog => &self.repeated_backlog,
            RepeatCause::Clock => &self.repeated_clock,
        };
        counter.fetch_add(1, Ordering::Relaxed);
    }

    /// The repeats written so far, by cause.
    pub(crate) fn repeats(&self) -> Repeats {
        Repeats {
            slow_frame: self.repeated_slow.load(Ordering::Relaxed),
            readback: self.repeated_readback.load(Ordering::Relaxed),
            backlog: self.repeated_backlog.load(Ordering::Relaxed),
            clock: self.repeated_clock.load(Ordering::Relaxed),
        }
    }
}

/// The render thread's end of the writer.
pub(crate) struct VideoChannel {
    sender: Mutex<Option<SyncSender<VideoFrame>>>,
    pool: Mutex<Receiver<Vec<u8>>>,
    spare: Mutex<Vec<Vec<u8>>>,
    format: OnceLock<VideoFormat>,
    streaming: AtomicBool,
    stats: VideoStats,
}

impl VideoChannel {
    pub(crate) fn publish(&self, format: VideoFormat) {
        let _ = self.format.set(format);
    }

    pub(crate) fn format(&self) -> Option<&VideoFormat> {
        self.format.get()
    }

    pub(crate) fn streaming(&self) -> bool {
        self.streaming.load(Ordering::Acquire)
    }

    pub(crate) fn take_buffer(&self, len: usize) -> Vec<u8> {
        if let Some(mut buffer) = self.spare.lock().pop() {
            buffer.resize(len, 0);
            return buffer;
        }
        if let Ok(mut buffer) = self.pool.lock().try_recv() {
            buffer.resize(len, 0);
            return buffer;
        }
        vec![0; len]
    }

    pub(crate) fn recycle(&self, buffer: Vec<u8>) {
        let mut spare = self.spare.lock();
        if spare.len() < MAX_SPARE {
            spare.push(buffer);
        }
    }

    pub(crate) fn send(&self, frame: VideoFrame) -> Result<(), QueueError> {
        let sender = self.sender.lock();
        let Some(sender) = sender.as_ref() else {
            return Err(QueueError::Closed);
        };
        match sender.try_send(frame) {
            Ok(()) => {
                self.stats.queued.fetch_add(1, Ordering::Relaxed);
                Ok(())
            }
            Err(TrySendError::Full(frame)) => Err(QueueError::Full(frame)),
            Err(TrySendError::Disconnected(_)) => Err(QueueError::Closed),
        }
    }

    pub(crate) fn stats(&self) -> &VideoStats {
        &self.stats
    }

    pub(crate) fn close(&self) {
        self.sender.lock().take();
    }
}

/// The take thread's video writer.
pub(crate) struct Writer {
    channel: Arc<VideoChannel>,
    handle: Option<JoinHandle<()>>,
    shared: Arc<WriterShared>,
}

impl Writer {
    /// Create `frame_map.jsonl` in `folder` and spawn the writer.
    pub(crate) fn spawn(folder: &Path, stamp: String) -> anyhow::Result<Self> {
        #[cfg(not(feature = "static-ffmpeg"))]
        {
            let _ = (folder, stamp);
            anyhow::bail!("recorder: this build has no in-process encoder");
        }
        #[cfg(feature = "static-ffmpeg")]
        {
            let path = folder.join(RecordingFile::FrameMap.name());
            let sidecar = File::create(&path).with_context(|| {
                format!(
                    "recorder: could not create the video sidecar at {}",
                    path.display()
                )
            })?;
            let (sender, frames) = mpsc::sync_channel(QUEUE_DEPTH);
            let (pool_sender, pool) = mpsc::sync_channel(QUEUE_DEPTH + 2);
            let channel = Arc::new(VideoChannel {
                sender: Mutex::new(Some(sender)),
                pool: Mutex::new(pool),
                spare: Mutex::new(Vec::new()),
                format: OnceLock::new(),
                streaming: AtomicBool::new(false),
                stats: VideoStats::default(),
            });
            let shared = Arc::new(WriterShared::default());
            let tuning = TOOLING.get().recording;
            let started = Instant::now();
            let thread = WriterThread {
                channel: Arc::clone(&channel),
                shared: Arc::clone(&shared),
                pool: pool_sender,
                sidecar: BufWriter::new(sidecar),
                sidecar_failed: false,
                local: LocalOutput::new(folder, stamp),
                last: None,
                stream_frame: 0,
                started,
                flush: Cadence::new(Duration::from_secs_f32(tuning.sidecar_flush_s), started),
                stats: Cadence::new(Duration::from_secs_f32(tuning.stats_log_s), started),
                encode: EncodeWindow::default(),
            };
            let handle = std::thread::Builder::new()
                .name("jc3vr-recorder-video".to_owned())
                .spawn(move || thread.run(frames))
                .context("recorder: could not spawn the video writer thread")?;
            Ok(Self {
                channel,
                handle: Some(handle),
                shared,
            })
        }
    }

    pub(crate) fn channel(&self) -> &Arc<VideoChannel> {
        &self.channel
    }

    pub(crate) fn capture_handle(&self) -> Arc<Mutex<Option<Capture>>> {
        Arc::clone(&self.shared.capture)
    }

    /// Wait up to `budget` for the writer to finish and exit. Returns whether it did; the failure,
    /// if any, is in [`Self::error`].
    pub(crate) fn finish(&mut self, budget: Duration) -> bool {
        self.channel.close();
        let deadline = Instant::now() + budget;
        while self
            .handle
            .as_ref()
            .is_some_and(|handle| !handle.is_finished())
        {
            if Instant::now() >= deadline {
                return false;
            }
            std::thread::sleep(FINISH_POLL);
        }
        if let Some(handle) = self.handle.take()
            && handle.join().is_err()
        {
            self.shared
                .error
                .lock()
                .get_or_insert_with(|| "the video writer thread panicked".to_owned());
        }
        true
    }

    #[cfg(all(test, feature = "static-ffmpeg"))]
    pub(crate) fn wrote_frames(&self) -> bool {
        self.channel.stats.written.load(Ordering::Relaxed) > 0
    }

    pub(crate) fn error(&self) -> Option<String> {
        self.shared.error.lock().clone()
    }
}

impl Drop for Writer {
    fn drop(&mut self) {
        self.channel.close();
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

/// How many frames may wait for the writer before the render thread starts dropping. A side-by-side
/// frame is about twelve megabytes, so this bounds memory as much as latency.
#[cfg(feature = "static-ffmpeg")]
const QUEUE_DEPTH: usize = 4;
/// How many unsent buffers the render thread keeps.
const MAX_SPARE: usize = 2;
/// How often the writer checks for closure while no frame arrives.
#[cfg(feature = "static-ffmpeg")]
const IDLE_POLL: Duration = Duration::from_millis(50);
const FINISH_POLL: Duration = Duration::from_millis(10);

#[derive(Default)]
struct WriterShared {
    error: Mutex<Option<String>>,
    capture: Arc<Mutex<Option<Capture>>>,
}

#[cfg(feature = "static-ffmpeg")]
struct WriterThread<W> {
    channel: Arc<VideoChannel>,
    shared: Arc<WriterShared>,
    pool: SyncSender<Vec<u8>>,
    sidecar: W,
    sidecar_failed: bool,
    local: LocalOutput,
    /// The last fresh image and its stamp, re-sent for repeats.
    last: Option<(Vec<u8>, FrameStamp)>,
    stream_frame: u32,
    /// When the writer started, which the counts line measures from.
    started: Instant,
    /// When the frame map is next flushed, and when the counts are next logged.
    flush: Cadence,
    stats: Cadence,
    /// The encode times since the last counts line.
    encode: EncodeWindow,
}

#[cfg(feature = "static-ffmpeg")]
impl<W: Write> WriterThread<W> {
    fn run(mut self, frames: Receiver<VideoFrame>) {
        loop {
            match frames.recv_timeout(IDLE_POLL) {
                Ok(frame) => {
                    self.channel.stats.queued.fetch_sub(1, Ordering::Relaxed);
                    self.accept();
                    self.write(frame);
                }
                Err(RecvTimeoutError::Timeout) => self.accept(),
                Err(RecvTimeoutError::Disconnected) => break,
            }
            self.keep_up();
        }
        self.channel.streaming.store(false, Ordering::Release);
        let succeeded = self.shared.error.lock().is_none();
        if let Err(error) = self.local.finish(succeeded) {
            self.fail(format!("local encoder: {error:#}"));
        }
        self.flush_sidecar();
        tracing::info!(
            "recorder: the video writer finished after {} stream frames",
            self.stream_frame
        );
    }

    /// Flush the frame map and log the counts when their time has come, so a crash keeps both.
    fn keep_up(&mut self) {
        let now = Instant::now();
        if self.flush.due(now) {
            self.flush_sidecar();
        }
        if self.stats.due(now) && self.local.encoder.is_some() {
            let stats = &self.channel.stats;
            let counts = Counts {
                written: stats.written.load(Ordering::Relaxed),
                repeated: stats.repeated.load(Ordering::Relaxed),
                causes: stats.repeats(),
                skipped: stats.skipped.load(Ordering::Relaxed),
                captured: stats.captured.load(Ordering::Relaxed),
                dropped: stats.dropped.load(Ordering::Relaxed),
                given_up: stats.given_up.load(Ordering::Relaxed),
                queued: stats.queued.load(Ordering::Relaxed),
            };
            let window = self.encode.take();
            let video_rate = self.channel.format.get().map(|format| format.frame_rate);
            let audio = video_rate.and_then(|rate| self.local.audio_report(counts.written, rate));
            tracing::info!(
                "{}",
                describe(
                    &counts,
                    &window,
                    now.saturating_duration_since(self.started),
                    audio.as_ref(),
                )
            );
        }
    }

    fn flush_sidecar(&mut self) {
        if !self.sidecar_failed
            && let Err(error) = self.sidecar.flush()
        {
            self.sidecar_failed = true;
            self.fail(format!("could not write frame_map.jsonl: {error}"));
        }
    }

    fn accept(&mut self) {
        if self.local.encoder.is_some() || self.shared.error.lock().is_some() {
            return;
        }
        let Some(format) = self.channel.format.get().copied() else {
            return;
        };
        match self.local.open(format) {
            Ok(capture) => {
                *self.shared.capture.lock() = Some(capture);
                self.channel.streaming.store(true, Ordering::Release);
            }
            Err(error) => self.fail(format!("local encoder: {error:#}")),
        }
    }

    fn write(&mut self, frame: VideoFrame) {
        let usable = self.channel.streaming()
            && self.shared.error.lock().is_none()
            && self.local.encoder.is_some();
        if !usable {
            self.channel.stats.dropped.fetch_add(1, Ordering::Relaxed);
            if let Some((buffer, _)) = frame.image {
                let _ = self.pool.try_send(buffer);
            }
            return;
        }
        if let Err(error) = self.write_frame(frame) {
            self.channel.streaming.store(false, Ordering::Release);
            self.fail(format!("local encoder: {error:#}"));
        }
    }

    fn write_frame(&mut self, frame: VideoFrame) -> anyhow::Result<()> {
        for (cause, count) in frame.repeats.by_cause() {
            for _ in 0..count {
                match self.last.take() {
                    Some(last) => {
                        let result = self.send(&last.0, last.1, true);
                        self.last = Some(last);
                        result?;
                        self.channel.stats.note_repeat(cause);
                    }
                    // Nothing to repeat yet: the stream starts with the first fresh image.
                    None => break,
                }
            }
        }
        if let Some((buffer, source)) = frame.image {
            let result = self.send(&buffer, source, false);
            if let Some((previous, _)) = self.last.replace((buffer, source)) {
                let _ = self.pool.try_send(previous);
            }
            result?;
        }
        Ok(())
    }

    fn send(&mut self, bytes: &[u8], source: FrameStamp, repeat: bool) -> anyhow::Result<()> {
        let stream_frame = self.stream_frame;
        let started = Instant::now();
        self.local
            .write_video(bytes, source)
            .with_context(|| format!("could not encode stream frame {stream_frame}"))?;
        self.encode.add(started.elapsed());
        self.stream_frame += 1;
        self.channel.stats.written.fetch_add(1, Ordering::Relaxed);
        self.append(&FrameLine {
            stream_frame,
            frame: source.frame,
            repeat,
        })?;
        Ok(())
    }

    fn append(&mut self, line: &FrameLine) -> anyhow::Result<()> {
        if self.sidecar_failed {
            return Ok(());
        }
        let result = serde_json::to_writer(&mut self.sidecar, line)
            .map_err(std::io::Error::other)
            .and_then(|()| self.sidecar.write_all(b"\n"));
        if let Err(error) = result {
            self.sidecar_failed = true;
            self.fail(format!("could not write frame_map.jsonl: {error}"));
            anyhow::bail!("could not write frame_map.jsonl: {error}");
        }
        Ok(())
    }

    fn fail(&self, message: String) {
        tracing::error!("recorder: {message}");
        self.shared.error.lock().get_or_insert(message);
    }
}

#[cfg(feature = "static-ffmpeg")]
#[derive(Serialize)]
struct FrameLine {
    stream_frame: u32,
    frame: u32,
    repeat: bool,
}

#[cfg(feature = "static-ffmpeg")]
struct LocalOutput {
    folder: std::path::PathBuf,
    stamp: String,
    encoder: Option<Encoder>,
    audio: Option<AudioInput>,
    audio_format: Option<AudioFormat>,
    /// The wall-clock time the audio's timeline starts at, milliseconds since the Unix epoch.
    audio_origin_unix_ms: f64,
    /// How much of the audio timeline has gone to the encoder, and how much of its start was cut.
    track: AudioTrack,
    metadata: Option<serde_json::Value>,
}

/// The audio's position in the encoder.
#[cfg(feature = "static-ffmpeg")]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct AudioTrack {
    /// The frames dropped from the start of the capture's timeline, so that the audio starts
    /// with the video's first image ([`align`]).
    skip: u64,
    /// The end of the audio the encoder has been given, in frames of the encoder's timeline.
    end: u64,
}

#[cfg(feature = "static-ffmpeg")]
impl LocalOutput {
    fn new(folder: &Path, stamp: String) -> Self {
        Self {
            folder: folder.to_owned(),
            stamp,
            encoder: None,
            audio: None,
            audio_format: None,
            audio_origin_unix_ms: 0.0,
            track: AudioTrack::default(),
            metadata: None,
        }
    }

    fn open(&mut self, format: VideoFormat) -> anyhow::Result<Capture> {
        let video = self.folder.join("video.mkv");
        let metadata_path = self.folder.join("stream.json");
        let reservation = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&video)
            .with_context(|| format!("recorder: reserve {}", video.display()))?;
        drop(reservation);
        let metadata_file = match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&metadata_path)
        {
            Ok(file) => file,
            Err(error) => {
                let _ = std::fs::remove_file(&video);
                return Err(error)
                    .with_context(|| format!("recorder: reserve {}", metadata_path.display()));
            }
        };
        drop(metadata_file);
        let pixels = u64::from(format.layout.width)
            * u64::from(format.layout.height)
            * u64::from(format.frame_rate);
        let tuning = TOOLING.get().recording;
        let video_bit_rate = usize::try_from(
            (pixels as f64 * f64::from(tuning.video_bits_per_pixel)).clamp(1.0, usize::MAX as f64)
                as u64,
        )
        .context("recorder: video bitrate overflow")?;
        let audio_bit_rate =
            usize::try_from(tuning.audio_bit_rate).context("recorder: audio bitrate overflow")?;
        // The audio's origin on the performance counter and on the wall clock, read together.
        let audio_origin = clock_100ns();
        self.audio_origin_unix_ms = unix_ms_precise();
        let (mut audio, mut audio_error) = match AudioInput::start(audio_origin) {
            Ok(audio) => {
                log_audio_latency(audio.description(), audio.latency());
                (Some(audio), None)
            }
            Err(error) => {
                tracing::warn!("recorder: {error}; the take records video only");
                (None, Some(error))
            }
        };
        let mut audio_format = audio.as_ref().map(AudioInput::format);
        let encoder = match Encoder::open(
            &video,
            EncoderConfig {
                video: format,
                video_bit_rate,
                audio: audio_format.map(|format| AudioConfig {
                    sample_rate: format.rate,
                    bit_rate: audio_bit_rate,
                }),
            },
        ) {
            Ok(encoder) => encoder,
            Err(error) if audio.is_some() => {
                let message = format!("recorder: audio encoder unavailable: {error:#}");
                tracing::warn!("{message}; the take records video only");
                audio = None;
                audio_format = None;
                audio_error = Some(message);
                Encoder::open(
                    &video,
                    EncoderConfig {
                        video: format,
                        video_bit_rate,
                        audio: None,
                    },
                )?
            }
            Err(error) => return Err(error),
        };
        let name = encoder.video_encoder_name();
        let audio_state = audio
            .as_ref()
            .map_or_else(|| "none".to_owned(), |audio| audio.description().to_owned());
        let start = stream_start(format);
        self.metadata = Some(serde_json::json!({
            "format": "jc3vr-capture", "version": 2, "take": self.stamp,
            "video": "video.mkv", "video_start_unix_ms": null,
            "spawn_unix_ms": unix_ms(), "stop_unix_ms": null, "exit_code": null,
            "encoder": name, "audio": audio_state, "audio_error": audio_error,
            "stream": start,
        }));
        self.encoder = Some(encoder);
        self.audio_format = audio_format;
        self.audio = audio;
        self.write_metadata()?;
        Ok(Capture {
            file: video.display().to_string(),
            video_start_unix_ms: None,
            encoder: Some(name),
            audio: Some(audio_state),
        })
    }

    /// Encode one stream frame showing the image stamped `source`. The first one places the video:
    /// its image's draw time is the video's start.
    fn write_video(&mut self, bytes: &[u8], source: FrameStamp) -> anyhow::Result<()> {
        if self
            .metadata
            .as_ref()
            .is_some_and(|metadata| metadata["video_start_unix_ms"].is_null())
        {
            self.align_audio(source.unix_ms);
        }
        self.write_audio()?;
        self.encoder
            .as_mut()
            .context("recorder: local encoder is not open")?
            .write_video(bytes)?;
        if let Some(metadata) = &mut self.metadata
            && metadata["video_start_unix_ms"].is_null()
        {
            metadata["video_start_unix_ms"] = serde_json::json!(source.unix_ms);
            self.write_metadata()?;
        }
        Ok(())
    }

    /// Start the audio with the video: the capture opened before the first image was drawn, and
    /// both streams call their start zero, so the audio before the image goes.
    fn align_audio(&mut self, video_start_unix_ms: i64) {
        let Some(format) = self.audio_format else {
            return;
        };
        let lead_ms = video_start_unix_ms as f64 - self.audio_origin_unix_ms;
        self.track.skip = align::frames_before(
            video_start_unix_ms as f64,
            self.audio_origin_unix_ms,
            format.rate,
        );
        tracing::info!(
            "recorder: audio: the capture opened {lead_ms:.0} ms before the video's first image \
             was drawn; the first {} audio frames are dropped so that both start together",
            self.track.skip
        );
    }

    /// The audio's length against the video's, and the ages of its timestamps since the last
    /// report, for the counts line. `video_frames` stream frames have been written at
    /// `video_rate`.
    fn audio_report(&self, video_frames: u32, video_rate: u32) -> Option<AudioReport> {
        let (audio, format) = self.audio.as_ref().zip(self.audio_format)?;
        let stamps = audio.take_stamps();
        Some(AudioReport {
            audio_s: self.track.end as f64 / f64::from(format.rate),
            video_s: f64::from(video_frames) / f64::from(video_rate.max(1)),
            stamps: stamps.ages(),
            stamped: stamps.stamped,
            unstamped: stamps.unstamped,
        })
    }

    fn write_audio(&mut self) -> anyhow::Result<()> {
        let (Some(audio), Some(format), Some(encoder)) = (
            self.audio.as_ref(),
            self.audio_format,
            self.encoder.as_mut(),
        ) else {
            return Ok(());
        };
        let error = drain_audio(audio, format, encoder, &mut self.track)?;
        if let Some(error) = error {
            self.note_audio_error(error)?;
        }
        Ok(())
    }

    fn note_audio_error(&mut self, error: String) -> anyhow::Result<()> {
        let Some(metadata) = &mut self.metadata else {
            return Ok(());
        };
        if !metadata["audio_error"].is_null() {
            return Ok(());
        }
        metadata["audio_error"] = serde_json::Value::String(error.clone());
        tracing::warn!("recorder: audio capture stopped: {error}");
        self.write_metadata()
    }

    fn finish(&mut self, succeeded: bool) -> anyhow::Result<()> {
        let mut audio_result = self.write_audio();
        if let Some(mut audio) = self.audio.take() {
            let stopped = audio.stop();
            let drained = match (self.audio_format, self.encoder.as_mut()) {
                (Some(format), Some(encoder)) => {
                    drain_audio(&audio, format, encoder, &mut self.track)
                }
                _ => Ok(None),
            };
            audio_result = audio_result.and_then(|()| {
                let error = drained?;
                if let Some(error) = error {
                    self.note_audio_error(error)?;
                }
                Ok(())
            });
            if !stopped {
                tracing::warn!("recorder: the audio capture thread did not stop in time");
            }
        }
        let result = match self.encoder.take() {
            Some(encoder) => encoder.finish(),
            None => Ok(()),
        };
        let result = audio_result.and(result);
        if let Some(metadata) = &mut self.metadata {
            metadata["stop_unix_ms"] = serde_json::json!(unix_ms());
            metadata["exit_code"] =
                serde_json::json!(if succeeded && result.is_ok() { 0 } else { 1 });
            self.write_metadata()?;
        }
        result
    }

    fn write_metadata(&self) -> anyhow::Result<()> {
        let path = self.folder.join("stream.json");
        let data = serde_json::to_vec_pretty(&self.metadata)?;
        std::fs::write(&path, data).with_context(|| format!("recorder: write {}", path.display()))
    }
}

#[cfg(feature = "static-ffmpeg")]
fn drain_audio(
    audio: &AudioInput,
    format: AudioFormat,
    encoder: &mut Encoder,
    track: &mut AudioTrack,
) -> anyhow::Result<Option<String>> {
    loop {
        match audio.try_recv() {
            Ok(chunk) => {
                let Some(chunk) = align::trim_start(chunk, track.skip, format.block_align) else {
                    continue;
                };
                track.end = track
                    .end
                    .max(chunk.start_frame + AudioChunk::frames(&chunk, format.block_align));
                encoder.write_capture(format, &chunk)?;
            }
            Err(
                std::sync::mpsc::TryRecvError::Empty | std::sync::mpsc::TryRecvError::Disconnected,
            ) => return Ok(audio.error()),
        }
    }
}

#[cfg(feature = "static-ffmpeg")]
fn stream_start(format: VideoFormat) -> serde_json::Value {
    serde_json::json!({
        "format": "yuv420p",
        "width": format.layout.width,
        "height": format.layout.height,
        "frame_rate": format.frame_rate,
        "pixel_format": "yuv420p",
        "color_space": "bt709",
        "color_range": "limited",
        "layout": format.layout.arrangement.label(),
        "eyes": format.layout.eyes,
    })
}

/// The loopback client's own latency and periods, once at the take's start: what the capture
/// can say about how late its audio is before any packet is read.
#[cfg(feature = "static-ffmpeg")]
fn log_audio_latency(description: &str, latency: Latency) {
    let ms = |units_100ns: i64| units_100ns as f64 / 1.0e4;
    tracing::info!(
        "recorder: audio: {description}; the client reports a stream latency of {:.1} ms, a device \
         period of {:.1} ms ({:.1} ms at the least), and a buffer of {} frames",
        ms(latency.stream_100ns),
        ms(latency.default_period_100ns),
        ms(latency.minimum_period_100ns),
        latency.buffer_frames,
    );
}

/// The wall clock, milliseconds since the Unix epoch, to the microsecond.
#[cfg(feature = "static-ffmpeg")]
fn unix_ms_precise() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs_f64()
        * 1000.0
}

#[cfg(feature = "static-ffmpeg")]
fn unix_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
        .min(u128::from(u64::MAX)) as u64
}

#[cfg(test)]
mod tests;
