//! The stepper's feet as Rico's legs can place them.
//!
//! The gait's ankles are targets: HumanIK turns the leg toward one and straightens the knee, and an
//! ankle further from its hip than the leg is long stops at the leg's length along the way. A
//! planted target never moves, so measuring the targets' slide says nothing about the drawn foot,
//! which is dragged along by its hip wherever its target is out of reach. [`DrawnLegs::reached`]
//! is the foot the leg can place: the target held to the leg's length from the drawn hip.
//!
//! This models the leg's length only. What HumanIK does within the leg's reach (its knee limits, its
//! residual at the end of its iterations) is not in the take, since the gait did not run in it.

use body_rig::{
    math::{Side, angle::right},
    stick_gait::GaitOutput,
};
use glam::{Quat, Vec3};

/// The drawn legs' hips and lengths.
#[derive(Debug, Copy, Clone, PartialEq)]
pub struct DrawnLegs {
    /// The hip joints as drawn under the proposed gait, world, by [`Side::index`].
    pub hips: [Vec3; 2],
    /// How far each hip reaches its ankle with the knee straight, metres.
    pub legs_m: [f32; 2],
}

impl DrawnLegs {
    /// The legs of the clip's `hips` as the gait's `output` draws them: turned about the vertical
    /// through `root`, and lowered for the stepper's feet.
    pub fn of(hips: [Vec3; 2], legs_m: [f32; 2], root: Vec3, output: &GaitOutput) -> DrawnLegs {
        let turn = Quat::from_rotation_y(output.clip_turn);
        let lower = Vec3::NEG_Y * output.pelvis_drop_m;
        DrawnLegs {
            hips: hips.map(|hip| root + turn * (hip - root) + lower),
            legs_m,
        }
    }

    /// The ankle the leg of `side` places for a target at `ankle`.
    pub fn reached(&self, side: Side, ankle: Vec3) -> Vec3 {
        let i = side.index();
        self.hips[i] + (ankle - self.hips[i]).clamp_length_max(self.legs_m[i])
    }
}

/// The forward clip's hips over `root` for a body facing `facing` at a root speed `run_share` of the
/// way from a walk to a run, where no take drew them.
pub fn model_hips(root: Vec3, facing: f32, run_share: f32) -> [Vec3; 2] {
    let height = WALK_HIP_M + (RUN_HIP_M - WALK_HIP_M) * run_share.clamp(0.0, 1.0);
    let across = right(facing);
    Side::BOTH.map(|side| {
        let out = across * (side.across() * HIP_HALF_M);
        root + Vec3::new(out.x, height, out.y)
    })
}

/// The hip joints' height over the root under the walk and the run clips, their half-width, and the
/// leg's length, metres: the take's medians in its stick windows, and its skeleton's.
const WALK_HIP_M: f32 = 0.91;
const RUN_HIP_M: f32 = 0.90;
const HIP_HALF_M: f32 = 0.091;
pub const LEG_M: f32 = 0.88;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_target_within_the_leg_is_reached_and_one_beyond_it_drags_with_the_hip() {
        let legs = |x: f32| DrawnLegs {
            hips: [Vec3::new(x, 0.9, 0.0); 2],
            legs_m: [0.85; 2],
        };
        let under = Vec3::new(0.1, 0.08, 0.0);
        assert!(legs(0.0).reached(Side::Left, under).distance(under) < 1.0e-5);
        let far = Vec3::new(0.6, 0.08, 0.0);
        let reached = legs(0.0).reached(Side::Left, far);
        assert!((reached.distance(legs(0.0).hips[0]) - 0.85).abs() < 1.0e-5);
        // The hip moves on and the target does not: the foot the leg places moves with it.
        let dragged = legs(-0.1).reached(Side::Left, far);
        assert!(dragged.distance(reached) > 0.05);
    }
}
