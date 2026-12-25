//! The turret of the vehicle the local player drives: its yaw in the hull, and whether the driver rides
//! it.
//!
//! A tank's driver sits in its turret, so his whole view turns with the gun. What is fixed to him in
//! there turns too: the cabin's screen and its camera ([`crate::vehicles::cabin`]), and what the hand
//! aims ([`crate::vehicles::driving::gunner`]).
//!
//! The yaw is that of the gun the turret carries, which the vehicle places on the turret on every tick
//! and which keeps its place at both ends of the tick, as the vehicle does. A frame drawn between the
//! two can then turn as far as the frame's vehicle has moved.

use body_rig::math::angle::{wrap, yaw_of};
use glam::{Mat4, Vec2, Vec3};
use jc3gi::{
    character::character::Character, equipment::weapon::WeaponData, types::math::Matrix4,
    vehicle::vehicle::Vehicle,
};
use jc3vr_body::controllers::held::native::gun_ptr;

/// The first gun of `vehicle` that turns a turret, or `None` when it has none: the engine turns only a
/// weapon with [`m_MountedInputIsControlledByWeapon`] from the look input.
///
/// # Safety
///
/// `vehicle` must be live, while nothing changes its weapons.
///
/// [`m_MountedInputIsControlledByWeapon`]: jc3gi::equipment::weapon::WeaponBase::m_MountedInputIsControlledByWeapon
pub(crate) unsafe fn gun(vehicle: &Vehicle) -> Option<&WeaponData> {
    // SAFETY: forwarded from the caller; the vehicle's strong references keep its weapons alive.
    unsafe {
        vehicle
            .m_BuiltInWeapons
            .as_slice()
            .iter()
            .filter_map(|weapon| weapon.px.as_ref())
            .find(|weapon| weapon.m_MountedInputIsControlledByWeapon)
            .and_then(|weapon| gun_ptr(weapon, 0))
            .map(|gun| gun.as_ref())
    }
}

/// The turret's yaw in the hull, radians, `share` of the way through the last tick; zero without a
/// turret.
///
/// # Safety
///
/// As [`gun`].
pub(crate) unsafe fn yaw(vehicle: &Vehicle, share: f32) -> f32 {
    // SAFETY: forwarded from the caller.
    let Some(gun) = (unsafe { gun(vehicle) }) else {
        return 0.0;
    };
    let before = yaw_in(vehicle.m_WorldMatrixT0, gun.m_WorldMatrixT0);
    let after = yaw_in(vehicle.m_WorldMatrixT1, gun.m_WorldMatrixT1);
    between(before.or(after), after, share)
}

/// Whether `rider`, seated in `vehicle`, turns with its turret at `turret_yaw`, or `None` with the turret
/// so near dead ahead that a rider in the hull faces its way too. `within` radians is how near two
/// headings are the same.
pub(crate) fn rides(
    vehicle: &Vehicle,
    rider: &Character,
    turret_yaw: f32,
    within: f32,
) -> Option<bool> {
    let yaw = yaw_in(vehicle.m_WorldMatrixT1, rider.m_WorldMatrixT1)?;
    turns_with(yaw, turret_yaw, within)
}

fn turns_with(rider_yaw: f32, turret_yaw: f32, within: f32) -> Option<bool> {
    (turret_yaw.abs() > within * 2.0).then(|| wrap(rider_yaw - turret_yaw).abs() < within)
}

/// The turn by `yaw` about the upright axis through `axis` (across and along the hull).
pub(crate) fn about(axis: Vec2, yaw: f32) -> Mat4 {
    let pivot = Vec3::new(axis.x, 0.0, axis.y);
    Mat4::from_translation(pivot) * Mat4::from_rotation_y(yaw) * Mat4::from_translation(-pivot)
}

/// The yaw of `object`'s forward in `hull`'s space.
fn yaw_in(hull: Matrix4, object: Matrix4) -> Option<f32> {
    let ahead = Mat4::from(object).transform_vector3(Vec3::NEG_Z);
    let ahead = Mat4::from(hull).inverse().transform_vector3(ahead);
    ahead.is_finite().then(|| yaw_of(ahead)).flatten()
}

fn between(before: Option<f32>, after: Option<f32>, share: f32) -> f32 {
    let (Some(before), Some(after)) = (before, after) else {
        return 0.0;
    };
    wrap(before + wrap(after - before) * share.clamp(0.0, 1.0))
}

#[cfg(test)]
mod tests {
    use std::f32::consts::PI;

    use super::*;

    #[test]
    fn a_frame_turns_the_short_way_across_the_tail() {
        let yaw = between(Some(PI - 0.1), Some(-PI + 0.1), 0.5);
        assert!((yaw.abs() - PI).abs() < 1e-5, "{yaw}");
        assert_eq!(between(None, None, 0.5), 0.0);
    }

    #[test]
    fn a_rider_is_told_from_one_in_the_hull_only_with_the_turret_aside() {
        let within = 0.03;
        assert_eq!(turns_with(0.5, 0.5, within), Some(true));
        assert_eq!(turns_with(0.0, 0.5, within), Some(false));
        assert_eq!(turns_with(PI - 0.01, -PI + 0.01, within), Some(true));
        for turret_yaw in [0.0, 0.05, -0.05] {
            assert_eq!(turns_with(0.0, turret_yaw, within), None);
        }
    }

    #[test]
    fn what_is_on_the_axis_stays_and_the_rest_turns_with_the_yaw() {
        let axis = Vec2::new(0.0, 1.0);
        let turn = about(axis, 0.5);
        let still = turn.transform_point3(Vec3::new(0.0, 2.0, 1.0));
        assert!(still.abs_diff_eq(Vec3::new(0.0, 2.0, 1.0), 1e-5));
        let ahead = turn.transform_vector3(Vec3::NEG_Z);
        assert!((yaw_of(ahead).unwrap() - 0.5).abs() < 1e-5);
    }
}
