//! The take's stick windows, found as the round-2 research found them, and the gait replayed over
//! each from a lead-in before it to a tail after it.

use body_rig::stick_gait::{BackwardCap, Capped, GaitFrame, GaitTuning, Legs, StickGait};
use glam::{Vec2, Vec3};

use crate::gait_eval::{
    measure::{Row, Zone},
    reach::{DrawnLegs, LEG_M, model_hips},
    samples::Sample,
};

/// A stick window: the stretch the stick walks Rico, and the stretch replayed around it.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub struct Window {
    /// The stick's stretch, first and last sample.
    pub start: usize,
    pub end: usize,
    /// The replayed stretch, first and last sample: the stick's stretch with as much of the
    /// lead-in and the tail as Rico stays on foot for.
    pub from: usize,
    pub to: usize,
}

/// Every stick window: on foot, the stick's velocity over `STICK_MPS`, the head under `HEAD_MPS`
/// in the room, for at least `MIN_S`, bridging gaps up to `BRIDGE_S`; replayed from `lead_s`
/// before it to `tail_s` after it.
pub fn find(samples: &[Sample], lead_s: f64, tail_s: f64) -> Vec<Window> {
    let head_speed = head_speeds(samples);
    let qualifies: Vec<bool> = samples
        .iter()
        .zip(&head_speed)
        .map(|(sample, head)| {
            sample.on_foot
                && sample.stick.length() > STICK_MPS
                && head.is_some_and(|h| h < HEAD_MPS)
        })
        .collect();
    let mut windows = Vec::new();
    let mut i = 0;
    while i < samples.len() {
        if !qualifies[i] {
            i += 1;
            continue;
        }
        let start = i;
        let mut end = i;
        let mut j = i + 1;
        while j < samples.len() && samples[j].time_s - samples[end].time_s <= BRIDGE_S {
            if qualifies[j] {
                end = j;
            }
            j += 1;
        }
        if samples[end].time_s - samples[start].time_s >= MIN_S {
            let contiguous = |a: usize, b: usize| {
                samples[b].on_foot && (samples[b].time_s - samples[a].time_s).abs() < MAX_GAP_S
            };
            let mut from = start;
            while from > 0
                && contiguous(from, from - 1)
                && samples[start].time_s - samples[from - 1].time_s <= lead_s
            {
                from -= 1;
            }
            let mut to = end;
            while to + 1 < samples.len()
                && contiguous(to, to + 1)
                && samples[to + 1].time_s - samples[end].time_s <= tail_s
            {
                to += 1;
            }
            windows.push(Window {
                start,
                end,
                from,
                to,
            });
        }
        i = end + 1;
    }
    windows
}

/// The gait replayed over a window's samples. The gait travels by the stick locomotion's velocity
/// while Rico is on foot, as the live gait does on the ground, and by the root's velocity from
/// `velocities` otherwise; the rows carry the root's. `cap` is the backward cap the travel was held
/// to, if any; the stick is turned by the head's heading, as the take's was.
pub fn replay(
    samples: &[Sample],
    velocities: &[Vec2],
    window: &Window,
    tuning: &GaitTuning,
    cap: Option<&BackwardCap>,
) -> Vec<Row> {
    let mut gait = StickGait::new();
    (window.from..=window.to)
        .map(|i| {
            let sample = &samples[i];
            let dt_s = if i == window.from {
                FIRST_DT_S
            } else {
                (sample.time_s - samples[i - 1].time_s).clamp(0.0, MAX_DT_S) as f32
            };
            let head = sample.head.unwrap_or(sample.facing);
            // As the live gait does, the gait's root is the floor point under the pelvis.
            let root = sample.pelvis.map_or(sample.root, |pelvis| {
                Vec3::new(pelvis.x, sample.root.y, pelvis.z)
            });
            let hips = sample
                .hips
                .unwrap_or_else(|| model_hips(root, sample.facing, 0.0));
            let legs_m = sample.legs_m.unwrap_or([LEG_M; 2]);
            let output = gait.advance(
                &GaitFrame {
                    dt_s,
                    root,
                    velocity: if sample.on_foot && sample.stick.is_finite() {
                        sample.stick
                    } else {
                        velocities[i]
                    },
                    facing: sample.facing,
                    head,
                    capped: cap.map(|cap| Capped {
                        cap: *cap,
                        stick_forward: head,
                    }),
                    clip_ankles: sample.ankles,
                    legs: Some(Legs {
                        hips,
                        leg_m: legs_m[0].min(legs_m[1]),
                    }),
                    held: None,
                    ground: [None; 2],
                    // As the live gate does where the IK body takes the standing body after a stop.
                    hold_at_stop: true,
                },
                tuning,
            );
            let zone = if i < window.start {
                Zone::Start
            } else if i > window.end {
                Zone::Stop
            } else {
                Zone::Window
            };
            Row::reaching(Row {
                time_s: sample.time_s,
                zone,
                root: sample.root,
                velocity: velocities[i],
                facing: sample.facing,
                head,
                today: sample.ankles,
                hips,
                legs: DrawnLegs::of(hips, legs_m, root, &output),
                output,
                reached: output.ankles,
            })
        })
        .collect()
}

/// The stick's least speed in a window, metres per second.
const STICK_MPS: f32 = 0.7;
/// The head's greatest speed in the room in a window, metres per second.
const HEAD_MPS: f32 = 0.4;
/// The shortest window, seconds.
const MIN_S: f64 = 1.5;
/// The longest gap a window bridges, seconds.
const BRIDGE_S: f64 = 0.1;
/// The longest gap between two poses the replay runs across, seconds.
const MAX_GAP_S: f64 = 0.2;
/// The head's speed is measured over this either side of a sample, seconds.
const HEAD_HALF_S: f64 = 0.13;
/// The replay's first step, seconds.
const FIRST_DT_S: f32 = 1.0 / 60.0;
/// The longest step the replay takes, seconds.
const MAX_DT_S: f64 = 0.1;

/// The head's horizontal speed in the cockpit at each sample.
fn head_speeds(samples: &[Sample]) -> Vec<Option<f32>> {
    (0..samples.len())
        .map(|i| {
            let time = samples[i].time_s;
            let first = (0..i)
                .rev()
                .take_while(|&j| time - samples[j].time_s <= HEAD_HALF_S)
                .last()
                .unwrap_or(i);
            let last = (i + 1..samples.len())
                .take_while(|&j| samples[j].time_s - time <= HEAD_HALF_S)
                .last()
                .unwrap_or(i);
            let (a, b) = (samples[first].head_cockpit?, samples[last].head_cockpit?);
            let span = samples[last].time_s - samples[first].time_s;
            (span > 0.0).then(|| {
                let moved = b - a;
                Vec3::new(moved.x, 0.0, moved.z).length() / span as f32
            })
        })
        .collect()
}
