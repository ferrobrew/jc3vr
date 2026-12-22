//! How far a leg reaches: how far across the ground an ankle may stand from its hip, and how far
//! the pelvis must come down for the feet to be within their legs' reach.

use glam::{Vec2, Vec3};

/// What a leg that reaches `reach_m` has left square to a way it already spans `spanned_m` of: how
/// far across the ground its ankle may stand from a hip that high over it, or how high its hip may
/// stand over an ankle that far across. Zero where the span is longer than the leg.
pub fn left_of_reach(reach_m: f32, spanned_m: f32) -> f32 {
    let square = reach_m * reach_m - spanned_m * spanned_m;
    if square.is_finite() {
        square.max(0.0).sqrt()
    } else {
        0.0
    }
}

/// How far the hips at `hips` must come down for every ankle in `ankles` to stand within `reach_m`
/// of its hip, at most `max_m`, metres.
pub fn pelvis_drop(hips: [Vec3; 2], ankles: [Option<Vec3>; 2], reach_m: f32, max_m: f32) -> f32 {
    let mut drop = 0.0f32;
    for (hip, ankle) in hips.iter().zip(ankles) {
        let Some(ankle) = ankle else {
            continue;
        };
        let offset = *hip - ankle;
        let flat = Vec2::new(offset.x, offset.z).length();
        if flat >= reach_m || !flat.is_finite() {
            drop = drop.max(max_m);
            continue;
        }
        drop = drop.max(offset.y - left_of_reach(reach_m, flat));
    }
    if drop.is_finite() {
        drop.clamp(0.0, max_m.max(0.0))
    } else {
        0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pelvis_comes_down_only_as_far_as_the_feet_need() {
        let hips = [Vec3::new(-0.1, 0.95, 0.0), Vec3::new(0.1, 0.95, 0.0)];
        let reach = 0.85;
        let under = [
            Some(Vec3::new(-0.1, 0.1, 0.0)),
            Some(Vec3::new(0.1, 0.1, 0.0)),
        ];
        assert!(pelvis_drop(hips, under, reach, 0.2) < 1.0e-6);
        // A foot 30 cm aside: the hips come down so the leg just reaches it.
        let aside = Vec3::new(-0.4, 0.1, 0.0);
        let drop = pelvis_drop(hips, [Some(aside), None], reach, 0.2);
        let hip = hips[0] - Vec3::Y * drop;
        assert!((hip.distance(aside) - reach).abs() < 1.0e-4);
        // Out of reach altogether: the most.
        let far = [Some(Vec3::new(-1.5, 0.1, 0.0)), None];
        assert_eq!(pelvis_drop(hips, far, reach, 0.2), 0.2);
        assert_eq!(pelvis_drop(hips, [None, None], reach, 0.2), 0.0);
    }

    #[test]
    fn a_leg_spans_a_right_triangle() {
        let across_m = left_of_reach(0.88, 0.77);
        assert!((left_of_reach(0.88, across_m) - 0.77).abs() < 1.0e-5);
        assert_eq!(left_of_reach(0.8, 0.9), 0.0);
        assert_eq!(left_of_reach(f32::NAN, 0.9), 0.0);
    }
}
