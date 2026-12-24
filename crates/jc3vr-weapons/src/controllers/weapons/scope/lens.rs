//! The lens's geometry, all pure: where the eyepiece is, which eye sights through it, and the lens
//! draw it hands the pass ([`jc3vr_view::controllers::lens_frame`]), which holds the draw's
//! constants.
//!
//! The sight line is kept in the holding hand's wrist frame between aim updates, so the lens follows
//! the controller at frame rate while the sight line itself is refreshed at the sim rate. The
//! eyepiece is on the sight line, as far behind its origin, which is over the muzzle, as the glass of
//! the gun's scope is ([`Lens::new`]), and the lens is a disc there, facing back along the sight line
//! and as large as the glass, so the scope's housing stays visible around it.
//!
//! The lens magnifies the view around the sight line: a point of the lens that the eye sees at a
//! tangent `t` off the sight line shows the scene at `t / zoom` off it, wherever the eye is, as a
//! telescope does. So the picture slides behind the glass as the eye moves, and the crosshair stays on
//! the target. An eye off the axis by more than the eye box ([`EyeBox`]) sees a black crescent come
//! in, and then nothing. The point the lens shows is taken
//! at the sight line's focus distance (the aim point's distance), projected into the source eye's
//! image, so the image is correct at the target and the parallax between the eyes vanishes there.

use glam::Vec3;
use jc3vr_body::controllers::aim::{ray::Ray, sights::table::Eyepiece};
use jc3vr_input::frame::{Hand, Pose};
use jc3vr_view::controllers::lens_frame::{EyeBox, LensDraw};
use serde::Deserialize;

/// How large the scope's lens is, how much it zooms, and when it shows.
///
/// The lens's geometry and look: the `scope.lens` section of the handling tuning
/// ([`crate::controllers::weapons::handling_tuning::HANDLING`]).
#[derive(Debug, Copy, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LensTuning {
    /// How much the scope magnifies.
    pub zoom: f32,
    /// How large the lens is, as its radius, on a scoped gun whose entry in the sight table does not
    /// say.
    ///
    /// The entry's own ([`TableEntry::eyepiece`]) is measured on the gun's model.
    ///
    /// [`TableEntry::eyepiece`]: jc3vr_body::controllers::aim::sights::table::TableEntry::eyepiece
    pub(crate) lens_radius_m: f32,
    /// How far behind the muzzle the eyepiece sits on such a gun, along the line of sight.
    pub(crate) eyepiece_back_m: f32,
    /// How much larger than the scope's glass the lens is drawn, as a factor of its radius, so that no
    /// sliver of the model's own glass shows beside it.
    pub(crate) glass_cover: f32,
    /// How close an eye must be to the eyepiece for the zoomed view to show. With the stock at the
    /// shoulder and the head up, the eye is about 0.17 m from a rifle's eyepiece.
    pub(crate) max_eye_distance_m: f32,
    /// The nearest to the glass the eye is taken to be when the scope's picture is sized. Lower widens
    /// the picture for an eye right at the glass, and so makes it coarser there.
    ///
    /// The picture's reach grows without bound towards the glass, and a headset keeps the eye from it.
    pub(crate) min_eye_relief_m: f32,
    /// Where the dark rim of the lens starts, as a fraction of its radius.
    pub vignette_start: f32,
    /// The nearest the scope focuses. Nearer would make the view swing between the eyes.
    ///
    /// A closer aim point would make the other eye's image swing with the tiny parallax between the
    /// eyes.
    pub(crate) min_focus_m: f32,
    /// How far off the scope's axis the eye may be and still see the whole picture.
    ///
    /// The cheek weld brings the gun the rest of the way ([`AdsTuning::weld_lock_m`]), so the picture
    /// clears as the gun settles onto the eye.
    ///
    /// [`AdsTuning::weld_lock_m`]: crate::controllers::weapons::ads::AdsTuning::weld_lock_m
    pub(crate) eye_box_clear_m: f32,
    /// How far off the scope's axis the eye must be for the picture to go dark altogether. In between,
    /// a black crescent comes in from the side the eye moved to, as in a real scope.
    pub(crate) eye_box_dark_m: f32,
    /// How far ahead of the eyepiece the scope's picture is taken from, along the line of sight. It is
    /// about where the front glass is, so nothing beside the gun gets in the way.
    pub(crate) objective_forward_m: f32,
    /// How many pixels wide and high the scope's picture is. More is sharper and smoother at the
    /// edges, and takes a little longer to draw.
    ///
    /// The lens covers some 400 to 600 pixels of an eye, so a picture about twice that is averaged down
    /// as it is shown, which is all the antialiasing it gets.
    pub(crate) picture_px: u32,
    /// How much wider than the lens needs the scope's picture is drawn, as a fraction, so that its edge
    /// never shows.
    pub(crate) picture_margin: f32,
}

/// The sight line in the holding hand's wrist frame.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(crate) struct SightAnchor {
    pub hand: Hand,
    /// The sight line's origin, in the wrist frame.
    pub origin: Vec3,
    /// The sight line's direction, in the wrist frame.
    pub direction: Vec3,
    /// The distance along the sight line to the aim point, metres.
    pub focus_m: f32,
}

impl SightAnchor {
    /// The sight line `ray` of the gun in `hand`, whose wrist is at `wrist`, focused at `focus_m`.
    pub fn new(
        hand: Hand,
        ray: &Ray,
        wrist: Pose,
        focus_m: f32,
        config: &LensTuning,
    ) -> SightAnchor {
        let to_wrist = wrist.inverse();
        SightAnchor {
            hand,
            origin: to_wrist.position + to_wrist.orientation * ray.origin,
            direction: to_wrist.orientation * ray.direction,
            focus_m: focus_m.max(config.min_focus_m),
        }
    }

    /// The sight line in the world for the wrist at `wrist`.
    pub fn place(&self, wrist: Pose) -> Option<Ray> {
        Ray::new(
            wrist.position + wrist.orientation * self.origin,
            wrist.orientation * self.direction,
        )
    }
}

/// The scope's lens in the world for a frame.
#[derive(Debug, Copy, Clone, PartialEq)]
pub struct Lens {
    /// The eyepiece's centre.
    pub eyepiece: Vec3,
    /// The sight line's direction, a unit vector.
    pub direction: Vec3,
    /// The distance along the sight line to the aim point, metres.
    pub focus_m: f32,
    /// The lens's radius: that of the glass the scope's housing leaves visible.
    pub radius_m: f32,
}

impl Lens {
    /// The lens of the scope on `sight`, focused at `focus_m`, over the glass of its `eyepiece`, or
    /// as the tuning has it for a gun whose eyepiece is not known.
    pub fn new(sight: &Ray, focus_m: f32, eyepiece: Option<Eyepiece>, config: &LensTuning) -> Lens {
        let eyepiece = eyepiece.unwrap_or(Eyepiece {
            back_m: config.eyepiece_back_m,
            radius_m: config.lens_radius_m,
        });
        Lens {
            eyepiece: sight.at(-eyepiece.back_m),
            radius_m: eyepiece.radius_m,
            direction: sight.direction,
            focus_m: focus_m.max(config.min_focus_m),
        }
    }

    /// How far off the sight line the picture an eye at `eye` sees reaches, as a tangent: the lens's far
    /// edge as that eye sees it, over the zoom.
    pub(crate) fn reach(&self, eye: Vec3, config: &LensTuning) -> f32 {
        let from_eye = self.eyepiece - eye;
        let along = from_eye.dot(self.direction).max(config.min_eye_relief_m);
        let off = from_eye.reject_from_normalized(self.direction).length();
        (off + self.radius_m * config.glass_cover) / (along * config.zoom.max(1.0))
    }

    /// What an eye at `eye` behind the lens sees of the picture.
    pub(crate) fn view(&self, eye: Vec3, config: &LensTuning) -> LensView {
        let off_axis_m = (eye - self.eyepiece)
            .reject_from_normalized(self.direction)
            .length();
        LensView {
            off_axis_m,
            picture: if off_axis_m <= config.eye_box_clear_m {
                LensPicture::Whole
            } else if off_axis_m < config.eye_box_dark_m {
                LensPicture::Shaded
            } else {
                LensPicture::Dark
            },
        }
    }
}

/// What an eye sees of a scope's picture.
#[derive(Debug, Copy, Clone, PartialEq)]
pub struct LensView {
    /// How far the eye is off the scope's axis, metres.
    pub off_axis_m: f32,
    /// How much of the picture it sees there.
    pub picture: LensPicture,
}

/// How much of a scope's picture an eye sees, by how far off the scope's axis it is.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum LensPicture {
    /// All of it.
    Whole,
    /// A crescent of it is black.
    Shaded,
    /// All of it is black.
    Dark,
}

impl LensPicture {
    pub fn label(self) -> &'static str {
        match self {
            LensPicture::Whole => "the whole picture",
            LensPicture::Shaded => "part of the picture",
            LensPicture::Dark => "only black",
        }
    }
}

/// The eye nearest the eyepiece and its distance, among the eyes whose positions are known.
pub(crate) fn nearest_eye(eyepiece: Vec3, eyes: [Option<Vec3>; 2]) -> Option<(usize, f32)> {
    eyes.iter()
        .enumerate()
        .filter_map(|(i, eye)| eye.map(|p| (i, p.distance(eyepiece))))
        .min_by(|a, b| a.1.total_cmp(&b.1))
}

/// The eye that sights through the lens: the nearest one, when it is within `max_distance` of the
/// eyepiece and behind it (looking along the sight line), so that a scope held backwards or beside
/// the head draws nothing.
pub(crate) fn sighting_eye(
    lens: &Lens,
    eyes: [Option<Vec3>; 2],
    max_distance: f32,
) -> Option<usize> {
    let (eye, distance) = nearest_eye(lens.eyepiece, eyes)?;
    let behind = (lens.eyepiece - eyes[eye]?).dot(lens.direction) > 0.0;
    (distance <= max_distance && behind).then_some(eye)
}

/// The lens's draw: its geometry with the tuning's look.
pub(crate) fn draw_of(lens: &Lens, config: &LensTuning) -> LensDraw {
    LensDraw {
        eyepiece: lens.eyepiece,
        direction: lens.direction,
        focus_m: lens.focus_m,
        radius_m: lens.radius_m * config.glass_cover,
        zoom: config.zoom,
        vignette_start: config.vignette_start,
        eye_box: EyeBox {
            clear_m: config.eye_box_clear_m,
            dark_m: config.eye_box_dark_m,
        },
    }
}

#[cfg(test)]
mod tests {
    use glam::{Mat4, Quat, Vec2, Vec4};
    use jc3vr_view::controllers::lens_frame::{EyeCamera, LensConstants};

    use super::*;
    use crate::controllers::weapons::handling_tuning::HANDLING;

    /// Where the lens pixel shader looks for what an eye sees at `q` (the lens's unit disc, +x right
    /// and +y up): the scene point relative to the source eye, and the tangents off the sight line
    /// the eye sees that point of the lens at, where the crosshair is at zero.
    fn sample_point(c: &LensConstants, q: Vec2) -> (Vec3, Vec2) {
        let [right, up, direction] = [c.right, c.up, c.direction].map(Vec3::from_array);
        let from_eye = Vec3::from_array(c.eyepiece_from_eye) + (right * q.x + up * q.y) * c.radius;
        let seen = Vec2::new(from_eye.dot(right), from_eye.dot(up)) / from_eye.dot(direction);
        let along = (direction + (right * seen.x + up * seen.y) / c.zoom).normalize();
        (
            Vec3::from_array(c.eyepiece_from_source) + along * c.focus,
            seen,
        )
    }

    /// The constants for a lens at the origin along -Z, seen by an eye at `eye`.
    fn seen_from(eye: Vec3) -> LensConstants {
        let lens = Lens {
            eyepiece: Vec3::ZERO,
            direction: Vec3::NEG_Z,
            focus_m: 200.0,
            radius_m: 0.013,
        };
        let camera = EyeCamera {
            position: eye,
            offset_view_projection: Mat4::IDENTITY,
        };
        draw_of(&lens, &config()).constants(&camera, &camera)
    }

    fn config() -> LensTuning {
        HANDLING.get().scope.lens
    }

    #[test]
    fn the_anchor_round_trips_through_the_wrist() {
        let wrist = Pose {
            position: Vec3::new(10.0, 2.0, -3.0),
            orientation: Quat::from_rotation_y(0.8) * Quat::from_rotation_x(-0.3),
        };
        let ray = Ray::new(Vec3::new(10.2, 2.1, -3.5), Vec3::new(0.1, 0.0, -1.0)).unwrap();
        let anchor = SightAnchor::new(Hand::Right, &ray, wrist, 120.0, &config());
        let placed = anchor.place(wrist).unwrap();
        assert!(placed.origin.distance(ray.origin) < 1e-4);
        assert!(placed.direction.distance(ray.direction) < 1e-5);

        let moved = Pose {
            position: wrist.position + Vec3::X,
            orientation: wrist.orientation,
        };
        let placed = anchor.place(moved).unwrap();
        assert!(placed.origin.distance(ray.origin + Vec3::X) < 1e-4);
    }

    #[test]
    fn the_eyepiece_is_behind_the_sight_origin() {
        let sight = Ray::new(Vec3::ZERO, Vec3::NEG_Z).unwrap();
        let lens = Lens::new(&sight, 50.0, None, &config());
        assert!((lens.eyepiece - Vec3::Z * config().eyepiece_back_m).length() < 1e-6);
    }

    /// Every scene direction the lens shows an eye lies within the picture's reach.
    #[test]
    fn the_picture_reaches_as_far_as_the_lens_shows() {
        let config = config();
        let lens = Lens {
            eyepiece: Vec3::ZERO,
            direction: Vec3::NEG_Z,
            focus_m: 200.0,
            radius_m: 0.013,
        };
        for eye in [
            Vec3::new(0.0, 0.0, 0.08),
            Vec3::new(0.012, -0.008, 0.17),
            Vec3::new(-0.025, 0.01, 0.1),
        ] {
            let constants = seen_from(eye);
            let reach = lens.reach(eye, &config);
            for step in 0..16 {
                let angle = step as f32 * std::f32::consts::TAU / 16.0;
                let (_, seen) = sample_point(&constants, Vec2::from_angle(angle));
                assert!(seen.length() / constants.zoom <= reach + 1e-5, "{eye}");
            }
        }
    }

    #[test]
    fn the_sighting_eye_is_the_nearest_behind_the_lens() {
        let lens = Lens {
            eyepiece: Vec3::new(-0.03, 0.0, 0.0),
            direction: Vec3::NEG_Z,
            focus_m: 100.0,
            radius_m: 0.013,
        };
        let cases: [([Option<Vec3>; 2], Option<usize>); 4] = [
            // The left eye is nearer.
            (
                [
                    Some(Vec3::new(-0.032, 0.0, 0.1)),
                    Some(Vec3::new(0.032, 0.0, 0.1)),
                ],
                Some(0),
            ),
            // Both eyes are too far.
            (
                [
                    Some(Vec3::new(-0.032, 0.0, 0.4)),
                    Some(Vec3::new(0.032, 0.0, 0.4)),
                ],
                None,
            ),
            // The eye is in front of the lens.
            ([Some(Vec3::new(-0.032, 0.0, -0.1)), None], None),
            // Only the right eye is known.
            ([None, Some(Vec3::new(0.0, 0.0, 0.05))], Some(1)),
        ];
        for (eyes, expected) in cases {
            assert_eq!(sighting_eye(&lens, eyes, 0.15), expected, "{eyes:?}");
        }
    }

    #[test]
    fn the_lens_magnifies_by_the_zoom_wherever_the_eye_is() {
        let zoom = config().zoom;
        for eye in [
            Vec3::new(0.0, 0.0, 0.08),
            Vec3::new(0.0, 0.0, 0.2),
            Vec3::new(0.012, -0.008, 0.17),
        ] {
            let c = seen_from(eye);
            // Two points of the lens apart by an angle show scene points apart by that over the zoom.
            let shown = |q| {
                let (point, seen) = sample_point(&c, q);
                (Vec2::new(point.x, point.y) / -point.z, seen)
            };
            let ((a, seen_a), (b, seen_b)) = (shown(Vec2::NEG_X), shown(Vec2::X));
            let (apart, seen) = ((b.x - a.x) * zoom, seen_b.x - seen_a.x);
            assert!((apart - seen).abs() < 2e-3 * seen, "{apart} vs {seen}");
            assert!(apart > 0.0, "right on the lens is right in the scene");
        }
    }

    #[test]
    fn the_crosshair_stays_on_the_target_as_the_eye_moves() {
        for eye in [
            Vec3::ZERO,
            Vec3::new(0.009, 0.0, 0.0),
            Vec3::new(-0.004, 0.007, 0.0),
        ] {
            let c = seen_from(eye + Vec3::Z * 0.15);
            // The point of the lens straight ahead of the eye, along the axis.
            let q = Vec2::new(eye.x, eye.y) / c.radius;
            let (point, seen) = sample_point(&c, q);
            assert!(seen.length() < 1e-5, "{seen}");
            let target = Vec3::new(0.0, 0.0, -200.0) - (eye + Vec3::Z * 0.15);
            assert!(point.distance(target) < 1e-2, "{point} vs {target}");
        }
    }

    #[test]
    fn the_centre_projects_to_the_aim_point_in_either_eye() {
        let projection = Mat4::perspective_rh(1.2, 1.0, 0.1, 1000.0);
        let lens = Lens {
            eyepiece: Vec3::new(-0.03, 0.0, -0.08),
            direction: Vec3::NEG_Z,
            focus_m: 300.0,
            radius_m: 0.013,
        };
        let aim_point = lens.eyepiece + lens.direction * lens.focus_m;
        for eye in [Vec3::new(-0.032, 0.0, 0.0), Vec3::new(0.032, 0.0, 0.0)] {
            let camera = EyeCamera {
                position: eye,
                offset_view_projection: projection,
            };
            let c = draw_of(&lens, &config()).constants(&camera, &camera);
            let ahead = Vec2::new(eye.x - lens.eyepiece.x, eye.y) / c.radius;
            let (p, _) = sample_point(&c, ahead);
            let clip: Vec4 = projection * p.extend(1.0);
            let expected: Vec4 = projection * (aim_point - eye).extend(1.0);
            assert!((clip.truncate() / clip.w - expected.truncate() / expected.w).length() < 1e-4);
        }
    }

    #[test]
    fn an_eye_off_the_axis_loses_the_picture() {
        let config = config();
        let sight = Ray::new(Vec3::ZERO, Vec3::NEG_Z).unwrap();
        let lens = Lens::new(&sight, 50.0, None, &config);
        let seen_at = |off: f32| {
            let eye = lens.eyepiece + Vec3::new(off, 0.0, 0.1);
            lens.view(eye, &config).picture
        };
        let between = (config.eye_box_clear_m + config.eye_box_dark_m) / 2.0;
        assert_eq!(seen_at(0.0), LensPicture::Whole);
        assert_eq!(seen_at(between), LensPicture::Shaded);
        assert_eq!(seen_at(config.eye_box_dark_m * 1.1), LensPicture::Dark);
    }

    #[test]
    fn the_constants_fill_whole_registers() {
        assert_eq!(size_of::<LensConstants>() % 16, 0);
        assert_eq!(size_of::<LensConstants>(), 224);
    }

    #[test]
    fn each_scopes_lens_covers_its_own_glass() {
        let sight = Ray::new(Vec3::ZERO, Vec3::NEG_Z).unwrap();
        let config = config();
        let glass = Eyepiece {
            back_m: 1.042,
            radius_m: 0.013,
        };
        let of = |eyepiece| {
            let lens = Lens::new(&sight, 50.0, eyepiece, &config);
            (lens.eyepiece.z, draw_of(&lens, &config).radius_m)
        };
        let covering = |radius_m| radius_m * config.glass_cover;
        assert_eq!(of(Some(glass)), (1.042, covering(0.013)));
        assert_eq!(
            of(None),
            (config.eyepiece_back_m, covering(config.lens_radius_m))
        );
        // With the eye a hand's breadth behind the rifle's eyepiece, it sights through it.
        let eye = Some(Vec3::new(0.0, 0.0, 1.042 + 0.08));
        let lens = Lens::new(&sight, 50.0, Some(glass), &config);
        assert_eq!(
            sighting_eye(&lens, [None, eye], config.max_eye_distance_m),
            Some(1)
        );
    }
}
