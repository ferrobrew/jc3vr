//! The measures, by the travel's band against the facing and the root's speed: how far the feet
//! slide, how close they come to crossing, how far the chest and neck turn, how the stepper strides,
//! and how smoothly the feet and legs move at starts, stops, hand-overs, and band edges.
//!
//! "Today" is the forward clip as the game plays it, its legs on Rico's facing; "proposed" is the
//! stick gait's.

use body_rig::{
    math::{
        Side,
        angle::{right, wrap},
    },
    stick_gait::{Band, GaitOutput, GaitTuning, Handover, Holder, StepCause},
};
use glam::{Vec2, Vec3};

use crate::gait_eval::reach::DrawnLegs;

/// Where a row lies in its stretch.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum Zone {
    /// The lead-in before the stick's stretch: the start.
    Start,
    /// The stick's stretch.
    Window,
    /// The tail after it: the stop.
    Stop,
}

impl Zone {
    pub const fn label(self) -> &'static str {
        match self {
            Zone::Start => "start",
            Zone::Window => "window",
            Zone::Stop => "stop",
        }
    }
}

/// One replayed frame.
#[derive(Debug, Copy, Clone, PartialEq)]
pub struct Row {
    pub time_s: f64,
    pub zone: Zone,
    pub root: Vec3,
    /// The root's velocity the gait was given, `(x, z)`.
    pub velocity: Vec2,
    pub facing: f32,
    pub head: f32,
    /// Today's ankles: the forward clip's, its legs on the facing.
    pub today: [Vec3; 2],
    /// Today's hips.
    pub hips: [Vec3; 2],
    /// The legs as the proposed gait draws them.
    pub legs: DrawnLegs,
    pub output: GaitOutput,
    /// The proposed ankles as the drawn legs place them: the stepper's held to the leg's length from
    /// the drawn hip, and the turned clip's as they are.
    pub reached: [Vec3; 2],
}

impl Row {
    /// `row` with its feet held to its legs' reach.
    pub fn reaching(mut row: Row) -> Row {
        row.reached = Side::BOTH.map(|side| {
            let i = side.index();
            if row.output.stepper_feet[i] {
                row.legs.reached(side, row.output.ankles[i])
            } else {
                row.output.ankles[i]
            }
        });
        row
    }
}

/// The root's speed, in three classes.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum SpeedClass {
    /// Up to `GaitTuning::walk_to_mps`.
    Walk,
    /// Up to `JOG_TO_MPS`.
    Jog,
    Run,
}

impl SpeedClass {
    pub const ALL: [SpeedClass; 3] = [SpeedClass::Walk, SpeedClass::Jog, SpeedClass::Run];

    pub fn of(speed: f32, tuning: &GaitTuning) -> SpeedClass {
        if speed < tuning.walk_to_mps {
            SpeedClass::Walk
        } else if speed < JOG_TO_MPS {
            SpeedClass::Jog
        } else {
            SpeedClass::Run
        }
    }

    pub const fn index(self) -> usize {
        match self {
            SpeedClass::Walk => 0,
            SpeedClass::Jog => 1,
            SpeedClass::Run => 2,
        }
    }

    pub fn label(self, tuning: &GaitTuning) -> String {
        match self {
            SpeedClass::Walk => format!("walk (< {:.1} m/s)", tuning.walk_to_mps),
            SpeedClass::Jog => format!("jog ({:.1} to {JOG_TO_MPS:.1})", tuning.walk_to_mps),
            SpeedClass::Run => format!("run (≥ {JOG_TO_MPS:.1})"),
        }
    }
}

/// The measures of one band at one speed.
#[derive(Debug, Clone, Default)]
pub struct Bucket {
    pub seconds: f64,
    /// The slower foot's speed over the ground as a share of the root's, today and proposed.
    pub slower_today: Vec<f32>,
    pub slower_proposed: Vec<f32>,
    /// The lower foot's speed as a share of the root's (the round-2 research's measure).
    pub lower_today: Vec<f32>,
    pub lower_proposed: Vec<f32>,
    /// The feet's spread across the legs, right minus left, metres: below zero they cross.
    pub spread_today: Vec<f32>,
    pub spread_proposed: Vec<f32>,
    /// The turn from the legs to the head, and the neck's share of it, degrees.
    pub twist_deg: Vec<f32>,
    pub neck_deg: Vec<f32>,
    /// Seconds the neck turned past its limit.
    pub strained_s: f64,
    /// Seconds by holder: the clip, the stepper, and the hand-over.
    pub held_s: [f64; 3],
    /// The stepper's landings while it held the feet fully, their lengths, and the root's speed at
    /// each.
    pub landings: usize,
    pub step_m: Vec<f32>,
    /// Landings forced by the leash rather than the phase.
    pub leashed: usize,
    /// A stepper-held planted foot's speed over the ground, metres per second: its target's, which
    /// never moves, and the foot's as the drawn leg places it.
    pub planted_target_mps: Vec<f32>,
    pub planted_mps: Vec<f32>,
    /// How far each stepper-held planted foot stands off its target as the drawn leg places it,
    /// metres.
    pub gap_m: Vec<f32>,
    /// How far each stepper-held foot's target stands from the root across the ground, metres.
    pub from_root_m: Vec<f32>,
    /// How far the gait lowers the pelvis for the stepper's feet, metres.
    pub drop_m: Vec<f32>,
    /// Today's hips' height over the root, metres.
    pub hip_m: Vec<f32>,
}

/// How smoothly the feet and the legs move.
#[derive(Debug, Clone, Default)]
pub struct Continuity {
    /// The faster foot's speed over the ground, metres per second, by zone, today and proposed.
    pub steady: [Vec<f32>; 2],
    pub start: [Vec<f32>; 2],
    pub stop: [Vec<f32>; 2],
    /// Within a hand-over between the clip and the stepper.
    pub handover: [Vec<f32>; 2],
    /// Within `EDGE_S` of the travel crossing a band's edge.
    pub edge: [Vec<f32>; 2],
    /// The legs' turn rate in the world, degrees per second: the gait's turn and the facing's.
    pub legs_deg_s: Vec<f32>,
    /// The rate of the gait's own turn of the legs from the facing, degrees per second.
    pub turn_deg_s: Vec<f32>,
    pub engaged: usize,
    pub released: usize,
    pub edges: usize,
    /// Where a foot passes between the clip and the stepper, how far the drawn ankle moves that
    /// frame, and how far the turned clip's ankle moves, metres.
    pub switch_jump_m: Vec<f32>,
    pub switch_clip_m: Vec<f32>,
}

/// All the measures.
#[derive(Debug, Clone, Default)]
pub struct Measures {
    /// By [`Band`] order and [`SpeedClass::index`].
    pub buckets: [[Bucket; 3]; 3],
    pub continuity: Continuity,
}

impl Measures {
    /// Add one replayed stretch's frames.
    pub fn add(&mut self, rows: &[Row], tuning: &GaitTuning) {
        let handover_times: Vec<f64> = rows
            .iter()
            .filter(|row| row.output.handover.is_some())
            .map(|row| row.time_s)
            .collect();
        let edge_times: Vec<f64> = rows
            .windows(2)
            .filter(|pair| {
                pair[0].output.band != pair[1].output.band && pair[1].zone == Zone::Window
            })
            .map(|pair| pair[1].time_s)
            .collect();
        let continuity = &mut self.continuity;
        continuity.edges += edge_times.len();
        for pair in rows.windows(2) {
            let (a, b) = (&pair[0].output, &pair[1].output);
            for side in Side::BOTH {
                let i = side.index();
                if a.stepper_feet[i] != b.stepper_feet[i] {
                    continuity
                        .switch_jump_m
                        .push((b.ankles[i] - a.ankles[i]).length());
                    continuity
                        .switch_clip_m
                        .push((b.clip_ankles[i] - a.clip_ankles[i]).length());
                }
            }
        }
        for row in rows {
            match row.output.handover {
                Some(Handover::Engaged) => continuity.engaged += 1,
                Some(Handover::Released) => continuity.released += 1,
                None => {}
            }
        }

        for pair in rows.windows(2) {
            let (a, b) = (&pair[0], &pair[1]);
            let dt = (b.time_s - a.time_s) as f32;
            if dt <= 0.0 {
                continue;
            }
            let root_mps = flat(b.root - a.root).length() / dt;
            let feet_mps = |from: [Vec3; 2], to: [Vec3; 2]| {
                Side::BOTH.map(|side| flat(to[side.index()] - from[side.index()]).length() / dt)
            };
            let today = feet_mps(a.today, b.today);
            let targets = feet_mps(a.output.ankles, b.output.ankles);
            let proposed = feet_mps(a.reached, b.reached);

            let near = |times: &[f64], before: f64, after: f64| {
                times
                    .iter()
                    .any(|&t| b.time_s >= t - before && b.time_s <= t + after)
            };
            let fastest = [today[0].max(today[1]), proposed[0].max(proposed[1])];
            let zone = if b.output.holder() == Holder::Handover
                || near(&handover_times, HANDOVER_BEFORE_S, HANDOVER_AFTER_S)
            {
                &mut continuity.handover
            } else if near(&edge_times, EDGE_S, EDGE_S) {
                &mut continuity.edge
            } else {
                match b.zone {
                    Zone::Start => &mut continuity.start,
                    Zone::Stop => &mut continuity.stop,
                    Zone::Window => &mut continuity.steady,
                }
            };
            zone[0].push(fastest[0]);
            zone[1].push(fastest[1]);
            continuity
                .legs_deg_s
                .push(wrap(b.output.legs - a.output.legs).abs().to_degrees() / dt);
            continuity.turn_deg_s.push(
                wrap(b.output.clip_turn - a.output.clip_turn)
                    .abs()
                    .to_degrees()
                    / dt,
            );

            if b.zone != Zone::Window {
                continue;
            }
            let band = Band::ALL
                .iter()
                .position(|band| *band == b.output.band)
                .unwrap_or(0);
            let bucket = &mut self.buckets[band][SpeedClass::of(b.output.speed, tuning).index()];
            bucket.seconds += f64::from(dt);
            if root_mps >= MIN_RATIO_MPS {
                bucket.slower_today.push(today[0].min(today[1]) / root_mps);
                bucket
                    .slower_proposed
                    .push(proposed[0].min(proposed[1]) / root_mps);
                let lower = |feet: [Vec3; 2]| usize::from(feet[1].y < feet[0].y);
                bucket.lower_today.push(today[lower(a.today)] / root_mps);
                bucket
                    .lower_proposed
                    .push(proposed[lower(a.output.ankles)] / root_mps);
            }
            bucket
                .hip_m
                .push((b.hips[0].y + b.hips[1].y) * 0.5 - b.root.y);
            bucket.spread_today.push(spread(b.today, b.facing));
            bucket
                .spread_proposed
                .push(spread(b.reached, b.output.legs));
            bucket
                .twist_deg
                .push(b.output.twist.total.abs().to_degrees());
            bucket.neck_deg.push(b.output.twist.neck.abs().to_degrees());
            if b.output.twist.neck_strained(tuning) {
                bucket.strained_s += f64::from(dt);
            }
            let holder = match b.output.holder() {
                Holder::Clip => 0,
                Holder::Stepper => 1,
                Holder::Handover => 2,
            };
            bucket.held_s[holder] += f64::from(dt);
            if let (Some(step_a), Some(step_b)) = (a.output.stepper, b.output.stepper)
                && a.output.holder() == Holder::Stepper
                && b.output.holder() == Holder::Stepper
            {
                for side in Side::BOTH {
                    let i = side.index();
                    if step_a.planted[i] && step_b.planted[i] {
                        bucket.planted_target_mps.push(targets[i]);
                        bucket.planted_mps.push(proposed[i]);
                        bucket.gap_m.push(b.output.ankles[i].distance(b.reached[i]));
                        bucket
                            .from_root_m
                            .push(flat(b.output.ankles[i] - b.root).length());
                    }
                }
                bucket.drop_m.push(b.output.pelvis_drop_m);
                for landing in step_b.landed.iter().flatten() {
                    bucket.landings += 1;
                    bucket.step_m.push(landing.length_m);
                    if landing.cause == StepCause::Leash {
                        bucket.leashed += 1;
                    }
                }
            }
        }
    }

    /// One bucket gathering every band and speed.
    pub fn overall(&self) -> Bucket {
        let mut all = Bucket::default();
        for bucket in self.buckets.iter().flatten() {
            all.seconds += bucket.seconds;
            all.slower_today.extend(&bucket.slower_today);
            all.slower_proposed.extend(&bucket.slower_proposed);
            all.lower_today.extend(&bucket.lower_today);
            all.lower_proposed.extend(&bucket.lower_proposed);
            all.spread_today.extend(&bucket.spread_today);
            all.spread_proposed.extend(&bucket.spread_proposed);
            all.twist_deg.extend(&bucket.twist_deg);
            all.neck_deg.extend(&bucket.neck_deg);
            all.strained_s += bucket.strained_s;
            for (sum, held) in all.held_s.iter_mut().zip(bucket.held_s) {
                *sum += held;
            }
            all.landings += bucket.landings;
            all.step_m.extend(&bucket.step_m);
            all.leashed += bucket.leashed;
            all.planted_target_mps.extend(&bucket.planted_target_mps);
            all.planted_mps.extend(&bucket.planted_mps);
            all.gap_m.extend(&bucket.gap_m);
            all.from_root_m.extend(&bucket.from_root_m);
            all.drop_m.extend(&bucket.drop_m);
            all.hip_m.extend(&bucket.hip_m);
        }
        all
    }
}

/// The `q` quantile of `values`, or `None` when there are none.
pub fn quantile(values: &[f32], q: f32) -> Option<f32> {
    let mut sorted: Vec<f32> = values.iter().copied().filter(|v| v.is_finite()).collect();
    if sorted.is_empty() {
        return None;
    }
    sorted.sort_by(f32::total_cmp);
    let index = ((sorted.len() - 1) as f32 * q.clamp(0.0, 1.0)).round() as usize;
    Some(sorted[index])
}

/// The share of `values` below `limit`.
pub fn share_below(values: &[f32], limit: f32) -> Option<f32> {
    (!values.is_empty())
        .then(|| values.iter().filter(|v| **v < limit).count() as f32 / values.len() as f32)
}

/// The top of the jog class, metres per second.
pub const JOG_TO_MPS: f32 = 4.0;

/// The root's least speed for a slide ratio, metres per second.
const MIN_RATIO_MPS: f32 = 0.5;
/// A hand-over's zone: while a hand-over holds the feet, and from this before the stepper takes
/// or begins to give back the feet to this after, seconds.
const HANDOVER_BEFORE_S: f64 = 0.05;
const HANDOVER_AFTER_S: f64 = 0.1;
/// A band edge's zone either side of the crossing, seconds.
const EDGE_S: f64 = 0.25;

/// The feet's spread across legs facing `legs`, right minus left, metres.
fn spread(ankles: [Vec3; 2], legs: f32) -> f32 {
    flat(ankles[1] - ankles[0]).dot(right(legs))
}

fn flat(v: Vec3) -> Vec2 {
    Vec2::new(v.x, v.z)
}
