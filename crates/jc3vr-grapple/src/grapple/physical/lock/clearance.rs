//! The ground under the swing: how long a line the lock may swing on before the arc under the hook
//! reaches the ground. Pure; the probe that reads the ground is the lock's engine side
//! ([`crate::grapple::physical::lock::engine::ground_profile`]).
//!
//! The swing runs in the plane of its heading and gravity ([`crate::grapple::physical::lock::redirect`]),
//! so the rider's path is a circle about the hook, offset sideways by the rider's own offset from
//! the hook's plane ([`ArcPlane`]). Its lowest point is under the hook. The probe reads the ground's
//! height in columns along the heading, from the rider past the bottom ([`ArcPlane::columns`]), and
//! [`clear_radius`] finds the longest line whose circle passes every column at least the clearance
//! above the ground: a column `s` along the heading from the bottom, with the clear depth `d` below
//! the hook, admits a circle of in-plane radius up to `√(s² + d²)`, and one whose ground stands
//! above the clear depth admits only a circle that does not reach it, `|s|`.
//!
//! Only the descent to the bottom and a share of the climb after it are probed: the climb carries
//! the rider toward what the hook is on, a wall or a cliff, which the line's length does not clear.

use glam::{Vec2, Vec3};

/// The swing's plane at the take, as the probe reads it.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(crate) struct ArcPlane {
    /// The circle's centre: the hook, moved sideways in the level onto the rider's plane.
    pub(crate) centre: Vec3,
    /// The swing's level heading.
    pub(crate) heading: Vec3,
    /// How far the rider sits beside the hook's plane, metres.
    pub(crate) lateral_m: f32,
    /// How far along the heading the rider sits from the bottom of the arc, metres: negative
    /// before it.
    pub(crate) rider_along_m: f32,
    /// The circle's radius in the plane for the line at the rider's distance, metres.
    pub(crate) radius_m: f32,
}

impl ArcPlane {
    /// The plane of a swing from `hook` with the rider at `rider` headed along the level
    /// `heading`, or `None` without a level heading or with the rider off the arc's plane by the
    /// whole line.
    pub(crate) fn new(hook: Vec3, rider: Vec3, heading: Vec3) -> Option<Self> {
        let heading = Vec3::new(heading.x, 0.0, heading.z).try_normalize()?;
        let side = heading.cross(Vec3::Y);
        let offset = rider - hook;
        let lateral_m = offset.dot(side);
        let radius_m = (offset.length_squared() - lateral_m * lateral_m).sqrt();
        (radius_m.is_finite() && radius_m > 0.0).then(|| Self {
            centre: hook + side * lateral_m,
            heading,
            lateral_m,
            rider_along_m: offset.dot(heading),
            radius_m,
        })
    }

    /// The level points, along the heading from the bottom of the arc, where the probe reads the
    /// ground: `count` columns from the rider to past the bottom by `far_share` of the rider's
    /// distance from it, always including the bottom itself. Each is the distance along the
    /// heading and the column's level position.
    pub(crate) fn columns(&self, count: usize, far_share: f32) -> Vec<(f32, Vec2)> {
        let from = self.rider_along_m.clamp(-self.radius_m, self.radius_m);
        let to = -from * far_share.max(0.0);
        let count = count.max(2);
        let mut along: Vec<f32> = (0..count)
            .map(|i| from + (to - from) * i as f32 / (count - 1) as f32)
            .collect();
        if !along.iter().any(|s| s.abs() < 1e-3) {
            along.push(0.0);
        }
        along
            .into_iter()
            .map(|s| {
                let point = self.centre + self.heading * s;
                (s, Vec2::new(point.x, point.z))
            })
            .collect()
    }

    /// The line length whose circle in this plane has in-plane radius `in_plane_m`.
    pub(crate) fn line_length(&self, in_plane_m: f32) -> f32 {
        (in_plane_m * in_plane_m + self.lateral_m * self.lateral_m).sqrt()
    }
}

/// A column of the ground under the arc: its distance along the heading from the bottom, and the
/// ground's height there, or `None` where the probe found none within the arc's reach.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(crate) struct Column {
    pub(crate) along_m: f32,
    pub(crate) ground_y: Option<f32>,
}

/// The longest line, metres, whose swing in `plane` from a hook at height `hook_y` passes every
/// column at least `clearance_m` above the ground, or `None` where nothing the probe found limits
/// it.
pub(crate) fn clear_radius(
    plane: &ArcPlane,
    hook_y: f32,
    columns: &[Column],
    clearance_m: f32,
) -> Option<f32> {
    columns
        .iter()
        .filter_map(|column| {
            let ground = column.ground_y.filter(|y| y.is_finite())?;
            let s = column.along_m.abs();
            let depth = hook_y - ground - clearance_m;
            Some(if depth >= 0.0 {
                (s * s + depth * depth).sqrt()
            } else {
                s
            })
        })
        .min_by(f32::total_cmp)
        .map(|in_plane| plane.line_length(in_plane))
}

/// How far the bottom of the swing on a line `length_m` long sits above the ground in the column
/// under the hook, metres: negative when the arc reaches into the ground. `None` without a column
/// under the hook.
pub(crate) fn bottom_clearance(
    plane: &ArcPlane,
    hook_y: f32,
    columns: &[Column],
    length_m: f32,
) -> Option<f32> {
    let bottom = columns.iter().find(|c| c.along_m.abs() < 1e-3)?;
    let in_plane = (length_m * length_m - plane.lateral_m * plane.lateral_m)
        .max(0.0)
        .sqrt();
    Some(hook_y - in_plane - bottom.ground_y?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flat(plane: &ArcPlane, ground_y: f32) -> Vec<Column> {
        plane
            .columns(8, 0.5)
            .into_iter()
            .map(|(along_m, _)| Column {
                along_m,
                ground_y: Some(ground_y),
            })
            .collect()
    }

    #[test]
    fn the_columns_run_from_the_rider_past_the_bottom_and_include_it() {
        let hook = Vec3::new(0.0, 10.0, 0.0);
        let rider = Vec3::new(-30.0, 8.0, 0.0);
        let plane = ArcPlane::new(hook, rider, Vec3::X).unwrap();
        assert!((plane.rider_along_m + 30.0).abs() < 1e-4);
        let columns = plane.columns(7, 0.5);
        assert!((columns[0].0 + 30.0).abs() < 1e-4);
        assert!((columns[6].0 - 15.0).abs() < 1e-4);
        assert!(columns.iter().any(|(s, _)| s.abs() < 1e-3));
        // The columns lie on the heading through the hook.
        for (s, point) in columns {
            assert!((point - Vec2::new(s, 0.0)).length() < 1e-4, "{point}");
        }
    }

    #[test]
    fn a_low_hook_over_flat_ground_clears_only_a_line_as_long_as_its_height() {
        // A level hook 7.1 m over flat ground, the rider 31 m off: the bottom limits the line.
        let hook = Vec3::new(0.0, 7.1, 0.0);
        let rider = Vec3::new(-31.0, 4.7, 0.0);
        let plane = ArcPlane::new(hook, rider, Vec3::X).unwrap();
        let columns = flat(&plane, 0.0);
        let clear = clear_radius(&plane, hook.y, &columns, 1.0).unwrap();
        assert!((clear - 6.1).abs() < 1e-3, "{clear}");
        // The full line's arc would bottom out far underground.
        let bottom = bottom_clearance(&plane, hook.y, &columns, rider.distance(hook)).unwrap();
        assert!(bottom < -20.0, "{bottom}");
    }

    #[test]
    fn a_hook_high_over_the_ground_leaves_the_line_alone() {
        let hook = Vec3::new(0.0, 60.0, 0.0);
        let rider = Vec3::new(-30.0, 20.0, 0.0);
        let plane = ArcPlane::new(hook, rider, Vec3::X).unwrap();
        let clear = clear_radius(&plane, hook.y, &flat(&plane, 0.0), 1.0).unwrap();
        assert!(clear > rider.distance(hook), "{clear}");
        assert_eq!(clear_radius(&plane, hook.y, &[], 1.0), None);
        let unseen = [Column {
            along_m: 0.0,
            ground_y: None,
        }];
        assert_eq!(clear_radius(&plane, hook.y, &unseen, 1.0), None);
    }

    #[test]
    fn ground_above_the_clear_depth_admits_only_an_arc_that_stops_short_of_it() {
        // A ridge 4 m before the bottom stands higher than the hook less the clearance.
        let hook = Vec3::new(0.0, 10.0, 0.0);
        let rider = Vec3::new(-20.0, 5.0, 0.0);
        let plane = ArcPlane::new(hook, rider, Vec3::X).unwrap();
        let columns = [
            Column {
                along_m: -4.0,
                ground_y: Some(9.5),
            },
            Column {
                along_m: 0.0,
                ground_y: Some(-50.0),
            },
        ];
        let clear = clear_radius(&plane, hook.y, &columns, 1.0).unwrap();
        assert!((clear - 4.0).abs() < 1e-4, "{clear}");
    }

    #[test]
    fn a_rider_beside_the_hooks_plane_swings_a_smaller_circle_on_the_same_line() {
        let hook = Vec3::new(0.0, 10.0, 0.0);
        let rider = Vec3::new(-20.0, 0.0, 3.0);
        let plane = ArcPlane::new(hook, rider, Vec3::X).unwrap();
        assert!((plane.lateral_m.abs() - 3.0).abs() < 1e-4);
        assert!((plane.centre.z - 3.0).abs() < 1e-4, "{plane:?}");
        let clear = clear_radius(&plane, hook.y, &flat(&plane, 0.0), 1.0).unwrap();
        // The in-plane bottom clears at 9 m, so the line can be 3 m's worth longer.
        assert!((clear - (81.0_f32 + 9.0).sqrt()).abs() < 1e-3, "{clear}");
        assert_eq!(ArcPlane::new(hook, rider, Vec3::Y), None);
    }
}
