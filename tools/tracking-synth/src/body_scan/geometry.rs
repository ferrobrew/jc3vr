//! The capsule geometry the scan measures the eye against: a point's distance from a segment, and
//! the stretch of a ray that lies inside a capsule.

use glam::Vec3;

/// A capsule: the points within `radius` of the segment from `a` to `b`.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(crate) struct Capsule {
    pub(crate) a: Vec3,
    pub(crate) b: Vec3,
    pub(crate) radius: f32,
}

impl Capsule {
    /// How far `point` lies outside the capsule's surface, metres: negative inside.
    pub(crate) fn clearance(&self, point: Vec3) -> f32 {
        segment_distance(point, self.a, self.b) - self.radius
    }

    /// The stretch of the ray from `origin` in the unit direction `direction` that lies inside the
    /// capsule, as the distances along it where the ray enters and leaves, metres: the entry is
    /// zero when `origin` is inside. `None` when the ray misses the capsule or it lies behind.
    ///
    /// The capsule is convex, so the stretch is one interval: from the earliest entry to the
    /// latest exit of its cylinder (between the ends) and its two end spheres.
    pub(crate) fn span(&self, origin: Vec3, direction: Vec3) -> Option<(f32, f32)> {
        let parts = [
            self.cylinder_span(origin, direction),
            sphere_span(origin, direction, self.a, self.radius),
            sphere_span(origin, direction, self.b, self.radius),
        ];
        let (entry, exit) = parts
            .into_iter()
            .flatten()
            .reduce(|(a0, a1), (b0, b1)| (a0.min(b0), a1.max(b1)))?;
        (exit >= 0.0).then_some((entry.max(0.0), exit))
    }

    /// The stretch of the ray inside the infinite cylinder around the axis and between the planes
    /// through the ends square to it, when there is one.
    fn cylinder_span(&self, origin: Vec3, direction: Vec3) -> Option<(f32, f32)> {
        let axis = self.b - self.a;
        let length_sq = axis.length_squared();
        if length_sq <= f32::EPSILON {
            return None;
        }
        let offset = origin - self.a;
        let along_dir = axis.dot(direction);
        let along_offset = axis.dot(offset);
        // The quadratic in the distance `s` for the point at `s` lying `radius` from the axis,
        // scaled through by the axis's squared length.
        let a = length_sq - along_dir * along_dir;
        let b = length_sq * offset.dot(direction) - along_offset * along_dir;
        let c = length_sq * offset.length_squared()
            - along_offset * along_offset
            - self.radius * self.radius * length_sq;
        let around = if a <= f32::EPSILON * length_sq {
            // The ray runs along the axis: inside the cylinder throughout, or never.
            (c <= 0.0).then_some((f32::NEG_INFINITY, f32::INFINITY))?
        } else {
            let discriminant = b * b - a * c;
            if discriminant < 0.0 {
                return None;
            }
            let root = discriminant.sqrt();
            ((-b - root) / a, (-b + root) / a)
        };
        // Between the end planes: `0 < along_offset + s * along_dir < length_sq`.
        let between = if along_dir.abs() <= f32::EPSILON {
            (along_offset > 0.0 && along_offset < length_sq)
                .then_some((f32::NEG_INFINITY, f32::INFINITY))?
        } else {
            let first = -along_offset / along_dir;
            let second = (length_sq - along_offset) / along_dir;
            (first.min(second), first.max(second))
        };
        let (entry, exit) = (around.0.max(between.0), around.1.min(between.1));
        (entry < exit).then_some((entry, exit))
    }
}

/// The distance from `point` to the segment from `a` to `b`.
pub(crate) fn segment_distance(point: Vec3, a: Vec3, b: Vec3) -> f32 {
    point.distance(closest_on_segment(point, a, b))
}

/// The point of the segment from `a` to `b` nearest `point`.
pub(crate) fn closest_on_segment(point: Vec3, a: Vec3, b: Vec3) -> Vec3 {
    let axis = b - a;
    let length_sq = axis.length_squared();
    if length_sq <= f32::EPSILON {
        return a;
    }
    let along = ((point - a).dot(axis) / length_sq).clamp(0.0, 1.0);
    a + axis * along
}

/// The stretch of the ray inside the sphere, when there is one.
fn sphere_span(origin: Vec3, direction: Vec3, centre: Vec3, radius: f32) -> Option<(f32, f32)> {
    let offset = origin - centre;
    let b = offset.dot(direction);
    let c = offset.length_squared() - radius * radius;
    let discriminant = b * b - c;
    if discriminant < 0.0 {
        return None;
    }
    let root = discriminant.sqrt();
    Some((-b - root, -b + root))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 1.0e-4
    }

    #[test]
    fn a_point_beside_the_segment_measures_to_its_axis_and_past_an_end_to_the_end() {
        let (a, b) = (Vec3::ZERO, Vec3::new(0.0, 1.0, 0.0));
        assert!(close(segment_distance(Vec3::new(0.3, 0.5, 0.0), a, b), 0.3));
        assert!(close(segment_distance(Vec3::new(0.0, 1.4, 0.3), a, b), 0.5));
        assert!(close(
            segment_distance(Vec3::new(0.0, -2.0, 0.0), a, b),
            2.0
        ));
        // A segment of no length is its point.
        assert!(close(segment_distance(Vec3::new(3.0, 4.0, 0.0), a, a), 5.0));
    }

    #[test]
    fn the_clearance_is_negative_inside_the_capsule() {
        let capsule = Capsule {
            a: Vec3::ZERO,
            b: Vec3::Y,
            radius: 0.1,
        };
        assert!(close(capsule.clearance(Vec3::new(0.25, 0.5, 0.0)), 0.15));
        assert!(close(capsule.clearance(Vec3::new(0.04, 0.5, 0.0)), -0.06));
        assert!(close(capsule.clearance(Vec3::new(0.0, 1.1, 0.0)), 0.0));
    }

    #[test]
    fn a_ray_meets_the_side_the_ends_and_nothing_behind_it() {
        let capsule = Capsule {
            a: Vec3::ZERO,
            b: Vec3::Y,
            radius: 0.1,
        };
        let entry = |origin, direction| capsule.span(origin, direction).map(|(entry, _)| entry);
        // Across the middle: the side, at the radius.
        let side = entry(Vec3::new(-1.0, 0.5, 0.0), Vec3::X).unwrap();
        assert!(close(side, 0.9), "{side}");
        // Down onto the top: the end's sphere.
        let top = entry(Vec3::new(0.0, 2.0, 0.0), Vec3::NEG_Y).unwrap();
        assert!(close(top, 0.9), "{top}");
        // Past an end, just outside the sphere's reach, misses.
        assert_eq!(entry(Vec3::new(-1.0, 1.11, 0.0), Vec3::X), None);
        // Just inside it grazes the end's sphere.
        assert!(entry(Vec3::new(-1.0, 1.05, 0.0), Vec3::X).is_some());
        // Pointing away, nothing.
        assert_eq!(entry(Vec3::new(-1.0, 0.5, 0.0), Vec3::NEG_X), None);
        // From inside, at once.
        assert_eq!(entry(Vec3::new(0.05, 0.5, 0.0), Vec3::X), Some(0.0));
    }

    #[test]
    fn a_span_runs_from_the_entry_to_the_exit_and_from_zero_inside() {
        let capsule = Capsule {
            a: Vec3::ZERO,
            b: Vec3::Y,
            radius: 0.1,
        };
        // Across the middle: in at the near side, out at the far side.
        let (entry, exit) = capsule.span(Vec3::new(-1.0, 0.5, 0.0), Vec3::X).unwrap();
        assert!(close(entry, 0.9) && close(exit, 1.1), "{entry} {exit}");
        // Along the axis, from below the bottom end to past the top end.
        let (entry, exit) = capsule.span(Vec3::new(0.0, -1.0, 0.0), Vec3::Y).unwrap();
        assert!(close(entry, 0.9) && close(exit, 2.1), "{entry} {exit}");
        // From inside, 4 cm under the surface: out through the near side, or across to the far one.
        let inside = Vec3::new(0.06, 0.5, 0.0);
        let (entry, exit) = capsule.span(inside, Vec3::X).unwrap();
        assert!(close(entry, 0.0) && close(exit, 0.04), "{entry} {exit}");
        let (_, exit) = capsule.span(inside, Vec3::NEG_X).unwrap();
        assert!(close(exit, 0.16), "{exit}");
        // From inside an end's sphere, out through its cap.
        let (_, exit) = capsule.span(Vec3::new(0.0, 1.05, 0.0), Vec3::Y).unwrap();
        assert!(close(exit, 0.05), "{exit}");
        // Behind the origin, nothing.
        assert_eq!(capsule.span(Vec3::new(1.0, 0.5, 0.0), Vec3::X), None);
    }

    #[test]
    fn an_oblique_ray_enters_where_its_points_first_come_within_the_radius() {
        let capsule = Capsule {
            a: Vec3::new(0.2, -0.3, 0.1),
            b: Vec3::new(-0.1, 0.6, 0.4),
            radius: 0.12,
        };
        let origin = Vec3::new(1.0, 0.8, -0.5);
        let direction = (Vec3::new(0.0, 0.2, 0.2) - origin).normalize();
        let (s, exit) = capsule.span(origin, direction).unwrap();
        // The entry and the exit lie on the surface, the points between inside and the points
        // before outside.
        assert!(capsule.clearance(origin + direction * s).abs() < 1.0e-4);
        assert!(capsule.clearance(origin + direction * exit).abs() < 1.0e-4);
        for step in 0..100 {
            let before = s * step as f32 / 100.0;
            assert!(capsule.clearance(origin + direction * before) > 0.0);
            let between = s + (exit - s) * (step as f32 + 0.5) / 100.0;
            assert!(capsule.clearance(origin + direction * between) < 0.0);
        }
    }
}
