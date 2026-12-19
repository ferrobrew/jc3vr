//! The part of the view both eyes see, as the runtime reports it, for placing the grab hints toward
//! its lower corners. Pure.
//!
//! Each eye's field is its located field of view (the tangents of its edges on the plane `z = -1`
//! of the eye's own space), turned from the head by the display's canting, less the triangles of
//! the runtime's hidden-area mesh (`XR_KHR_visibility_mask`), which are in the same tangent space.
//! A direction is seen when both eyes see it, so a hint placed in the field is drawn in both eyes'
//! images. Directions are in the head's own space, OpenXR's: +X right, +Y up, and -Z forward.
//!
//! What the lenses show can be narrower than what the runtime reports: the 18 December take's
//! runtime reported about 97 degrees each way per eye and a hidden-area mesh of four small corner
//! triangles, while the headset shows noticeably less. The hints' place is therefore a share of the
//! reported field (`grab_hint.field_share` in `hud/world_markers.toml`), not its edge.

use glam::{Quat, Vec2, Vec3};
use jc3vr_input::frame::Hand;

/// One eye's view as the runtime reports it.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct EyeField {
    /// The tangents of the field of view's left, right, down, and up edges; left and down are
    /// negative.
    pub tangents: [f32; 4],
    /// The eye's turn from the head: the display's canting.
    pub turn: Quat,
    /// The hidden-area mesh's triangles, in the eye's tangent space.
    pub hidden: Vec<[Vec2; 3]>,
}

impl EyeField {
    /// The eye's field from its field-of-view angles (left, right, up, and down, radians, as the
    /// runtime reports them), its turn from the head, and the hidden-area mesh's vertices and
    /// indices; an index out of range drops its triangle.
    pub fn new(fov: [f32; 4], turn: Quat, vertices: &[[f32; 2]], indices: &[u32]) -> Self {
        let [left, right, up, down] = fov.map(f32::tan);
        let hidden = indices
            .as_chunks::<3>()
            .0
            .iter()
            .filter_map(|triangle| {
                let [a, b, c] = triangle.map(|i| vertices.get(i as usize).copied().map(Vec2::from));
                Some([a?, b?, c?])
            })
            .collect();
        Self {
            tangents: [left, right, down, up],
            turn,
            hidden,
        }
    }

    /// Whether the eye sees `direction`, in the head's space: in front of it, inside its field of
    /// view, and outside every hidden triangle.
    fn sees(&self, direction: Vec3) -> bool {
        let local = self.turn.inverse() * direction;
        if !local.is_finite() || local.z >= 0.0 {
            return false;
        }
        let point = Vec2::new(local.x, local.y) / -local.z;
        let [left, right, down, up] = self.tangents;
        (left..=right).contains(&point.x)
            && (down..=up).contains(&point.y)
            && !self.hidden.iter().any(|t| inside(point, t))
    }
}

/// The field both eyes see.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct VisibleField {
    pub eyes: [EyeField; 2],
}

impl VisibleField {
    /// Whether both eyes see `direction`, in the head's space.
    pub fn sees(&self, direction: Vec3) -> bool {
        self.eyes.iter().all(|eye| eye.sees(direction))
    }

    /// The direction, in the head's space, toward the lower corner of the field on `side`: `share.x`
    /// of the way from straight ahead to the field's edge on that side, and `share.y` of the way
    /// down to its bottom edge, each measured as an angle along the head's level and upright axes.
    /// Pulled in toward straight ahead until both eyes see it, should a hidden corner cut it off.
    /// `None` when straight ahead is not seen.
    pub fn lower_corner(&self, side: Hand, share: Vec2) -> Option<Vec3> {
        if !self.sees(Vec3::NEG_Z) {
            return None;
        }
        let sign = match side {
            Hand::Left => -1.0,
            Hand::Right => 1.0,
        };
        let across = self.edge(|angle| direction(sign * angle, 0.0));
        let down = self.edge(|angle| direction(0.0, -angle));
        let (azimuth, elevation) = (
            sign * across * share.x.clamp(0.0, 1.0),
            -down * share.y.clamp(0.0, 1.0),
        );
        let reach = self.reach(|t| direction(azimuth * t, elevation * t));
        Some(direction(azimuth * reach, elevation * reach))
    }

    /// The largest angle up to a right angle for which `ray` is still seen, from straight ahead.
    fn edge(&self, ray: impl Fn(f32) -> Vec3) -> f32 {
        self.reach(|t| ray(t * std::f32::consts::FRAC_PI_2)) * std::f32::consts::FRAC_PI_2
    }

    /// The largest fraction `t` in 0 to 1 of a path from straight ahead for which `at(t)` is still
    /// seen, by bisection; the field is taken to be convex along the path.
    fn reach(&self, at: impl Fn(f32) -> Vec3) -> f32 {
        if self.sees(at(1.0)) {
            return 1.0;
        }
        let (mut seen, mut unseen) = (0.0_f32, 1.0_f32);
        for _ in 0..BISECTIONS {
            let mid = (seen + unseen) * 0.5;
            if self.sees(at(mid)) {
                seen = mid;
            } else {
                unseen = mid;
            }
        }
        seen
    }
}

/// The unit direction at `azimuth` to the right of straight ahead and `elevation` above the level,
/// radians, in the head's space.
pub(crate) fn direction(azimuth: f32, elevation: f32) -> Vec3 {
    let level = elevation.cos();
    Vec3::new(
        azimuth.sin() * level,
        elevation.sin(),
        -azimuth.cos() * level,
    )
}

/// How many halvings the edge searches take: a right angle over 2^20 is far below a texel.
const BISECTIONS: u32 = 20;

/// Whether `point` lies inside the triangle `t`, edges included, either winding.
fn inside(point: Vec2, t: &[Vec2; 3]) -> bool {
    let side = |a: Vec2, b: Vec2| (b - a).perp_dot(point - a);
    let (d0, d1, d2) = (side(t[0], t[1]), side(t[1], t[2]), side(t[2], t[0]));
    let negative = d0 < 0.0 || d1 < 0.0 || d2 < 0.0;
    let positive = d0 > 0.0 || d1 > 0.0 || d2 > 0.0;
    !(negative && positive)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn deg(angle: f32) -> f32 {
        angle.to_radians()
    }

    /// The 18 December take's runtime: about 48.5 degrees each way per eye, each eye turned about
    /// 6.2 degrees outward.
    fn eye(turn_deg: f32, hidden: (&[[f32; 2]], &[u32])) -> EyeField {
        let half = deg(48.5);
        EyeField::new(
            [-half, half, half, -half],
            Quat::from_rotation_y(deg(turn_deg)),
            hidden.0,
            hidden.1,
        )
    }

    fn field(hidden: (&[[f32; 2]], &[u32])) -> VisibleField {
        VisibleField {
            eyes: [eye(6.2, hidden), eye(-6.2, hidden)],
        }
    }

    fn angles(direction: Vec3) -> (f32, f32) {
        (
            direction.x.atan2(-direction.z).to_degrees(),
            direction.y.asin().to_degrees(),
        )
    }

    #[test]
    fn straight_ahead_and_the_axes_are_seen() {
        let field = field((&[], &[]));
        assert!(field.sees(Vec3::NEG_Z));
        assert!(!field.sees(Vec3::Z));
        assert!(field.sees(direction(deg(40.0), 0.0)));
        // The canted eyes overlap to about 48.5 - 6.2 degrees either side.
        assert!(!field.sees(direction(deg(43.0), 0.0)));
        assert!(!field.sees(direction(deg(-43.0), 0.0)));
        assert!(field.sees(direction(0.0, deg(-48.0))));
        assert!(!field.sees(direction(0.0, deg(-49.0))));
    }

    #[test]
    fn the_lower_corners_sit_their_shares_toward_the_edges() {
        let field = field((&[], &[]));
        let share = Vec2::new(0.5, 0.5);
        let (azimuth, elevation) = angles(field.lower_corner(Hand::Left, share).unwrap());
        assert!((azimuth + 0.5 * 42.3).abs() < 0.3, "{azimuth}");
        assert!((elevation + 0.5 * 48.5).abs() < 0.3, "{elevation}");
        let (azimuth, _) = angles(field.lower_corner(Hand::Right, share).unwrap());
        assert!((azimuth - 0.5 * 42.3).abs() < 0.3, "{azimuth}");
        // A share of nothing is straight ahead.
        let ahead = field.lower_corner(Hand::Left, Vec2::ZERO).unwrap();
        assert!(ahead.abs_diff_eq(Vec3::NEG_Z, 1e-5));
    }

    /// A hidden triangle over the lower corners pulls the corner in along its line until both eyes
    /// see it.
    #[test]
    fn a_hidden_corner_pulls_the_hint_in() {
        // Each eye's lower left and lower right corners hidden by a large triangle.
        let vertices = [
            [-1.2, -1.2],
            [0.2, -1.2],
            [-1.2, 0.2],
            [1.2, -1.2],
            [-0.2, -1.2],
            [1.2, 0.2],
        ];
        let indices = [0, 1, 2, 3, 4, 5];
        let field = field((&vertices, &indices));
        let share = 0.9;
        let corner = field.lower_corner(Hand::Left, Vec2::splat(share)).unwrap();
        assert!(field.sees(corner));
        let (azimuth, elevation) = angles(corner);
        // On the hidden triangle's edge: a little farther out is hidden.
        let farther = direction(deg(azimuth * 1.02), deg(elevation * 1.02));
        assert!(!field.sees(farther));
        // On the line from straight ahead toward the share's point, short of it.
        let across = field.edge(|angle| direction(-angle, 0.0)).to_degrees();
        let down = field.edge(|angle| direction(0.0, -angle)).to_degrees();
        assert!((azimuth / elevation - across / down).abs() < 1e-3);
        assert!(azimuth > -across * share && elevation > -down * share);
    }

    #[test]
    fn nothing_is_placed_when_straight_ahead_is_hidden() {
        let vertices = [[-1.0, -1.0], [1.0, -1.0], [0.0, 1.0]];
        let field = field((&vertices, &[0, 1, 2]));
        assert_eq!(field.lower_corner(Hand::Left, Vec2::splat(0.5)), None);
    }

    #[test]
    fn a_triangle_contains_its_inside_in_either_winding() {
        let t = [Vec2::ZERO, Vec2::X, Vec2::Y];
        let reversed = [Vec2::ZERO, Vec2::Y, Vec2::X];
        for triangle in [t, reversed] {
            assert!(inside(Vec2::splat(0.25), &triangle));
            assert!(!inside(Vec2::splat(0.75), &triangle));
            assert!(inside(Vec2::ZERO, &triangle));
        }
    }

    #[test]
    fn an_index_out_of_range_drops_its_triangle() {
        let eye = EyeField::new(
            [-1.0, 1.0, 1.0, -1.0],
            Quat::IDENTITY,
            &[[0.0, 0.0]],
            &[0, 1, 2],
        );
        assert!(eye.hidden.is_empty());
    }
}
