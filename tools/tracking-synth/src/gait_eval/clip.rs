//! A model of the game's forward walk and run clips' ankles, for synthetic travel where no take
//! drew them: each foot stands for a share of the cycle, moving back under the root at the clip's
//! own speed, and swings forward for the rest.
//!
//! The shapes are the clips' as the round-2 research measured them from their keyframes
//! (`rico_loco_walk_noncombat_fwd` and the forward run's lower body): the cycle's length is the
//! root's speed over the stride rate. The stance shares, track widths, and lifts are read off the
//! clips' foot paths to the nearest round figure; the model's planted foot does not slide, where the
//! walk clip's slides at 0.08 m/s.

use body_rig::{
    math::{
        Side,
        angle::{forward, right},
        smooth::smoothstep,
    },
    stick_gait::{GaitTuning, turn::run_share},
};
use glam::Vec3;

/// The model's state: the cycle's phase.
#[derive(Debug, Copy, Clone, PartialEq, Default)]
pub struct ClipModel {
    phase: f32,
}

impl ClipModel {
    /// Play the clip on for `dt_s` at a root speed `speed`, as the move state scales its rate.
    pub fn advance(&mut self, speed: f32, dt_s: f32, tuning: &GaitTuning) {
        let shape = Shape::at(speed, tuning);
        self.phase = (self.phase + speed * dt_s / shape.cycle_m).rem_euclid(1.0);
    }

    /// The ankles about `root` with the legs facing `legs`, by [`Side::index`].
    pub fn ankles(&self, root: Vec3, legs: f32, speed: f32, tuning: &GaitTuning) -> [Vec3; 2] {
        let shape = Shape::at(speed, tuning);
        let (ahead, across) = (forward(legs), right(legs));
        Side::BOTH.map(|side| {
            let phase = (self.phase + 0.5 * side.index() as f32).rem_euclid(1.0);
            let reach = shape.stance * shape.cycle_m * 0.5;
            let (along, lift) = if phase < shape.stance {
                (reach - phase * shape.cycle_m, 0.0)
            } else {
                let swing = (phase - shape.stance) / (1.0 - shape.stance);
                (
                    -reach + 2.0 * reach * smoothstep(swing),
                    shape.lift_m * (std::f32::consts::PI * swing).sin(),
                )
            };
            let flat = ahead * along + across * (side.across() * shape.track_m * 0.5);
            root + Vec3::new(flat.x, ANKLE_HEIGHT_M + lift, flat.y)
        })
    }
}

/// The ankle's height over the root when the foot stands, metres.
const ANKLE_HEIGHT_M: f32 = 0.08;

/// The walk's and the run's shapes.
const WALK: Shape = Shape {
    cycle_m: 1.28 / 0.84,
    stance: 0.62,
    track_m: 0.18,
    lift_m: 0.12,
};
const RUN: Shape = Shape {
    cycle_m: 5.66 / 1.52,
    stance: 0.36,
    track_m: 0.12,
    lift_m: 0.3,
};

#[derive(Debug, Copy, Clone, PartialEq)]
struct Shape {
    /// The cycle's length over the ground, metres.
    cycle_m: f32,
    /// The share of the cycle each foot stands.
    stance: f32,
    /// The ankles' spread across the legs, metres.
    track_m: f32,
    /// How high the swing lifts the ankle, metres.
    lift_m: f32,
}

impl Shape {
    /// The walk's shape eased to the run's as the gait's legs turn as at a run.
    fn at(speed: f32, tuning: &GaitTuning) -> Shape {
        let share = run_share(speed, tuning);
        let mix = |walk: f32, run: f32| walk + (run - walk) * share;
        Shape {
            cycle_m: mix(WALK.cycle_m, RUN.cycle_m),
            stance: mix(WALK.stance, RUN.stance),
            track_m: mix(WALK.track_m, RUN.track_m),
            lift_m: mix(WALK.lift_m, RUN.lift_m),
        }
    }
}
