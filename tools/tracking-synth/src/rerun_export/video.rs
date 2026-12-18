//! The take's video, cut to the stretch and logged as a video asset with a frame reference per
//! video frame on the recording's timeline.
//!
//! Rerun reads video only from MP4, and a take is recorded to MKV, so the stretch is cut with
//! `ffmpeg` and encoded afresh as H.264 without B-frames, which every Rerun viewer decodes. Encoding
//! afresh cuts at the exact frame, where a stream copy would start at the keyframe before it.
//!
//! The cut's frames are placed on the recording's clock at the game frames they show. A stream
//! frame's image is the game frame `frame_map.jsonl` names for it, which the recorder read back a
//! few frames after the game drew it, so placing the frame by its index (the video's start on the
//! wall clock plus its time in the video) puts its image 80 to 110 ms ahead of the tracking it
//! depicts. Each new image is placed at the recording time of its game frame
//! ([`Placer`](crate::stream_map::Placer)), and a stream frame that repeats the one before it is
//! not placed, so the viewer keeps the image until the next new one. A take without a frame map
//! places the frames by index, through the sidecar's wall clock.
//!
//! A stretch from the take's first frame takes the video from the video's own start. The tracking
//! recording begins only once there is a player to mark its start at, while the video begins as the
//! game loads, so the video before the first frame lands at negative recording times, where notes
//! can name it.
//!
//! A long stretch is cut into segments of [`SEGMENT_S`], each its own asset logged at its first
//! frame's time, so that a frame reference finds its own segment as the latest asset. One asset for
//! an hour-long take is a blob of over a gigabyte, and the viewer shows no video for it.

use std::{
    fmt,
    path::{Path, PathBuf},
    process::Command,
};

use rerun::{AssetVideo, TimeColumn, VideoFrameReference, components::VideoTimestamp};

use crate::{
    rerun_export::{Context, TIMELINE, VideoSource, WALL_TIMELINE, clock::WallClock},
    rig_eval::VideoClock,
    stream_map::{Placer, StreamMap},
};

/// Why the video could not be logged.
#[derive(Debug)]
pub enum VideoError {
    /// The stretch's frames are not on the video.
    OutsideVideo,
    /// `ffmpeg` could not be started.
    Spawn(std::io::Error),
    /// `ffmpeg` failed.
    Ffmpeg {
        status: std::process::ExitStatus,
        stderr: String,
    },
    /// The cut could not be read back.
    Read {
        path: PathBuf,
        error: std::io::Error,
    },
    /// Rerun could not read the cut's frames.
    Frames(String),
    Log(rerun::RecordingStreamError),
    /// The no-wall-clock case, which the sidecar rules out.
    NoWallClock,
}

impl fmt::Display for VideoError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "video: ")?;
        match self {
            VideoError::OutsideVideo => write!(f, "the stretch's frames are not on the video"),
            VideoError::Spawn(error) => {
                write!(f, "could not run ffmpeg, which cuts the video: {error}")
            }
            VideoError::Ffmpeg { status, stderr } => {
                write!(f, "ffmpeg failed ({status}): {}", stderr.trim())
            }
            VideoError::Read { path, error } => {
                write!(f, "could not read the cut at {}: {error}", path.display())
            }
            VideoError::Frames(error) => write!(f, "could not read the cut's frames: {error}"),
            VideoError::Log(error) => write!(f, "rerun: {error}"),
            VideoError::NoWallClock => write!(f, "the sidecar placed no frame on the wall clock"),
        }
    }
}

impl std::error::Error for VideoError {}

/// Cut `source` to the context's stretch, log it, and return how many frames were placed.
pub(crate) fn log(
    context: &Context<'_>,
    source: &VideoSource,
    out: &Path,
    clock: &VideoClock,
) -> Result<usize, VideoError> {
    let wall = context.wall.ok_or(VideoError::NoWallClock)?;
    let frames = context.frames;
    let (start_s, end_s) = frames
        .first()
        .zip(frames.last())
        .and_then(|(first, last)| {
            Some((
                clock.video_s(first.display_time_ns)?,
                clock.video_s(last.display_time_ns)?,
            ))
        })
        .ok_or(VideoError::OutsideVideo)?;
    let from_take_start =
        context.recording.frames.first().map(|frame| frame.time_ns) == Some(frames[0].time_ns);
    let start_s = if from_take_start {
        0.0
    } else {
        start_s.max(0.0)
    };
    if end_s <= start_s {
        return Err(VideoError::OutsideVideo);
    }
    // The cut's first frame is the first stream frame at or after the start, and its timestamps run
    // from zero there, so the stretch starts on a frame for a frame's time to be its index.
    let rate = source
        .map
        .as_ref()
        .map(StreamMap::rate)
        .or_else(|| clock.frame_rate());
    let on_a_frame = |seconds: f64| match rate {
        Some(rate) => (seconds * rate - FRAME_EPSILON).ceil() / rate,
        None => seconds,
    };
    let start_s = on_a_frame(start_s);
    let mut placement = Placement {
        video_start_unix_ms: clock.start_unix_ms(),
        wall,
        earliest_ns: if from_take_start {
            i64::MIN
        } else {
            frames[0].time_ns as i64
        },
        stream: source
            .map
            .as_ref()
            .map(|map| Placer::new(map, &context.recording.frames, clock)),
    };
    // A frame's image is in the stream after the frame's own time, so the cut runs on past the
    // stretch's last frame.
    let end_s = if placement.stream.is_some() {
        end_s + IMAGE_LAG_S
    } else {
        end_s
    };
    let cut = out.with_extension("cut.mp4");
    let mut placed = 0;
    let mut segment_end_s = start_s;
    while segment_end_s < end_s {
        let segment_start_s = on_a_frame(segment_end_s);
        segment_end_s = (segment_start_s + SEGMENT_S).min(end_s);
        tracing::info!(
            from_s = %format_args!("{segment_start_s:.2}"),
            to_s = %format_args!("{segment_end_s:.2}"),
            "export-rerun: cutting the video with ffmpeg to {}",
            cut.display()
        );
        // The seek lands half a frame before the first frame to keep: the container's timestamps
        // are whole milliseconds, so a seek to the frame's own time can land just after it.
        let seek_s = rate.map_or(segment_start_s, |rate| {
            (segment_start_s - 0.5 / rate).max(0.0)
        });
        let result = encode(source, seek_s, segment_end_s - seek_s, &cut).and_then(|()| {
            log_cut(
                context,
                &cut,
                segment_start_s,
                &mut placement,
                segment_start_s == start_s,
            )
        });
        // The cut is copied into the recording, so it goes either way.
        let _ = std::fs::remove_file(&cut);
        placed += result?;
    }
    Ok(placed)
}

/// How far past a stretch's last frame the cut runs when frames are placed by the game frames they
/// show, seconds: more than the recorder's readback delay and a stall's repeats.
const IMAGE_LAG_S: f64 = 0.5;

/// How far below a whole frame a time may fall and still be that frame, in frames: the stream's
/// timestamps are exact, and the video's start comes from a wall clock.
const FRAME_EPSILON: f64 = 1.0e-6;

/// The longest stretch of video one asset holds: ten minutes of the 720p cut is a few hundred
/// megabytes, well under the size at which the viewer stops showing an asset.
const SEGMENT_S: f64 = 600.0;

/// Encode `duration_s` of `source` from `start_s` to `out` as H.264 in MP4, without B-frames, with
/// a keyframe every second so that scrubbing back decodes little, and without audio.
fn encode(
    source: &VideoSource,
    start_s: f64,
    duration_s: f64,
    out: &Path,
) -> Result<(), VideoError> {
    let output = Command::new("ffmpeg")
        .args([
            "-hide_banner",
            "-loglevel",
            "error",
            "-nostdin",
            "-y",
            "-ss",
        ])
        .arg(format!("{start_s:.3}"))
        .arg("-i")
        .arg(&source.path)
        .arg("-t")
        .arg(format!("{duration_s:.3}"))
        .arg("-vf")
        .arg(format!("scale=-2:'min({},ih)'", source.height))
        .args([
            "-map",
            "0:v:0",
            "-fps_mode",
            "passthrough",
            "-an",
            "-c:v",
            "libx264",
            "-preset",
            "veryfast",
            "-crf",
            "28",
            "-bf",
            "0",
            "-g",
            "60",
            "-pix_fmt",
            "yuv420p",
            "-movflags",
            "+faststart",
        ])
        .arg(out)
        .output()
        .map_err(VideoError::Spawn)?;
    if !output.status.success() {
        return Err(VideoError::Ffmpeg {
            status: output.status,
            stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
        });
    }
    Ok(())
}

/// Where a cut's frames go on the recording's clock.
struct Placement<'a> {
    /// The video's first frame on the wall clock, milliseconds since the Unix epoch.
    video_start_unix_ms: f64,
    wall: &'a WallClock,
    /// The earliest recording time a frame is placed at: the stretch's first frame, or none when
    /// the stretch starts the take and the video before it is kept.
    earliest_ns: i64,
    /// Places each frame at the game frame it shows, when the take has a frame map.
    stream: Option<Placer<'a>>,
}

impl Placement<'_> {
    /// Where the frame `video_s` seconds into the video goes: its recording time, nanoseconds, and
    /// its wall-clock time, milliseconds since the Unix epoch. `None` when the frame is not placed.
    fn place(&mut self, video_s: f64) -> Option<(i64, f64)> {
        if let Some(stream) = &mut self.stream {
            return stream
                .place(video_s)
                .map(|placed| (placed.recording_ns, placed.unix_ms));
        }
        let unix_ms = self.video_start_unix_ms + video_s * 1000.0;
        Some((self.wall.recording_ns(unix_ms)?, unix_ms))
    }
}

fn log_cut(
    context: &Context<'_>,
    cut: &Path,
    start_s: f64,
    placement: &mut Placement<'_>,
    first_segment: bool,
) -> Result<usize, VideoError> {
    let asset = AssetVideo::from_file_path(cut).map_err(|error| VideoError::Read {
        path: cut.to_owned(),
        error,
    })?;
    let pts = asset
        .read_frame_timestamps_nanos()
        .map_err(|error| VideoError::Frames(error.to_string()))?;
    let (first, last) = (
        context.frames[0].time_ns,
        context.frames[context.frames.len() - 1].time_ns,
    );
    let mut timestamps = Vec::new();
    let mut times = Vec::new();
    let mut walls = Vec::new();
    for pts in pts {
        let Some((time_ns, unix_ms)) = placement.place(start_s + pts as f64 / 1.0e9) else {
            continue;
        };
        if !(placement.earliest_ns..=last as i64).contains(&time_ns) {
            continue;
        }
        timestamps.push(VideoTimestamp::from_nanos(pts));
        times.push(time_ns);
        walls.push((unix_ms * 1.0e6) as i64);
    }
    let placed = timestamps.len();
    let Some((&asset_time, &asset_wall)) = times.first().zip(walls.first()) else {
        return Ok(0);
    };
    // Logged at the segment's first frame rather than statically, so each segment, and each
    // stretch exported under one recording id, keeps its own cut. The stretch's first segment is
    // logged at the stretch's start, or at its own first frame when the video starts before the
    // stretch, so the video panel has its asset from the first frame on.
    let at = if first_segment {
        asset_time.min(first as i64)
    } else {
        asset_time
    };
    match u64::try_from(at) {
        Ok(at) => context.set_time(at),
        // Only the video reaches before the first frame, and its own wall clock places it.
        Err(_) => context.set_time_before_start(at, asset_wall),
    }
    context.rec.log("video", &asset).map_err(VideoError::Log)?;
    context.rec.reset_time();
    context
        .rec
        .send_columns(
            "video",
            [
                TimeColumn::new_duration_nanos(TIMELINE, times),
                TimeColumn::new_timestamp_nanos_since_epoch(WALL_TIMELINE, walls),
            ],
            VideoFrameReference::update_fields()
                .with_many_timestamp(timestamps)
                .columns_of_unit_batches()
                .map_err(|error| VideoError::Log(error.into()))?,
        )
        .map_err(VideoError::Log)?;
    Ok(placed)
}
