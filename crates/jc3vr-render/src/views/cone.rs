//! What an extra view's camera can see: its field as bounding planes, and the test of a model's box
//! against them.

use glam::{Mat4, Quat, Vec3};
use jc3vr_view::views::Enclosure;

/// The field a view draws, unbounded in the distance.
#[derive(Clone, Copy, Debug)]
pub(super) struct ViewCone {
    apex: Vec3,
    /// The inward normals of the four sides, then of the plane through the camera: a point is inside
    /// when it lies on the positive side of them all.
    normals: [Vec3; 5],
}

impl ViewCone {
    /// The field of a camera at `apex` turned by `orientation`, looking along its negative Z, with
    /// the half-widths `tan` at unit distance.
    pub(super) fn new(apex: Vec3, orientation: Quat, tan: [f32; 2]) -> Self {
        let [x, y] = tan;
        let normals = [
            Vec3::new(1.0, 0.0, -x),
            Vec3::new(-1.0, 0.0, -x),
            Vec3::new(0.0, 1.0, -y),
            Vec3::new(0.0, -1.0, -y),
            Vec3::NEG_Z,
        ]
        .map(|normal| orientation * normal.normalize());
        Self { apex, normals }
    }

    /// The field of a camera placed by `world` with the standard `projection`, which need not be as wide on
    /// both sides.
    pub(super) fn through(world: Mat4, projection: Mat4) -> Self {
        let (across, along) = (projection.x_axis.x, projection.y_axis.y);
        let (right, up) = (projection.z_axis.x, projection.z_axis.y);
        let normals = [
            Vec3::new(across, 0.0, right - 1.0),
            Vec3::new(-across, 0.0, -right - 1.0),
            Vec3::new(0.0, along, up - 1.0),
            Vec3::new(0.0, -along, -up - 1.0),
            Vec3::NEG_Z,
        ]
        .map(|normal| world.transform_vector3(normal).normalize_or_zero());
        Self {
            apex: world.w_axis.truncate(),
            normals,
        }
    }

    /// Whether `point` is inside.
    pub(super) fn holds(&self, point: Vec3) -> bool {
        let to = point - self.apex;
        self.normals.iter().all(|normal| normal.dot(to) >= 0.0)
    }

    /// Whether what lies far along `way` is inside, wherever nearby it starts.
    pub(super) fn holds_way(&self, way: Vec3) -> bool {
        self.normals.iter().all(|normal| normal.dot(way) >= 0.0)
    }

    /// Whether any part of `bounds` may be inside. A box outside every plane's half-space on its own
    /// is told to be inside, which a corner of the field can do.
    pub(super) fn touches(&self, bounds: &PlacedBox) -> bool {
        let centre = bounds.centre - self.apex;
        self.normals.iter().all(|&normal| {
            let reach: f32 = bounds
                .half_axes
                .iter()
                .map(|&axis| normal.dot(axis).abs())
                .sum();
            normal.dot(centre) + reach + bounds.margin >= 0.0
        })
    }
}

/// A model's box placed in the world.
#[derive(Clone, Copy, Debug)]
pub(super) struct PlacedBox {
    centre: Vec3,
    half_axes: [Vec3; 3],
    /// How far beyond the box the model may reach, metres.
    margin: f32,
}

impl PlacedBox {
    /// The box from `min` to `max` in the space `world` places, or `None` when either cannot be a
    /// placed model's: a batch of instances and the blocks that fill the screen carry no placement or
    /// an unset one, and a block without bounds can answer with an empty box.
    pub(super) fn new(min: Vec3, max: Vec3, world: Mat4, margin: f32) -> Option<Self> {
        let half = (max - min) * 0.5;
        if !min.is_finite() || !max.is_finite() || half.min_element() < 0.0 || half == Vec3::ZERO {
            return None;
        }
        if !world.is_finite() || world.w_axis.truncate() == Vec3::ZERO {
            return None;
        }
        let axes = [world.x_axis, world.y_axis, world.z_axis].map(|axis| axis.truncate());
        if !axes
            .iter()
            .all(|axis| (MIN_SCALE..=MAX_SCALE).contains(&axis.length()))
        {
            return None;
        }
        Some(Self {
            centre: world.transform_point3((min + max) * 0.5),
            half_axes: [axes[0] * half.x, axes[1] * half.y, axes[2] * half.z],
            margin,
        })
    }

    /// The box of a closed space, `margin` metres larger on every side.
    pub(super) fn of_enclosure(space: &Enclosure, margin: f32) -> Self {
        let half = (space.max - space.min) * 0.5;
        let turn = space.pose.orientation;
        Self {
            centre: space.pose.position + turn * ((space.min + space.max) * 0.5),
            half_axes: [
                turn * Vec3::X * half.x,
                turn * Vec3::Y * half.y,
                turn * Vec3::Z * half.z,
            ],
            margin,
        }
    }

    /// Whether any part of `other` may be in this box, whose sides are square to one another. An `other`
    /// that only passes a corner can be told to be.
    pub(super) fn meets(&self, other: &PlacedBox) -> bool {
        let to = other.centre - self.centre;
        self.half_axes.iter().all(|&axis| {
            let Some(normal) = axis.try_normalize() else {
                return true;
            };
            let reach: f32 = other
                .half_axes
                .iter()
                .map(|&axis| normal.dot(axis).abs())
                .sum();
            normal.dot(to).abs() <= axis.length() + reach + self.margin + other.margin
        })
    }

    /// The world box from `min` to `max` of a model known to have one.
    pub(super) fn of_model(min: Vec3, max: Vec3, margin: f32) -> Self {
        let half = (max - min) * 0.5;
        Self {
            centre: (min + max) * 0.5,
            half_axes: [Vec3::X * half.x, Vec3::Y * half.y, Vec3::Z * half.z],
            margin,
        }
    }

    /// The world box from `min` to `max` of a model placed at `origin`, or `None` when it cannot be that
    /// model's: unset, larger than any model, or away from where the model stands.
    pub(super) fn around(min: Vec3, max: Vec3, origin: Vec3, margin: f32) -> Option<Self> {
        let half = (max - min) * 0.5;
        let centre = (min + max) * 0.5;
        if !min.is_finite()
            || !max.is_finite()
            || !origin.is_finite()
            || origin == Vec3::ZERO
            || half.min_element() < 0.0
            || half == Vec3::ZERO
            || half.max_element() > MAX_HALF_M
        {
            return None;
        }
        let reach = (half + 1.0) * MAX_ORIGIN_REACH;
        if (centre - origin).abs().cmpgt(reach).any() {
            return None;
        }
        Some(Self::of_model(min, max, margin))
    }
}

/// The largest half-side a model's world box can have, metres, and how many half-sides (and as many
/// metres) from its origin the box can be centred.
const MAX_HALF_M: f32 = 250.0;
const MAX_ORIGIN_REACH: f32 = 4.0;

/// The scales a placed model's axes can have; a transform outside them was never set.
const MIN_SCALE: f32 = 1e-3;
const MAX_SCALE: f32 = 1e3;

#[cfg(test)]
mod tests {
    use test_case::test_case;

    use super::*;

    /// Ten degrees across and five up and down, at the origin of a camera placed at `(100, 50, 0)`.
    fn cone(orientation: Quat) -> ViewCone {
        ViewCone::new(
            Vec3::new(100.0, 50.0, 0.0),
            orientation,
            [5.0_f32.to_radians().tan(), 2.5_f32.to_radians().tan()],
        )
    }

    #[test]
    fn a_world_box_is_its_models_only_near_where_the_model_stands() {
        let at = Vec3::new(100.0, 50.0, -20.0);
        let around = |min: Vec3, max: Vec3, origin| PlacedBox::around(min, max, origin, 0.0);
        let bounds = around(at - 1.0, at + 1.0, at).unwrap();
        assert!(cone(Quat::IDENTITY).touches(&bounds));
        assert!(around(at - 1.0, at + 1.0, at + 100.0).is_none());
        assert!(around(at - 1.0, at + 1.0, Vec3::ZERO).is_none());
        assert!(around(Vec3::ZERO, Vec3::ZERO, at).is_none());
        assert!(around(at + 1.0, at - 1.0, at).is_none());
        assert!(around(at - 1e4, at + 1e4, at).is_none());
        assert!(around(Vec3::NAN, at, at).is_none());
    }

    fn unit_box(at: Vec3) -> PlacedBox {
        PlacedBox::new(
            Vec3::splat(-0.5),
            Vec3::splat(0.5),
            Mat4::from_translation(at),
            0.0,
        )
        .unwrap()
    }

    #[test_case(Vec3::new(0.0, 0.0, -100.0), true; "ahead")]
    #[test_case(Vec3::new(8.9, 0.0, -100.0), true; "its side reaches in")]
    #[test_case(Vec3::new(9.6, 0.0, -100.0), false; "beside the field")]
    #[test_case(Vec3::new(0.0, 5.2, -100.0), false; "above the field")]
    #[test_case(Vec3::new(0.0, 0.0, 100.0), false; "behind")]
    #[test_case(Vec3::ZERO, true; "around the camera")]
    fn a_box_is_tested_against_every_side(offset: Vec3, inside: bool) {
        for turn in [
            Quat::IDENTITY,
            Quat::from_euler(glam::EulerRot::YXZ, 1.0, 0.4, 0.0),
        ] {
            // The box turns with the camera, so the answer must not depend on where it looks.
            let bounds = PlacedBox::new(
                Vec3::splat(-0.5),
                Vec3::splat(0.5),
                Mat4::from_rotation_translation(turn, Vec3::new(100.0, 50.0, 0.0) + turn * offset),
                0.0,
            )
            .unwrap();
            assert_eq!(cone(turn).touches(&bounds), inside);
        }
    }

    /// A field read from a projection is the one it was made of, on each side of its own width.
    #[test]
    fn a_projection_gives_its_field() {
        let turn = Quat::from_euler(glam::EulerRot::YXZ, 1.0, 0.4, 0.0);
        let world = Mat4::from_rotation_translation(turn, Vec3::new(100.0, 50.0, 0.0));
        let (left, right, down, up) = (-0.5, 0.25, -0.75, 1.0);
        let projection = Mat4::frustum_rh(left, right, down, up, 1.0, 100.0);
        let field = ViewCone::through(world, projection);
        let holds = |x: f32, y: f32| {
            field.holds(world.transform_point3(Vec3::new(x * 10.0, y * 10.0, -10.0)))
        };
        assert!(holds(0.0, 0.0));
        assert!(holds(left + 0.01, up - 0.01) && holds(right - 0.01, down + 0.01));
        assert!(!holds(left - 0.01, 0.0) && !holds(right + 0.01, 0.0));
        assert!(!holds(0.0, down - 0.01) && !holds(0.0, up + 0.01));
        assert!(!field.holds(world.transform_point3(Vec3::Z)));
    }

    #[test]
    fn a_closed_space_holds_what_reaches_into_it() {
        let turn = Quat::from_rotation_y(0.6);
        let at = Vec3::new(100.0, 50.0, 0.0);
        let space = PlacedBox::of_enclosure(
            &Enclosure {
                pose: jc3vr_view::views::Pose {
                    position: at,
                    orientation: turn,
                },
                min: Vec3::new(-1.0, 0.0, -2.0),
                max: Vec3::new(1.0, 2.0, 3.0),
                own_walls: false,
            },
            0.25,
        );
        let meets = |local: Vec3| space.meets(&unit_box(at + turn * local));
        assert!(meets(Vec3::new(0.0, 1.0, 0.0)));
        assert!(meets(Vec3::new(0.0, 1.0, 3.6)), "reaching in at the back");
        assert!(!meets(Vec3::new(0.0, 1.0, -4.0)), "beyond the front");
        assert!(!meets(Vec3::new(2.5, 1.0, 0.0)), "beside it");
        assert!(!meets(Vec3::new(0.0, -1.0, 0.0)), "under it");
        // A house around the whole vehicle.
        let house = PlacedBox::of_model(at - 20.0, at + 20.0, 0.0);
        assert!(space.meets(&house));
    }

    #[test]
    fn a_margin_and_a_scale_reach_further() {
        let beside = Vec3::new(100.0, 50.0, 0.0) + Vec3::new(12.0, 0.0, -100.0);
        assert!(!cone(Quat::IDENTITY).touches(&unit_box(beside)));
        let place = Mat4::from_translation(beside);
        let (min, max) = (Vec3::splat(-0.5), Vec3::splat(0.5));
        let wide = PlacedBox::new(min, max, place, 3.0).unwrap();
        assert!(cone(Quat::IDENTITY).touches(&wide));
        let large =
            PlacedBox::new(min, max, place * Mat4::from_scale(Vec3::splat(8.0)), 0.0).unwrap();
        assert!(cone(Quat::IDENTITY).touches(&large));
    }

    #[test]
    fn what_is_not_a_placed_model_has_no_box() {
        let (min, max) = (Vec3::splat(-1.0), Vec3::splat(1.0));
        let placed = Mat4::from_translation(Vec3::X);
        assert!(PlacedBox::new(min, max, placed, 0.0).is_some());
        assert!(PlacedBox::new(min, max, Mat4::IDENTITY, 0.0).is_none());
        assert!(PlacedBox::new(Vec3::ZERO, Vec3::ZERO, placed, 0.0).is_none());
        assert!(PlacedBox::new(max, min, placed, 0.0).is_none());
        assert!(PlacedBox::new(min, Vec3::NAN, placed, 0.0).is_none());
        let unset = Mat4::from_cols_array(&[f32::from_bits(0xCDCD_CDCD); 16]);
        assert!(PlacedBox::new(min, max, unset, 0.0).is_none());
    }
}
