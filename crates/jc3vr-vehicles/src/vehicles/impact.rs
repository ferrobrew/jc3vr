//! The occupied vehicle's sudden changes of speed, logged where they happen.
//!
//! A vehicle that stops dead or is thrown by a blast shows in the recording only as a jump in its
//! velocity. The line gives the speed before and after the tick, how much of each was along the
//! vehicle's forward (negative while reversing), and the vehicle's type, so that a stop against
//! something behind a reversing car reads as one.

use std::num::NonZeroUsize;

use glam::{Mat4, Vec3};
use jc3vr_body::controllers::physics::{vehicles as body_vehicles, world::World};
use parking_lot::Mutex;

use crate::vehicles::{
    entry::{VehicleEntry, VehicleEntryIdentity},
    tuning::VEHICLES,
};

/// Note this tick's vehicle and its velocity, `None` outside one, and log a change of velocity
/// from the last tick's past the tuning's `impacts.change_mps`.
pub(super) fn observe(entry: Option<&VehicleEntry>) {
    // SAFETY: the input tick's game stage, on the game thread outside the physics step; the entry
    // keeps the vehicle alive.
    let now = entry.and_then(|entry| unsafe { sample(entry) });
    let previous = std::mem::replace(&mut *LAST.lock(), now);
    let (Some(entry), Some(now), Some(previous)) = (entry, now, previous) else {
        return;
    };
    let Some(change) = change(previous, now, VEHICLES.get().impacts.change_mps) else {
        return;
    };
    tracing::info!(
        target: "controllers",
        type_hash = format_args!("{:#010x}", entry.type_hash()),
        before_mps = previous.velocity.length(),
        after_mps = now.velocity.length(),
        change_mps = change,
        forward_before_mps = previous.forward_mps(),
        forward_after_mps = now.forward_mps(),
        "vehicles: the occupied vehicle's velocity changed sharply in one tick"
    );
}

/// One tick's reading of the occupied vehicle.
#[derive(Debug, Copy, Clone, PartialEq)]
struct Sample {
    identity: VehicleEntryIdentity,
    /// World velocity, metres per second.
    velocity: Vec3,
    /// The vehicle's forward, world space.
    forward: Vec3,
}

impl Sample {
    /// The velocity's part along the vehicle's forward, metres per second.
    fn forward_mps(&self) -> f32 {
        self.velocity.dot(self.forward)
    }
}

/// The vehicle's velocity and forward, or `None` while its body cannot be read.
///
/// # Safety
///
/// The game thread, outside the physics step; `entry` keeps the vehicle alive.
unsafe fn sample(entry: &VehicleEntry) -> Option<Sample> {
    let vehicle = entry.vehicle();
    let handle = NonZeroUsize::new(std::ptr::from_ref(vehicle) as usize)?;
    let body = unsafe { body_vehicles::vehicle_body(handle) }?;
    let world = unsafe { World::get() }?;
    let motion = world.motion(world.slot(body)?)?;
    let velocity = Vec3::from_array(motion.m_linearVelocity.data);
    let forward = Mat4::from(vehicle.m_WorldMatrixT1)
        .transform_vector3(Vec3::NEG_Z)
        .normalize_or_zero();
    velocity.is_finite().then_some(Sample {
        identity: entry.identity,
        velocity,
        forward,
    })
}

/// How far the velocity changed from `previous` to `now` in the same vehicle, when it reaches
/// `threshold_mps`. A different vehicle is a fresh reading, not a change.
fn change(previous: Sample, now: Sample, threshold_mps: f32) -> Option<f32> {
    if previous.identity != now.identity {
        return None;
    }
    let change = (now.velocity - previous.velocity).length();
    (change >= threshold_mps).then_some(change)
}

static LAST: Mutex<Option<Sample>> = Mutex::new(None);

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(id: usize, velocity: Vec3) -> Sample {
        Sample {
            identity: VehicleEntryIdentity::fixture(id, id + 1),
            velocity,
            forward: Vec3::NEG_Z,
        }
    }

    #[test]
    fn a_dead_stop_is_a_change_and_driving_on_is_not() {
        // The buggy reversing at 7.6 m/s stops within a tick.
        let reversing = sample(1, Vec3::new(0.7, 0.0, 7.57));
        let stopped = sample(1, Vec3::new(0.1, 0.0, 0.8));
        let change = change(reversing, stopped, 3.0).expect("a dead stop");
        assert!((change - 6.80).abs() < 0.01, "{change}");
        assert!(reversing.forward_mps() < 0.0, "backing up");
        // Speeding up over a tick is not.
        let faster = sample(1, Vec3::new(0.7, 0.0, 7.9));
        assert_eq!(super::change(reversing, faster, 3.0), None);
        // A different vehicle is a fresh reading.
        let other = sample(2, Vec3::ZERO);
        assert_eq!(super::change(reversing, other, 3.0), None);
    }
}
