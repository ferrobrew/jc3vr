//! The stick gait (`body_rig::stick_gait`) replayed over a take's stick windows and driven by
//! synthetic travel, measured against the forward clip the game plays today.
//!
//! - [`samples`] reads the take's final poses with the game's state as of each.
//! - [`cap`] holds the take's backward travel to the backward cap, as the shipped game would have.
//! - [`windows`] finds the stick windows and replays the gait over each, the drawn feet standing in
//!   for the clip's.
//! - [`clip`] models the forward clip's ankles for synthetic travel.
//! - [`synthetic`] drives the gait with synthetic travel.
//! - [`measure`] measures the feet's slide and spread, the twist, the stepper's stride, and the
//!   continuity, by band and speed.
//! - [`reach`] holds the stepper's feet to the drawn legs' length.
//! - [`report`] writes the measures as Markdown and the replayed frames as CSV.
//! - [`export`] writes a replayed stretch as a Rerun recording, with the `rerun` feature.

pub mod cap;
pub mod clip;
#[cfg(feature = "rerun")]
pub mod export;
pub mod measure;
pub mod reach;
pub mod report;
pub mod samples;
pub mod synthetic;
pub mod windows;

use body_rig::stick_gait::{BackwardCap, GaitTuning};
use tracking_format::Recording;

use crate::gait_eval::{
    measure::{Measures, Row},
    samples::Sample,
    synthetic::{Case, Sweep},
    windows::Window,
};

/// How the evaluation runs.
#[derive(Debug, Copy, Clone, PartialEq)]
pub struct GaitEvalOptions {
    pub tuning: GaitTuning,
    /// The backward cap the take's travel and the synthetic speeds are held to, if any.
    pub cap: Option<BackwardCap>,
    /// How long before each window the replay starts, seconds.
    pub lead_s: f64,
    /// How long after each window the replay runs on, seconds.
    pub tail_s: f64,
}

impl Default for GaitEvalOptions {
    fn default() -> Self {
        Self {
            tuning: GaitTuning::new(),
            cap: Some(BackwardCap::new()),
            lead_s: 0.75,
            tail_s: 1.0,
        }
    }
}

/// One window's replay.
#[derive(Debug, Clone)]
pub struct Replay {
    pub window: Window,
    pub rows: Vec<Row>,
}

/// The evaluation's results.
#[derive(Debug, Clone)]
pub struct GaitEval {
    pub options: GaitEvalOptions,
    pub replays: Vec<Replay>,
    /// The take's measures over every window.
    pub take: Measures,
    pub cases: Vec<Case>,
    pub sweeps: Vec<Sweep>,
}

/// Replay the gait over `recording`'s stick windows and drive it with synthetic travel.
pub fn evaluate(recording: &Recording, options: GaitEvalOptions) -> GaitEval {
    let samples: Vec<Sample> = samples::load(recording);
    let samples = match &options.cap {
        Some(held) => cap::apply(&samples, held),
        None => samples,
    };
    let velocities = samples::velocities(&samples, VELOCITY_HALF_S);
    let found = windows::find(&samples, options.lead_s, options.tail_s);
    let mut take = Measures::default();
    let replays: Vec<Replay> = found
        .into_iter()
        .map(|window| {
            let rows = windows::replay(
                &samples,
                &velocities,
                &window,
                &options.tuning,
                options.cap.as_ref(),
            );
            take.add(&rows, &options.tuning);
            Replay { window, rows }
        })
        .collect();
    GaitEval {
        options,
        replays,
        take,
        cases: synthetic::cases(&options.tuning, options.cap.as_ref()),
        sweeps: synthetic::sweeps(&options.tuning, options.cap.as_ref()),
    }
}

/// The root's velocity is the central difference over this either side of a pose, seconds.
const VELOCITY_HALF_S: f64 = 0.05;

#[cfg(test)]
mod tests;
