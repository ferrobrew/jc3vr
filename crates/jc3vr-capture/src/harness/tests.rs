use super::*;
use crate::{
    harness::capture::{eligible, required_eyes},
    testing::visual::VisualMetadata,
};

#[test]
fn busy_requests_do_not_coalesce_or_replace_the_capture() {
    let folder = TestFolder::new();
    let mut state = folder.state(Phase::Pending);
    admit(
        &mut state,
        RequestId::parse("second-id").unwrap(),
        folder.0.clone(),
        None,
        test_readiness(),
        None,
    );
    let result: serde_json::Value =
        serde_json::from_slice(&std::fs::read(folder.0.join("second-id.json")).unwrap()).unwrap();
    assert_eq!(result["state"], "failed");
    assert!(result["error"].as_str().unwrap().contains("outstanding"));
    assert_eq!(state.active.as_ref().unwrap().id.0, "test-id");
    admit(
        &mut state,
        RequestId::parse("test-id").unwrap(),
        folder.0.clone(),
        None,
        test_readiness(),
        None,
    );
    assert!(!folder.result().exists());
    assert!(matches!(state.active.unwrap().phase, Phase::Pending));
}

#[test]
fn writer_completion_is_the_only_success_acknowledgement() {
    let folder = TestFolder::new();
    let (sender, receiver) = std::sync::mpsc::channel();
    let mut state = folder.state(Phase::Writing(receiver));
    let now = state.active.as_ref().unwrap().started;
    advance(&mut state, now, None);
    assert!(!folder.result().exists());
    sender
        .send(Ok(folder.0.join("capture.png")).into())
        .unwrap();
    advance(&mut state, now, None);
    let result: serde_json::Value =
        serde_json::from_slice(&std::fs::read(folder.result()).unwrap()).unwrap();
    assert_eq!(result["state"], "completed");
    assert!(state.active.is_none());
}

#[test]
fn writer_failures_and_timeouts_never_acknowledge_success() {
    for writer_failure in [true, false] {
        let folder = TestFolder::new();
        let (sender, receiver) = std::sync::mpsc::channel();
        let mut state = folder.state(Phase::Writing(receiver));
        let started = state.active.as_ref().unwrap().started;
        if writer_failure {
            sender
                .send(Err("metadata write failed".to_owned()).into())
                .unwrap();
        }
        advance(&mut state, started + TIMEOUT, None);
        let result: serde_json::Value =
            serde_json::from_slice(&std::fs::read(folder.result()).unwrap()).unwrap();
        assert_eq!(result["state"], "failed");
        assert!(result["error"].is_string());
        if !writer_failure {
            assert!(state.active.is_some());
            sender
                .send(Ok(folder.0.join("capture.png")).into())
                .unwrap();
            advance(&mut state, started + TIMEOUT, None);
            let unchanged: serde_json::Value =
                serde_json::from_slice(&std::fs::read(folder.result()).unwrap()).unwrap();
            assert_eq!(result, unchanged);
        }
        assert!(state.active.is_none());
    }
}

#[test]
fn pending_timeout_includes_latest_readiness_and_releases_admission() {
    let folder = TestFolder::new();
    let mut state = folder.state(Phase::Pending);
    let started = state.active.as_ref().unwrap().started;
    advance(
        &mut state,
        started + TIMEOUT,
        Some(Readiness {
            gameplay_ready: false,
            ..test_readiness()
        }),
    );
    let result: serde_json::Value =
        serde_json::from_slice(&std::fs::read(folder.result()).unwrap()).unwrap();
    assert_eq!(result["state"], "failed");
    assert_eq!(result["gameplay_ready"], false);
    assert!(state.active.is_none());
}

fn test_readiness() -> Readiness {
    Readiness {
        gameplay_ready: true,
        xr_session_running: true,
        xr_frame_rendering: true,
        build_stamp: "test-build",
    }
}

struct TestFolder(PathBuf);

impl TestFolder {
    fn new() -> Self {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let path = std::env::temp_dir().join(format!(
            "jc3vr-harness-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn result(&self) -> PathBuf {
        self.0.join("test-id.json")
    }

    fn state(&self, phase: Phase) -> State {
        State {
            active: Some(Active {
                id: RequestId::parse("test-id").unwrap(),
                folder: self.0.clone(),
                started: Instant::now(),
                after: None,
                phase,
                result: CaptureMetadata {
                    id: "test-id".to_owned(),
                    state: CaptureState::Failed,
                    readiness: test_readiness(),
                    capture: None,
                    error: None,
                },
                reported: false,
                target_phase: None,
                options: CaptureRequest::default(),
                diagnostic_frame: None,
            }),
            eyes: [None; 2],
            ordinal: 0,
        }
    }
}

impl Drop for TestFolder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn isolated_capture_requires_only_the_selected_physical_eye() {
    for eye in 0..2 {
        let fresh = required_eyes(Some(eye));
        assert!(eligible(
            true,
            true,
            true,
            Some(2),
            Some(1),
            fresh,
            Some(eye)
        ));
        assert!(!eligible(
            true,
            true,
            true,
            Some(2),
            Some(1),
            fresh,
            Some(1 - eye)
        ));
    }
}

#[test]
fn capture_requires_gameplay_a_live_frame_and_two_fresh_eyes() {
    assert!(eligible(
        true,
        true,
        true,
        Some(2),
        Some(1),
        [true; 2],
        None
    ));
    for fresh in [[false, false], [true, false], [false, true]] {
        assert!(!eligible(true, true, true, Some(2), Some(1), fresh, None));
    }
    assert!(!eligible(
        false,
        true,
        true,
        Some(2),
        Some(1),
        [true; 2],
        None
    ));
    assert!(!eligible(
        true,
        false,
        true,
        Some(2),
        Some(1),
        [true; 2],
        None
    ));
    assert!(!eligible(
        true,
        true,
        false,
        Some(2),
        Some(1),
        [true; 2],
        None
    ));
    assert!(!eligible(true, true, true, None, Some(1), [true; 2], None));
    assert!(!eligible(
        true,
        true,
        true,
        Some(1),
        Some(1),
        [true; 2],
        None
    ));
}
#[test]
fn motion_capture_gate_requires_the_phase_full_cycle_and_eight_prior_frames() {
    assert!(motion_capture_gate(&motion_visual(7, 1, 8, 42), 7, 42).is_ok());
    assert!(motion_capture_gate(&motion_visual(7, 0, 8, 42), 7, 42).is_err());
    assert!(motion_capture_gate(&motion_visual(7, 1, 7, 42), 7, 42).is_err());
    assert!(motion_capture_gate(&motion_visual(6, 1, 8, 42), 7, 42).is_err());
    assert!(motion_capture_gate(&motion_visual(7, 1, 8, 41), 7, 42).is_err());
    let mut errored = motion_visual(7, 1, 8, 42);
    errored.error = Some("visual motion: missing stamp".to_owned());
    assert!(motion_capture_gate(&errored, 7, 42).is_err());
    let mut not_ready = motion_visual(7, 1, 8, 42);
    not_ready.ready = false;
    assert!(motion_capture_gate(&not_ready, 7, 42).is_err());
    let mut no_motion = motion_visual(7, 1, 8, 42);
    no_motion.motion = None;
    assert!(motion_capture_gate(&no_motion, 7, 42).is_err());
}

fn motion_visual(phase: u32, cycle: u64, history: usize, frame: i64) -> VisualMetadata {
    use crate::testing::visual::{
        DiagnosticProfile, MotionMetadata, MotionRequest, PoseTransform,
        RequestId as VisualRequestId, motion::MotionHistoryEntry,
    };
    let request = MotionRequest::new(
        VisualRequestId::parse("motion-sweep").unwrap(),
        32,
        10.0,
        5.0,
        2.5,
    )
    .unwrap();
    VisualMetadata {
        generation: 1,
        mode: Some(RenderMode::Multipass),
        profile: DiagnosticProfile::ControlledV3,
        visual_overrides: None,
        shader_build: None,
        shader_identity: jc3vr_render::stereo::single_pass::shader_identity::status(),
        ready: true,
        paused: true,
        frozen: true,
        error: None,
        warmup_frames: 1,
        completed_frames: 1,
        configure_frames: 1,
        engine_dimensions: Some((4096, 2048)),
        pose: None,
        environment: None,
        exposure: None,
        headset: None,
        motion: Some(MotionMetadata {
            request,
            phase,
            cycle,
            rendered_frame: frame,
            history: (0..history)
                .map(|index| MotionHistoryEntry {
                    phase: index as u32,
                    rendered_frame: frame - (history - index) as i64,
                    applied: PoseTransform {
                        position: [0.0; 3],
                        orientation: [0.0, 0.0, 0.0, 1.0],
                    },
                })
                .collect(),
        }),
    }
}
