use glam::Vec3;
use jc3vr_view::vr::pose_control::PoseValues;

use super::*;

mod motion;
mod pose;
mod readiness;
mod restoration;

fn observation(state: &State, ordinal: i64) -> FrameObservation {
    FrameObservation {
        mode: state.mode.unwrap(),
        engine_dimensions: (4096, 2048),
        target_dimensions: (4096, 2048),
        single_pass: state.mode == Some(Mode::SinglePass),
        camera_frozen: true,
        horizon_map_ready: true,
        shaders_current: true,
        frame_identity: Some(ordinal),
        generation: state.generation,
        pose: None,
    }
}

fn warming(mode: Mode, frames: u32) -> State {
    let mut state = State::new();
    state.mode = Some(mode);
    state.generation = 7;
    state.warmup_frames = frames;
    state
}

fn active(id: &str) -> Active {
    Active {
        id: RequestId::parse(id).unwrap(),
        started: Instant::now(),
    }
}

fn base_pose() -> PoseValues {
    PoseValues {
        position: Vec3::new(12.5, 2.25, -37.75),
        yaw_deg: 24.0,
        pitch_deg: -11.0,
        roll_deg: 6.0,
    }
}

fn motion_request(period_frames: u32) -> MotionRequest {
    MotionRequest::new(
        RequestId::parse("motion-sweep").unwrap(),
        period_frames,
        10.0,
        5.0,
        2.5,
    )
    .unwrap()
}

fn motion_state(mode: Mode, warmup_frames: u32, period_frames: u32) -> State {
    let mut state = warming(mode, warmup_frames);
    let request = motion_request(period_frames);
    state.requested_motion = Some(request.clone());
    state.motion = Some(MotionState::new(request));
    state
}

fn complete_motion_frame(state: &mut State, frame: i64, base: PoseValues, applied: PoseValues) {
    let request = state.requested_motion.clone().unwrap();
    let observed = observation(state, frame);
    state.complete_motion(&request, observed, Some((base, applied)), true);
}
