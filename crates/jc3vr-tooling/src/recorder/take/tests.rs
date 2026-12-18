#[cfg(feature = "static-ffmpeg")]
use std::{
    fs,
    path::PathBuf,
    sync::atomic::AtomicU64,
    time::{Duration, Instant},
};

use jc3vr_core::frame_timing::Slot;
use pretty_assertions::assert_eq;
use serde_json::{Value, json};

use super::*;
#[cfg(feature = "static-ffmpeg")]
use crate::recorder::{
    layout::{Arrangement, MIN_EYE_WIDTH, StreamLayout, VideoFormat},
    pacing::Repeats,
    stream::{FrameStamp, VideoFrame},
};

#[test]
fn sidecar_lines_carry_frames_and_markers_in_order() {
    let mut out = Vec::new();
    write_record(&mut out, &Record::Frame(Box::new(frame(7)))).unwrap();
    write_record(
        &mut out,
        &Record::Marker {
            frame: 8,
            marker: marker(1),
        },
    )
    .unwrap();
    let lines: Vec<Value> = String::from_utf8(out)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(lines[0]["frame"], 7);
    assert_eq!(lines[0]["views"][0]["position"], json!([0.0, 1.5, 0.0]));
    assert_eq!(
        lines[0]["timing"],
        json!({
            "frame_ms": 40.0,
            "ticks": 1,
            "mod_ms": 1.66,
            "xr_ms": 0.4,
            "engine_ms": 28.0,
            "wait_ms": 9.9,
            "tail_ms": 0.12,
            "top": "sim_head",
            "top_ms": 14.94,
        })
    );
    assert_eq!(lines[1]["frame"], 8);
    assert_eq!(lines[1]["marker"]["index"], 1);
}

#[test]
fn the_camera_and_the_room_panel_are_written_when_there_are_any() {
    let record = frame(1);
    let value = serde_json::to_value(FrameLine::new(&record)).unwrap();
    assert_eq!(
        value["camera"],
        json!({"position": [8260.5, 1487.25, -4285.75], "orientation": [0.0, 0.5, 0.0, 0.5]})
    );
    assert_eq!(
        value["panel"],
        json!({
            "center": [0.0, 1.5, -2.0],
            "orientation": [0.0, 0.0, 0.0, 1.0],
            "size_m": [3.5, 2.0],
            "opacity": 1.0,
        })
    );

    // In play there is neither, and the keys are left out rather than written as null.
    let without = FrameRecord {
        camera: None,
        panel: None,
        ..frame(2)
    };
    let value = serde_json::to_value(FrameLine::new(&without)).unwrap();
    assert!(value.get("camera").is_none());
    assert!(value.get("panel").is_none());
}

#[cfg(feature = "static-ffmpeg")]
#[test]
fn a_local_take_encodes_eye_frames_into_the_take_folder() {
    let folder = TempFolder::new();
    let mut take = Take::spawn(TakeRequest {
        stamp: "2026-11-01_10-00-00_000".to_owned(),
        folder: folder.0.clone(),
    })
    .unwrap();
    let video = Arc::clone(take.video().expect("a take has a video channel"));
    let format = VideoFormat {
        layout: StreamLayout::new(MIN_EYE_WIDTH, MIN_EYE_WIDTH, 0, Arrangement::SideBySide)
            .unwrap(),
        frame_rate: 30,
    };
    video.publish(format);
    let deadline = Instant::now() + Duration::from_secs(5);
    while !video.streaming() {
        assert!(Instant::now() < deadline, "the encoder did not open");
        std::thread::sleep(Duration::from_millis(5));
    }
    for frame in 0..3 {
        assert!(
            video
                .send(VideoFrame {
                    repeats: Repeats::of(0),
                    image: Some((
                        vec![frame as u8 * 40; format.layout.frame_len()],
                        FrameStamp {
                            frame,
                            unix_ms: 1_700_000_000_123 + i64::from(frame) * 40,
                        },
                    )),
                })
                .is_ok()
        );
    }
    take.finish();
    let completion = await_completion(&mut take);
    assert_eq!(completion.error, None);
    let video_path = folder.0.join("video.mkv");
    assert!(fs::metadata(&video_path).unwrap().len() > 0);
    let metadata: Value =
        serde_json::from_slice(&fs::read(folder.0.join("stream.json")).unwrap()).unwrap();
    assert_eq!(metadata["format"], "jc3vr-capture");
    assert_eq!(metadata["video"], "video.mkv");
    assert_eq!(
        metadata["video_start_unix_ms"],
        json!(1_700_000_000_123_i64)
    );
}

fn frame(index: u32) -> FrameRecord {
    let eye = CaptureEyeView {
        position: [0.0, 1.5, 0.0],
        orientation: [0.0, 0.0, 0.0, 1.0],
        fov: [-1.0, 0.75, 0.5, -1.0],
    };
    FrameRecord {
        frame: index,
        unix_ms: 1_700_000_000_123,
        game_run_time_us: Some(42),
        views: Some(CaptureViews {
            eyes: [eye; 2],
            predicted_display_time_ns: 10,
        }),
        timing: Some(FrameBreakdown {
            interval_ns: 40_004_000,
            ticks: 1,
            game_ns: [1_660_000, 400_000, 28_000_000, 9_904_000],
            tail_work_ns: 123_456,
            top: Some((Slot::SimHead, 14_940_000)),
        }),
        camera: Some(PoseSample {
            position: [8260.5, 1487.25, -4285.75],
            orientation: [0.0, 0.5, 0.0, 0.5],
        }),
        panel: Some(PanelSample {
            center: [0.0, 1.5, -2.0],
            orientation: [0.0, 0.0, 0.0, 1.0],
            size_m: [3.5, 2.0],
            opacity: 1.0,
        }),
    }
}

fn marker(index: u32) -> Marker {
    Marker {
        index,
        stamp: "2026-11-01_10-00-00_000".to_owned(),
        unix_ms: 1_700_000_000_123,
        game_run_time_us: Some(42),
        label: String::new(),
    }
}

#[cfg(feature = "static-ffmpeg")]
fn await_completion(take: &mut Take) -> Completion {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !take.is_finished() {
        assert!(Instant::now() < deadline, "the take thread did not exit");
        std::thread::sleep(Duration::from_millis(5));
    }
    take.poll_completion().expect("the take completed")
}

#[cfg(feature = "static-ffmpeg")]
struct TempFolder(PathBuf);

#[cfg(feature = "static-ffmpeg")]
impl TempFolder {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let path = std::env::temp_dir().join(format!(
            "jc3vr-take-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}

#[cfg(feature = "static-ffmpeg")]
impl Drop for TempFolder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
