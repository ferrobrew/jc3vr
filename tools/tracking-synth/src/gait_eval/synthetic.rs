//! The gait driven by synthetic travel: Rico facing ahead with the head on the facing, travelling
//! in one direction at one speed from a standstill to a standstill, and travelling with the
//! direction swept round at a steady speed, against the clip model's ankles.

use body_rig::{
    math::angle::forward,
    stick_gait::{GaitFrame, GaitTuning, StickGait},
};
use glam::{Vec2, Vec3};

use crate::gait_eval::{
    clip::ClipModel,
    measure::{Measures, Row, Zone},
};

/// The directions a case travels, degrees from the facing, to the left; the right mirrors them.
pub const TRAVELS_DEG: [f32; 9] = [0.0, 30.0, 45.0, 60.0, 90.0, 120.0, 135.0, 150.0, 180.0];
/// The speeds a case travels at, metres per second.
pub const SPEEDS: [f32; 5] = [0.8, 1.4, 2.2, 3.5, 5.5];
/// The speeds a sweep travels at, metres per second.
pub const SWEEP_SPEEDS: [f32; 3] = [1.2, 2.5, 5.0];

/// One direction at one speed.
#[derive(Debug, Clone)]
pub struct Case {
    pub travel_deg: f32,
    pub speed: f32,
    pub measures: Measures,
}

/// The direction swept round at one speed.
#[derive(Debug, Clone)]
pub struct Sweep {
    pub speed: f32,
    pub measures: Measures,
}

/// Every case.
pub fn cases(tuning: &GaitTuning) -> Vec<Case> {
    SPEEDS
        .iter()
        .flat_map(|&speed| TRAVELS_DEG.iter().map(move |&travel| (travel, speed)))
        .map(|(travel_deg, speed)| {
            let rows = drive(tuning, CASE_S, |time| {
                let ramp = ((time - STAND_S) / RAMP_S).clamp(0.0, 1.0)
                    * ((STAND_S + RAMP_S + CRUISE_S + RAMP_S - time) / RAMP_S).clamp(0.0, 1.0);
                let zone = if time < STAND_S + RAMP_S + SETTLE_IN_S {
                    Zone::Start
                } else if time < STAND_S + RAMP_S + CRUISE_S {
                    Zone::Window
                } else {
                    Zone::Stop
                };
                (travel_deg.to_radians(), speed * ramp, zone)
            });
            let mut measures = Measures::default();
            measures.add(&rows, tuning);
            Case {
                travel_deg,
                speed,
                measures,
            }
        })
        .collect()
}

/// Every sweep.
pub fn sweeps(tuning: &GaitTuning) -> Vec<Sweep> {
    SWEEP_SPEEDS
        .iter()
        .map(|&speed| {
            let rows = drive(tuning, RAMP_S + SWEEP_S, |time| {
                let ramp = (time / RAMP_S).clamp(0.0, 1.0);
                let turned = ((time - RAMP_S) / SWEEP_S).clamp(0.0, 1.0) * 360.0;
                let zone = if time < RAMP_S {
                    Zone::Start
                } else {
                    Zone::Window
                };
                (turned.to_radians(), speed * ramp, zone)
            });
            let mut measures = Measures::default();
            measures.add(&rows, tuning);
            Sweep { speed, measures }
        })
        .collect()
}

/// Drive the gait for `seconds` with the travel's direction (radians from the facing), speed, and
/// zone that `profile` gives at each time.
fn drive(tuning: &GaitTuning, seconds: f32, profile: impl Fn(f32) -> (f32, f32, Zone)) -> Vec<Row> {
    let mut gait = StickGait::new();
    let mut clip = ClipModel::default();
    let mut root = Vec3::ZERO;
    let frames = (seconds / DT_S) as usize;
    (0..frames)
        .map(|frame| {
            let time = frame as f32 * DT_S;
            let (travel, speed, zone) = profile(time);
            let velocity: Vec2 = forward(travel) * speed;
            root += Vec3::new(velocity.x, 0.0, velocity.y) * DT_S;
            clip.advance(speed, DT_S, tuning);
            let today = clip.ankles(root, FACING, speed, tuning);
            let output = gait.advance(
                &GaitFrame {
                    dt_s: DT_S,
                    root,
                    velocity,
                    facing: FACING,
                    head: FACING,
                    clip_ankles: today,
                },
                tuning,
            );
            Row {
                time_s: f64::from(time),
                zone,
                root,
                velocity,
                facing: FACING,
                head: FACING,
                today,
                hips: None,
                output,
            }
        })
        .collect()
}

const DT_S: f32 = 1.0 / 60.0;
const FACING: f32 = 0.0;
/// A case: standing, the ramp up, the cruise, the ramp down, and standing again, seconds.
const STAND_S: f32 = 0.5;
const RAMP_S: f32 = 0.4;
const CRUISE_S: f32 = 4.0;
const CASE_S: f32 = STAND_S + RAMP_S + CRUISE_S + RAMP_S + 1.5;
/// How far into the cruise a case's start runs, seconds.
const SETTLE_IN_S: f32 = 0.5;
/// How long a sweep takes to turn the travel once round, seconds.
const SWEEP_S: f32 = 16.0;
