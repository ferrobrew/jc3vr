#![cfg(feature = "static-ffmpeg")]

use std::{fs, path::PathBuf, sync::atomic::AtomicU64};

use pretty_assertions::assert_eq;
use serde_json::{Value, json};

use super::*;
use crate::recorder::layout::{Arrangement, MIN_EYE_WIDTH, StreamLayout};

struct TempFolder(PathBuf);

impl TempFolder {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let path = std::env::temp_dir().join(format!(
            "jc3vr-stream-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn writer(&self) -> Writer {
        Writer::spawn(&self.0, "2026-11-01_10-00-00_000".to_owned()).unwrap()
    }

    fn lines(&self) -> Vec<Value> {
        fs::read_to_string(self.0.join("frame_map.jsonl"))
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }

    /// The complete lines on disk now, which a running writer may have partly written.
    fn lines_so_far(&self) -> usize {
        fs::read_to_string(self.0.join("frame_map.jsonl")).map_or(0, |text| {
            text.lines().filter(|line| line.ends_with('}')).count()
        })
    }
}

impl Drop for TempFolder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn small_format() -> VideoFormat {
    VideoFormat {
        layout: StreamLayout::new(MIN_EYE_WIDTH, MIN_EYE_WIDTH, 0, Arrangement::SideBySide)
            .expect("a layout"),
        frame_rate: 30,
    }
}

fn image(format: &VideoFormat, fill: u8) -> Vec<u8> {
    vec![fill; format.layout.frame_len()]
}

/// The stamp of take frame `frame`, drawn 40 ms after the previous one.
fn stamp(frame: u32) -> FrameStamp {
    FrameStamp {
        frame,
        unix_ms: 1_700_000_000_000 + i64::from(frame) * 40,
    }
}

fn wait_until(mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !done() {
        assert!(Instant::now() < deadline, "timed out");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn repeats_resend_the_previous_image_and_the_sidecar_names_each_frames_source() {
    let folder = TempFolder::new();
    let mut writer = folder.writer();
    let channel = Arc::clone(writer.channel());
    channel.publish(small_format());
    wait_until(|| channel.streaming());

    for frame in [
        VideoFrame {
            repeats: Repeats::of(2),
            image: None,
        },
        VideoFrame {
            repeats: Repeats::of(0),
            image: Some((image(&small_format(), 10), stamp(3))),
        },
        VideoFrame {
            repeats: Repeats::of(2),
            image: None,
        },
        VideoFrame {
            repeats: Repeats::of(1),
            image: Some((image(&small_format(), 20), stamp(8))),
        },
    ] {
        assert!(channel.send(frame).is_ok());
        wait_until(|| channel.stats().queued.load(Ordering::Relaxed) == 0);
    }
    assert!(writer.finish(Duration::from_secs(5)));
    assert_eq!(writer.error(), None);

    assert_eq!(
        folder.lines(),
        [
            json!({"stream_frame": 0, "frame": 3, "repeat": false}),
            json!({"stream_frame": 1, "frame": 3, "repeat": true}),
            json!({"stream_frame": 2, "frame": 3, "repeat": true}),
            json!({"stream_frame": 3, "frame": 3, "repeat": true}),
            json!({"stream_frame": 4, "frame": 8, "repeat": false}),
        ]
    );
    let stats = channel.stats();
    assert_eq!(stats.written.load(Ordering::Relaxed), 5);
    assert_eq!(stats.repeated.load(Ordering::Relaxed), 3);
    assert!(writer.wrote_frames());
    assert!(fs::metadata(folder.0.join("video.mkv")).unwrap().len() > 0);
}

/// Each repeat is counted under its cause as well as in the total.
#[test]
fn repeats_are_counted_by_cause() {
    let folder = TempFolder::new();
    let mut writer = folder.writer();
    let channel = Arc::clone(writer.channel());
    channel.publish(small_format());
    wait_until(|| channel.streaming());

    let causes = Repeats {
        slow_frame: 2,
        readback: 1,
        backlog: 1,
        clock: 3,
    };
    for frame in [
        VideoFrame {
            repeats: Repeats::default(),
            image: Some((image(&small_format(), 10), stamp(1))),
        },
        VideoFrame {
            repeats: causes,
            image: None,
        },
    ] {
        assert!(channel.send(frame).is_ok());
        wait_until(|| channel.stats().queued.load(Ordering::Relaxed) == 0);
    }
    assert!(writer.finish(Duration::from_secs(5)));
    assert_eq!(writer.error(), None);

    let stats = channel.stats();
    assert_eq!(stats.repeats(), causes);
    assert_eq!(stats.repeated.load(Ordering::Relaxed), 7);
    assert_eq!(stats.written.load(Ordering::Relaxed), 8);
}

/// The video's start is when its first image was drawn, however late the writer got to it, so a
/// stream that starts frames into the take still lines up with the sidecar.
#[test]
fn the_video_starts_when_its_first_image_was_drawn() {
    let folder = TempFolder::new();
    let mut writer = folder.writer();
    let channel = Arc::clone(writer.channel());
    channel.publish(small_format());
    wait_until(|| channel.streaming());

    for frame in [
        VideoFrame {
            repeats: Repeats::of(1),
            image: None,
        },
        VideoFrame {
            repeats: Repeats::of(0),
            image: Some((image(&small_format(), 10), stamp(120))),
        },
        VideoFrame {
            repeats: Repeats::of(0),
            image: Some((image(&small_format(), 20), stamp(122))),
        },
    ] {
        assert!(channel.send(frame).is_ok());
    }
    assert!(writer.finish(Duration::from_secs(5)));
    assert_eq!(writer.error(), None);

    let metadata: Value =
        serde_json::from_slice(&fs::read(folder.0.join("stream.json")).unwrap()).unwrap();
    assert_eq!(metadata["video_start_unix_ms"], json!(stamp(120).unix_ms));
    assert_eq!(
        folder.lines()[0],
        json!({"stream_frame": 0, "frame": 120, "repeat": false})
    );
}

#[test]
fn frames_before_the_encoder_opens_are_dropped_and_counted() {
    let folder = TempFolder::new();
    let mut writer = folder.writer();
    let channel = Arc::clone(writer.channel());
    assert!(!channel.streaming());
    assert!(
        channel
            .send(VideoFrame {
                repeats: Repeats::of(0),
                image: Some((image(&small_format(), 1), stamp(0))),
            })
            .is_ok()
    );
    wait_until(|| channel.stats().dropped.load(Ordering::Relaxed) == 1);
    assert!(writer.finish(Duration::from_secs(5)));
    assert!(!writer.wrote_frames());
    assert!(matches!(
        channel.send(VideoFrame {
            repeats: Repeats::of(0),
            image: None
        }),
        Err(QueueError::Closed)
    ));
}

#[test]
fn a_full_queue_hands_the_frame_back() {
    let folder = TempFolder::new();
    let mut writer = folder.writer();
    let channel = Arc::clone(writer.channel());
    let mut refused = None;
    for i in 0..10_000u32 {
        match channel.send(VideoFrame {
            repeats: Repeats::of(0),
            image: Some((image(&small_format(), 0), stamp(i))),
        }) {
            Ok(()) => {}
            Err(QueueError::Full(frame)) => {
                refused = Some(frame);
                break;
            }
            Err(QueueError::Closed) => panic!("the queue closed"),
        }
    }
    let frame = refused.expect("the queue fills");
    assert_eq!(
        frame.image.map(|(buffer, _)| buffer.len()),
        Some(small_format().layout.frame_len())
    );
    assert!(writer.finish(Duration::from_secs(5)));
}

/// A take that ends in a crash never finishes its writer, so the frame map has to reach the file
/// while the take runs, not only when it stops.
#[test]
fn the_frame_map_reaches_the_file_while_the_take_runs() {
    let folder = TempFolder::new();
    let mut writer = folder.writer();
    let channel = Arc::clone(writer.channel());
    channel.publish(small_format());
    wait_until(|| channel.streaming());

    for frame in 0..3 {
        assert!(
            channel
                .send(VideoFrame {
                    repeats: Repeats::of(0),
                    image: Some((image(&small_format(), 10), stamp(frame))),
                })
                .is_ok()
        );
    }
    // The writer is still running: nothing has finished it.
    wait_until(|| folder.lines_so_far() == 3);
    assert!(writer.finish(Duration::from_secs(5)));
}
