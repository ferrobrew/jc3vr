//! The backward cap ([`body_rig::stick_gait::BackwardCap`]) applied to a take's recorded travel:
//! each step of the root over the ground is scaled by the share of its speed the cap would have
//! left, as the capped speed target would have moved Rico, and the drawn feet and hips are carried
//! along with the root, so the clip's feet keep their place against it. The stick locomotion's
//! velocity is held to the cap for its own direction.

use body_rig::{
    math::angle::{wrap, yaw_of_flat},
    stick_gait::BackwardCap,
};
use glam::Vec3;

use crate::gait_eval::samples::Sample;

/// `samples` with the root's travel held to `cap`: the cap holds the stick's speed target, so each
/// step of the root is scaled by the share of the stick locomotion's speed the cap leaves for the
/// stick's direction, and the stick's velocity with it. Only on-foot samples are held; the rest keep
/// their travel, shifted with the held samples before them.
pub fn apply(samples: &[Sample], cap: &BackwardCap) -> Vec<Sample> {
    let share = |sample: &Sample| {
        let speed = sample.stick.length();
        if !sample.on_foot || speed <= 0.0 || !speed.is_finite() {
            return 1.0;
        }
        // The take's stick was turned by the head's heading, so the cap reads its angle from there.
        let forward = sample.head.unwrap_or(sample.facing);
        yaw_of_flat(sample.stick).map_or(1.0, |heading| {
            cap.capped(speed, wrap(heading - forward)) / speed
        })
    };
    let mut offset = Vec3::ZERO;
    samples
        .iter()
        .enumerate()
        .map(|(i, sample)| {
            if i > 0 {
                let step = sample.root - samples[i - 1].root;
                // The step along the ground, its rise with it: a held body climbs a slope slower.
                offset += step * (0.5 * (share(&samples[i - 1]) + share(sample)) - 1.0);
            }
            Sample {
                root: sample.root + offset,
                stick: sample.stick * share(sample),
                ankles: sample.ankles.map(|ankle| ankle + offset),
                pelvis: sample.pelvis.map(|pelvis| pelvis + offset),
                hips: sample.hips.map(|hips| hips.map(|hip| hip + offset)),
                ..sample.clone()
            }
        })
        .collect()
}
