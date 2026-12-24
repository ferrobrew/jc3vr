//! The lens's geometry, all pure: where the eyepiece is, what each eye sees of it, which eye sights
//! through it, and the lens draw it hands the pass ([`jc3vr_view::controllers::lens_frame`]), which
//! holds the draw's constants.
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
//! the target. What an eye sees depends on its direction alone, so one picture serves both eyes. The
//! point the lens shows is taken at the sight line's focus distance (the aim point's distance),
//! projected into the source's image, so the image is correct at the target and the parallax between
//! the eyes vanishes there.
//!
//! All of the scope's light leaves through its exit pupil ([`ExitPupil`]), a small disc fixed in the
//! air behind the eyepiece, and a point of the lens is lit where the eye's line to it passes through
//! that disc. An eye at the disc sees the whole lens lit, and a black crescent comes in as it leaves
//! the axis. An eye farther back sees a lit spot smaller than the lens, which shrinks as the eye draws
//! back. At arm's length each eye has a spot of its own, on opposite sides of the lens when the scope
//! is held between them.

use glam::Vec3;
use jc3vr_body::controllers::aim::{ray::Ray, sights::table::Eyepiece};
use jc3vr_input::frame::{Hand, Pose};
use jc3vr_view::controllers::lens_frame::{ExitPupil, LensDraw, LensPicture, LensView};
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
    /// How close an eye must be to the eyepiece to see the zoomed view, about an arm's length. Farther
    /// away, the gun's own glass shows.
    pub(crate) show_distance_m: f32,
    /// How close an eye that sees some of the picture must be to the eyepiece to count as aiming
    /// through the scope, which fades the gun's ammunition counter. With the stock at the shoulder and
    /// the head up, the eye is about 0.17 m from a rifle's eyepiece.
    pub(crate) sighted_distance_m: f32,
    /// How far behind the glass the scope's light comes together, which is where the eye sees the whole
    /// picture most easily. A real scope's is about 0.09 m, but a headset keeps the eye about 0.17 m
    /// from the glass. The nearer it is to the eye's own distance, the more easily the picture fills the
    /// glass with the gun at the shoulder.
    ///
    /// The exit pupil's distance behind the eyepiece ([`ExitPupil::back_m`]).
    pub(crate) exit_pupil_back_m: f32,
    /// How wide the scope's light is where it comes together, as a radius, for an eye that draws back
    /// from the scope. It sets how large the lit spot at arm's length is. A real scope of this zoom has
    /// about 0.004 m.
    ///
    /// The exit pupil's radius ([`ExitPupil::radius_m`]).
    pub(crate) exit_pupil_radius_m: f32,
    /// How wide the light is taken to be for an eye at the scope. Larger keeps the picture through
    /// unsteady hands, and smaller makes the black crescent come in sooner, as in a real scope.
    ///
    /// The exit pupil's radius within [`sighted_distance_m`](Self::sighted_distance_m)
    /// ([`ExitPupil::near_radius_m`]).
    pub(crate) exit_pupil_near_radius_m: f32,
    /// How far from the eyepiece the eye must be for the light to be as narrow as it is. The light
    /// narrows from the distance at which the eye is at the scope up to here.
    pub(crate) exit_pupil_true_from_m: f32,
    /// Where the dark rim of the lens starts, as a fraction of its radius.
    pub vignette_start: f32,
    /// The nearest the scope focuses, from the muzzle. Nearer would make the view swing between the
    /// eyes. It must be farther than the picture is taken from ahead of the eyepiece.
    ///
    /// A closer aim point would make the other eye's image swing with the tiny parallax between the
    /// eyes.
    pub(crate) min_focus_m: f32,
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
    /// The distance along the sight line from its origin to the aim point, metres.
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
    /// The distance along the sight line from the eyepiece to the aim point, metres.
    pub focus_m: f32,
    /// The lens's radius: that of the glass the scope's housing leaves visible.
    pub radius_m: f32,
}

impl Lens {
    /// The lens of the scope on `sight`, focused `focus_m` along it, over the glass of its `eyepiece`,
    /// or as the tuning has it for a gun whose eyepiece is not known.
    pub fn new(sight: &Ray, focus_m: f32, eyepiece: Option<Eyepiece>, config: &LensTuning) -> Lens {
        let eyepiece = eyepiece.unwrap_or(Eyepiece {
            back_m: config.eyepiece_back_m,
            radius_m: config.lens_radius_m,
        });
        Lens {
            eyepiece: sight.at(-eyepiece.back_m),
            radius_m: eyepiece.radius_m,
            direction: sight.direction,
            // The sight line starts over the muzzle, and the shader measures from the eyepiece.
            focus_m: focus_m.max(config.min_focus_m) + eyepiece.back_m,
        }
    }

    /// What an eye at `eye` sees of the lens, or `None` where the lens is not drawn for it: before the
    /// eyepiece, or farther from it than the lens shows.
    pub(crate) fn view(&self, eye: Vec3, config: &LensTuning) -> Option<LensView> {
        let from_lens = eye - self.eyepiece;
        let behind_m = -from_lens.dot(self.direction);
        let off_axis_m = from_lens.reject_from_normalized(self.direction).length();
        // Where the eye's lines to the lens cross the exit pupil's plane: a disc of radius `spread`
        // whose centre is `aside` off the axis.
        let share = pupil(config).share(behind_m);
        let aside = off_axis_m * share;
        let spread = self.drawn_radius_m(config) * (1.0 - share).abs();
        let light = pupil(config).radius(behind_m);
        let view = LensView {
            behind_m,
            off_axis_m,
            picture: if aside + spread <= light {
                LensPicture::Whole
            } else if aside - spread < light {
                LensPicture::Part
            } else {
                LensPicture::Dark
            },
        };
        (behind_m > 0.0 && view.distance_m() <= config.show_distance_m).then_some(view)
    }

    /// How far off the sight line the picture reaches for an eye that sees `view`, as a tangent, or
    /// `None` for one that sees none of it.
    ///
    /// The light the eye sees runs along a line through the lens, the exit pupil, and the eye, so it is
    /// no steeper than the steepest line between any two of the three. Each pair gives a bound, and the
    /// least of the three is taken. The lens and the eye give it for an eye near the exit pupil, the
    /// exit pupil and the eye from farther back, where the lit spot is smaller than the lens, and the
    /// lens and the exit pupil for an eye close to the lens.
    pub(crate) fn reach(&self, view: &LensView, config: &LensTuning) -> Option<f32> {
        let steepest = |aside: f32, along: f32| aside / along.abs().max(f32::EPSILON);
        let (lens, pupil) = (self.drawn_radius_m(config), pupil(config));
        let light = pupil.radius(view.behind_m);
        let seen = steepest(view.off_axis_m + lens, view.behind_m)
            .min(steepest(
                view.off_axis_m + light,
                view.behind_m - pupil.back_m,
            ))
            .min(steepest(lens + light, pupil.back_m));
        view.lit().then_some(seen / config.zoom.max(1.0))
    }

    /// The radius the lens is drawn at, a little more than the glass's.
    fn drawn_radius_m(&self, config: &LensTuning) -> f32 {
        self.radius_m * config.glass_cover
    }
}

/// How far the nearest eye is from the eyepiece, among the eyes whose positions are known.
pub(crate) fn nearest_eye_m(eyepiece: Vec3, eyes: [Option<Vec3>; 2]) -> Option<f32> {
    eyes.iter()
        .flatten()
        .map(|eye| eye.distance(eyepiece))
        .min_by(f32::total_cmp)
}

/// The eye that sights through the lens, of what each eye sees: the nearest one that sees some of the
/// picture, when it is as close to the eyepiece as an eye at a shouldered gun is. An eye that sees the
/// lens lit from arm's length does not sight through it.
pub(crate) fn sighting_eye(views: &[Option<LensView>; 2], config: &LensTuning) -> Option<usize> {
    views
        .iter()
        .enumerate()
        .filter_map(|(eye, view)| Some((eye, (*view)?)))
        .filter(|(_, view)| view.lit() && view.distance_m() <= config.sighted_distance_m)
        .min_by(|(_, a), (_, b)| a.distance_m().total_cmp(&b.distance_m()))
        .map(|(eye, _)| eye)
}

/// The lens's draw: its geometry with the tuning's look.
pub(crate) fn draw_of(lens: &Lens, config: &LensTuning) -> LensDraw {
    LensDraw {
        eyepiece: lens.eyepiece,
        direction: lens.direction,
        focus_m: lens.focus_m,
        radius_m: lens.drawn_radius_m(config),
        zoom: config.zoom,
        vignette_start: config.vignette_start,
        pupil: pupil(config),
    }
}

/// The scope's exit pupil.
fn pupil(config: &LensTuning) -> ExitPupil {
    ExitPupil {
        back_m: config.exit_pupil_back_m,
        radius_m: config.exit_pupil_radius_m,
        near_radius_m: config.exit_pupil_near_radius_m,
        near_m: config.sighted_distance_m,
        far_m: config.exit_pupil_true_from_m,
    }
}

#[cfg(test)]
mod tests {
    use glam::{Mat4, Quat, Vec2, Vec4};
    use jc3vr_body::controllers::aim::sights::table;
    use jc3vr_view::controllers::lens_frame::{EyeCamera, LensConstants};

    use super::*;
    use crate::controllers::weapons::{
        handling_tuning::HANDLING,
        scope::shader_model::{eyes_about, lit, over_the_lens, sample_point},
    };

    /// A rifle's lens at the origin, along -Z.
    fn rifle() -> Lens {
        Lens {
            eyepiece: Vec3::ZERO,
            direction: Vec3::NEG_Z,
            focus_m: 200.0,
            radius_m: 0.013,
        }
    }

    /// The constants for [`rifle`]'s lens, seen by an eye at `eye`.
    fn seen_from(eye: Vec3) -> LensConstants {
        let camera = EyeCamera {
            position: eye,
            offset_view_projection: Mat4::IDENTITY,
        };
        draw_of(&rifle(), &config()).constants(&camera, &camera)
    }

    /// The shipped tuning, with the exit pupil and the distances the tests are written for.
    fn config() -> LensTuning {
        LensTuning {
            show_distance_m: 0.9,
            sighted_distance_m: 0.25,
            exit_pupil_back_m: 0.12,
            // One size at every distance, which the geometry is worked out for.
            exit_pupil_radius_m: 0.007,
            exit_pupil_near_radius_m: 0.007,
            ..HANDLING.get().scope.lens
        }
    }

    /// [`config`] with a lens that shows at any distance.
    fn reaching_far() -> LensTuning {
        LensTuning {
            show_distance_m: f32::INFINITY,
            ..config()
        }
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

    /// The scope focuses on the aim point, which is measured from the muzzle, though the lens is far
    /// behind it.
    #[test]
    fn the_lens_focuses_on_the_aim_point() {
        let sight = Ray::new(Vec3::new(0.0, 1.0, 2.0), Vec3::new(0.2, 0.1, -1.0)).unwrap();
        let glass = Eyepiece {
            back_m: 1.042,
            radius_m: 0.013,
        };
        for (aimed_at, focus) in [(50.0, 50.0), (3.0, 3.0), (0.1, config().min_focus_m)] {
            let lens = Lens::new(&sight, aimed_at, Some(glass), &config());
            let at = lens.eyepiece + lens.direction * lens.focus_m;
            assert!(at.distance(sight.at(focus)) < 1e-4, "{at} at {aimed_at}");
        }
    }

    /// The lit points of the lens for an eye at `eye`: their share of it, and their middle.
    fn spot(eye: Vec3) -> (f32, Vec2) {
        let c = seen_from(eye);
        let points: Vec<Vec2> = over_the_lens().filter(|&q| lit(&c, q)).collect();
        let count = points.len() as f32;
        (
            count / over_the_lens().count() as f32,
            points.iter().sum::<Vec2>() / count.max(1.0),
        )
    }

    /// How far to the side of the axis an eye `behind_m` behind the lens still sees some light.
    fn dark_from(behind_m: f32) -> f32 {
        (0..)
            .map(|step| step as f32 * 5e-4)
            .find(|&aside| spot(Vec3::new(aside, 0.0, behind_m)).0 == 0.0)
            .unwrap()
    }

    #[test]
    fn a_shouldered_scope_is_lit_from_edge_to_edge() {
        assert_eq!(spot(Vec3::new(0.0, 0.0, 0.17)).0, 1.0);
        let view = rifle().view(Vec3::new(0.0, 0.0, 0.17), &config()).unwrap();
        assert_eq!(view.picture, LensPicture::Whole);
    }

    /// Every scope of the game's, as the mod ships, shows an eye at a shouldered rifle its whole glass while
    /// the hands stray by a little, and some of it while they stray by more. At arm's length the spot each
    /// eye sees is a small one.
    #[test]
    fn every_scope_is_whole_to_a_shouldered_eye() {
        let config = HANDLING.get().scope.lens;
        let sight = Ray::new(Vec3::ZERO, Vec3::NEG_Z).unwrap();
        let scopes: Vec<_> = table::entries()
            .iter()
            .filter_map(|entry| Some((&entry.weapon, entry.eyepiece?)))
            .collect();
        assert!(!scopes.is_empty());
        for (weapon, eyepiece) in scopes {
            let lens = Lens::new(&sight, 50.0, Some(eyepiece), &config);
            for step in 0..=10 {
                let behind_m = 0.15 + 0.005 * step as f32;
                let eye = lens.eyepiece - lens.direction * behind_m;
                let picture = |aside_m: f32| {
                    let eye = eye + Vec3::X * aside_m;
                    lens.view(eye, &config).unwrap().picture
                };
                let at = format!("{weapon} from {behind_m} m");
                assert_eq!(picture(0.0), LensPicture::Whole, "{at}");
                assert_eq!(picture(0.008), LensPicture::Whole, "{at}");
                assert_ne!(picture(0.016), LensPicture::Dark, "{at}");
                assert_eq!(picture(0.04), LensPicture::Dark, "{at}");
            }
            for aside_m in [-0.032, 0.032] {
                let eye = lens.eyepiece - lens.direction * 0.6 + Vec3::X * aside_m;
                let view = lens.view(eye, &config).unwrap();
                assert_eq!(view.picture, LensPicture::Part, "{weapon} at arm's length");
            }
        }
    }

    /// Held at arm's length between the eyes, the scope shows each of them a lit spot of its own, on
    /// opposite sides of the lens, and neither the whole of it.
    #[test]
    fn both_eyes_see_a_spot_of_light_at_arms_length() {
        let [left, right] = [-0.032, 0.032].map(|x| spot(Vec3::new(x, 0.0, 0.6)));
        for (share, _) in [left, right] {
            assert!((0.05..0.5).contains(&share), "{share}");
        }
        // The spot is on the side of the lens away from the eye.
        assert!(left.1.x > 0.3 && right.1.x < -0.3, "{left:?} {right:?}");
        assert!((left.1.x + right.1.x).abs() < 1e-3);
        assert!(left.1.y.abs() < 1e-3);
    }

    #[test]
    fn an_eye_far_aside_sees_only_black_and_farther_aside_from_farther_back() {
        let sides = [0.17, 0.3, 0.6, 0.9].map(dark_from);
        assert!(
            sides.is_sorted_by(|a, b| a + 0.01 < *b),
            "each is farther aside than the last: {sides:?}"
        );
        for (behind_m, aside) in [0.17, 0.3, 0.6, 0.9].into_iter().zip(sides) {
            let picture = |x| {
                rifle()
                    .view(Vec3::new(x, 0.0, behind_m), &reaching_far())
                    .unwrap()
                    .picture
            };
            assert_eq!(picture(aside + 1e-3), LensPicture::Dark);
            assert_eq!(picture(aside - 2e-3), LensPicture::Part);
        }
    }

    #[test]
    fn the_spot_of_light_shrinks_as_the_eye_draws_back() {
        let shares = [0.17, 0.25, 0.4, 0.6, 0.9].map(|z| spot(Vec3::new(0.0, 0.0, z)).0);
        assert!(shares.is_sorted_by(|a, b| a > b), "{shares:?}");
        assert!(shares[4] > 0.0);
    }

    /// Every direction the lens shows an eye lit lies within the picture's reach, no eye that sees a
    /// lit point goes without one, and the reach is not much wider than what is seen, unless that is
    /// the merest sliver.
    #[test]
    fn the_reach_covers_every_lit_point_of_the_lens() {
        let config = reaching_far();
        let lens = rifle();
        for eye in eyes_about() {
            let c = seen_from(eye);
            let sliver = spot(eye).0 < 0.01;
            let farthest = over_the_lens()
                .filter(|&q| lit(&c, q))
                .map(|q| sample_point(&c, q).1.length() / c.zoom)
                .reduce(f32::max);
            let view = lens.view(eye, &config).unwrap();
            let reach = lens.reach(&view, &config);
            match (farthest, reach) {
                (Some(farthest), Some(reach)) => {
                    assert!(
                        farthest <= reach * (1.0 + 1e-4),
                        "{eye}: {farthest} {reach}"
                    );
                    assert!(
                        sliver || reach < farthest * 1.3,
                        "{eye}: {farthest} {reach}"
                    );
                }
                (Some(_), None) => panic!("{eye}: a lit point without a reach"),
                // The points tried can miss a sliver of light.
                (None, _) => assert_ne!(view.picture, LensPicture::Whole, "{eye}"),
            }
        }
    }

    /// One picture covers what both eyes see at once, wherever the head is.
    #[test]
    fn one_reach_covers_both_eyes() {
        let config = reaching_far();
        let lens = rifle();
        for head in eyes_about() {
            let eyes = [-0.032, 0.032].map(|x| head + Vec3::X * x);
            let reach = eyes
                .iter()
                .filter_map(|&eye| lens.reach(&lens.view(eye, &config)?, &config))
                .reduce(f32::max);
            for eye in eyes {
                let c = seen_from(eye);
                for q in over_the_lens().filter(|&q| lit(&c, q)) {
                    let seen = sample_point(&c, q).1.length() / c.zoom;
                    assert!(seen <= reach.unwrap() * (1.0 + 1e-4), "{eye} at {q}");
                }
            }
        }
    }

    #[test]
    fn what_an_eye_sees_is_what_the_shader_lights() {
        for eye in eyes_about() {
            let (share, _) = spot(eye);
            let view = rifle().view(eye, &reaching_far()).unwrap();
            match view.picture {
                LensPicture::Whole => assert_eq!(share, 1.0, "{eye}"),
                LensPicture::Part => assert!(share < 1.0, "{eye}"),
                LensPicture::Dark => assert_eq!(share, 0.0, "{eye}"),
            }
        }
    }

    #[test]
    fn the_lens_shows_to_an_eye_behind_it_within_reach() {
        let config = config();
        let seen = |eye: Vec3| rifle().view(eye, &config).is_some();
        assert!(seen(Vec3::new(0.0, 0.0, 0.17)));
        // At arm's length, to the side, the glass is black, but it is still the lens.
        assert!(seen(Vec3::new(0.3, 0.0, 0.6)));
        assert!(!seen(Vec3::new(0.0, 0.0, config.show_distance_m + 0.01)));
        assert!(!seen(Vec3::new(0.0, 0.0, -0.1)), "before the eyepiece");
        assert!(!seen(Vec3::new(0.1, 0.0, 0.0)), "beside it");
    }

    #[test]
    fn the_sighting_eye_is_the_nearest_one_the_scope_is_lit_for() {
        let lens = Lens {
            eyepiece: Vec3::new(0.03, 0.0, 0.0),
            ..rifle()
        };
        let sighting = |eyes: [Option<Vec3>; 2]| {
            let views = eyes.map(|eye| lens.view(eye?, &config()));
            sighting_eye(&views, &config())
        };
        let apart = |z: f32| [-0.032, 0.032].map(|x| Some(Vec3::new(x, 0.0, z)));
        assert_eq!(sighting(apart(0.17)), Some(1));
        assert_eq!(sighting([None, apart(0.17)[1]]), Some(1));
        // At arm's length the right eye sees the picture, but does not sight through the scope.
        assert!(lens.view(apart(0.6)[1].unwrap(), &config()).unwrap().lit());
        assert_eq!(sighting(apart(0.6)), None);
        // Close, but too far aside to see anything through it.
        assert_eq!(sighting([Some(Vec3::new(-0.03, 0.0, 0.17)), None]), None);
        // Before the lens.
        assert_eq!(sighting(apart(-0.1)), None);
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
        let lens = Lens::new(&sight, 50.0, Some(glass), &config);
        let view = lens.view(Vec3::new(0.0, 0.0, 1.042 + 0.12), &config);
        assert_eq!(sighting_eye(&[None, view], &config), Some(1));
    }
}
