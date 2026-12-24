//! The scope's picture as an [extra view](jc3vr_view::views) of the world: a camera ahead of the gun,
//! looking along the sight line through as much of a field as the eyes see lit in the lens, without the
//! player's own body and gun in it. One picture serves both eyes, and none is drawn while both see only
//! black.
//!
//! The lens's plan of the frame before says whether a picture is wanted and gives the culling its
//! field; the plan of the frame being drawn then places the camera, so the picture follows the hand
//! without a lag ([`jc3vr_view::views::ViewClient::refine`]). While there is no view, the lens
//! shows an enlarged piece of an eye's image instead.
//!
//! The lens's reach is an angle at the eyepiece, and the camera stands ahead of it, so what the lens
//! shows of a near target spreads over a wider angle there ([`half_field`]).

use glam::{Mat3, Quat, Vec2};
use jc3vr_view::{
    controllers::lens_frame::{self, LensDraw, LensFrame, lens_basis},
    views::{Exclude, Pose, ViewClient, ViewExposure, ViewQuality, ViewRequest},
};

use crate::controllers::weapons::{handling_tuning::HANDLING, scope::lens::LensTuning};

/// The scope's picture. Registered once at startup.
pub const CLIENT: ViewClient = ViewClient {
    id: lens_frame::VIEW,
    name: "scope",
    request: wanted,
    refine: |_| wanted(),
};

fn wanted() -> Option<ViewRequest> {
    request(&lens_frame::frame(), &HANDLING.get().scope.lens)
}

fn request(frame: &LensFrame, tuning: &LensTuning) -> Option<ViewRequest> {
    let (lens, reach) = frame.lens.zip(frame.reach)?;
    let (right, up) = lens_basis(lens.direction);
    Some(ViewRequest {
        pose: Pose {
            position: lens.eyepiece + lens.direction * tuning.objective_forward_m,
            orientation: Quat::from_mat3(&Mat3::from_cols(right, up, -lens.direction)),
        },
        fov_y: 2.0 * half_field(&lens, reach, tuning.objective_forward_m),
        size: [tuning.picture_px; 2],
        near: None,
        exclude: Exclude {
            player: true,
            model: None,
        },
        zoom: lens.zoom,
        margin: tuning.picture_margin,
        rate: 1,
        priority: PRIORITY,
        quality: ViewQuality::FULL,
        exposure: ViewExposure::Eyes,
        world: None,
    })
}

/// How far off the sight line a camera `forward_m` ahead of the eyepiece sees what the lens shows
/// `reach` off it, as a tangent, at the distance it focuses on. Radians.
fn half_field(lens: &LensDraw, reach: f32, forward_m: f32) -> f32 {
    // Along the sight line and off it, from the eyepiece, where the shader takes the point.
    let farthest = Vec2::from_angle(reach.atan()) * lens.focus_m;
    farthest.y.atan2(farthest.x - forward_m)
}

/// The picture is in the player's hands, at most an arm's length away, so it goes before a screen in the
/// scene.
const PRIORITY: i32 = 10;

#[cfg(test)]
mod tests {
    use glam::{Mat4, Vec3};
    use jc3vr_body::controllers::aim::{ray::Ray, sights::table::Eyepiece};
    use jc3vr_view::{
        controllers::lens_frame::EyeCamera,
        views::ViewCamera,
        vr::projection::{Fov, OffAxisProjection},
    };

    use super::*;
    use crate::controllers::weapons::scope::{
        lens::{Lens, draw_of},
        shader_model::{eyes_about, lit, over_the_lens, sample_point},
    };

    fn lens() -> LensDraw {
        let config = HANDLING.get().scope.lens;
        draw_of(
            &Lens {
                eyepiece: Vec3::new(1.0, 2.0, 3.0),
                direction: Vec3::new(1.0, 0.2, -0.5).normalize(),
                focus_m: 100.0,
                radius_m: 0.013,
            },
            &config,
        )
    }

    #[test]
    fn the_view_looks_along_the_sight_line_from_ahead_of_the_eyepiece() {
        let tuning = HANDLING.get().scope.lens;
        let lens = lens();
        let frame = LensFrame {
            lens: Some(lens),
            reach: Some(0.05),
            ..LensFrame::default()
        };
        let view = request(&frame, &tuning).unwrap();
        let ahead = view.pose.orientation * Vec3::NEG_Z;
        assert!(ahead.distance(lens.direction) < 1e-5);
        assert!((view.pose.orientation * Vec3::Y).y > 0.0, "it is upright");
        let along = view.pose.position - lens.eyepiece;
        assert!(along.distance(lens.direction * tuning.objective_forward_m) < 1e-5);
        // A target a hundred metres away is hardly nearer the camera than the eyepiece.
        let tangent = (view.fov_y * 0.5).tan();
        assert!((0.05..0.0503).contains(&tangent), "{tangent}");
        assert!(view.exclude.player);
    }

    /// Every point the lens shows either eye lit, where the shader looks for it, is on the picture as
    /// the view's own camera draws it, without the margin's help and down to the nearest focus.
    #[test]
    fn the_picture_holds_every_lit_point_at_every_focus() {
        let tuning = LensTuning {
            show_distance_m: f32::INFINITY,
            ..HANDLING.get().scope.lens
        };
        let sight = Ray::new(Vec3::ZERO, Vec3::NEG_Z).unwrap();
        // The eyepiece at the sight line's origin is the nearest it can be to the target.
        let glass = Eyepiece {
            back_m: 0.0,
            radius_m: 0.013,
        };
        for aimed_at in [0.0, 1.5, 3.0, 20.0, 500.0] {
            let lens = Lens::new(&sight, aimed_at, Some(glass), &tuning);
            let draw = draw_of(&lens, &tuning);
            for head in eyes_about().step_by(5) {
                let eyes = [-0.032, 0.032].map(|x| head + Vec3::X * x);
                let reach = eyes
                    .iter()
                    .filter_map(|&eye| lens.reach(&lens.view(eye, &tuning)?, &tuning))
                    .reduce(f32::max);
                let frame = LensFrame {
                    lens: Some(draw),
                    reach,
                    ..LensFrame::default()
                };
                let picture = request(&frame, &tuning).map(|request| camera(&request));
                for eye in eyes {
                    let eye_camera = EyeCamera {
                        position: eye,
                        offset_view_projection: Mat4::IDENTITY,
                    };
                    let source = picture.unwrap_or(eye_camera);
                    let c = draw.constants(&eye_camera, &source);
                    for q in over_the_lens().filter(|&q| lit(&c, q)) {
                        assert!(picture.is_some(), "a lit point without a picture");
                        let (point, _) = sample_point(&c, q);
                        let clip = source.offset_view_projection * point.extend(1.0);
                        let at = clip.truncate().truncate() / clip.w;
                        assert!(
                            clip.w > 0.0 && at.length() <= 1.0 + 1e-3,
                            "{at} for {eye} at {q}, aimed at {aimed_at} m"
                        );
                    }
                }
            }
        }
    }

    /// The camera the view is drawn with, without its margin.
    fn camera(request: &ViewRequest) -> EyeCamera {
        let half = request.fov_y * 0.5;
        let fov = Fov {
            left: -half,
            right: half,
            up: half,
            down: -half,
        };
        let camera = ViewCamera {
            pose: request.pose,
            projection: Mat4::from(OffAxisProjection::new(fov, 0.1, 10_000.0).reverse_z),
        };
        EyeCamera {
            position: camera.pose.position,
            offset_view_projection: camera.offset_view_projection(),
        }
    }

    #[test]
    fn nothing_is_drawn_for_a_scope_no_eye_sees_through() {
        let tuning = HANDLING.get().scope.lens;
        // An eye that sees some of the picture wants it, whether or not it is at the scope.
        let lit = LensFrame {
            lens: Some(lens()),
            reach: Some(0.05),
            ..LensFrame::default()
        };
        assert!(request(&lit, &tuning).is_some());
        let dark = LensFrame { reach: None, ..lit };
        assert!(request(&dark, &tuning).is_none());
        assert!(request(&LensFrame::default(), &tuning).is_none());
    }
}
