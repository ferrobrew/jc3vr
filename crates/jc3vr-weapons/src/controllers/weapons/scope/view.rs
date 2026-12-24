//! The scope's picture as an [extra view](jc3vr_view::views) of the world: a camera ahead of the gun,
//! looking along the sight line through as much of a field as the eye at the eyepiece sees, without the
//! player's own body and gun in it.
//!
//! The lens's plan of the frame before says whether a picture is wanted and gives the culling its
//! field; the plan of the frame being drawn then places the camera, so the picture follows the hand
//! without a lag ([`jc3vr_view::views::ViewClient::refine`]). While there is no view, the lens
//! shows an enlarged piece of an eye's image instead.

use glam::{Mat3, Quat};
use jc3vr_view::{
    controllers::lens_frame::{self, LensFrame, lens_basis},
    views::{Exclude, Pose, ViewClient, ViewQuality, ViewRequest},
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
    frame.sighting?;
    let (lens, reach) = frame.lens.zip(frame.reach)?;
    let (right, up) = lens_basis(lens.direction);
    Some(ViewRequest {
        pose: Pose {
            position: lens.eyepiece + lens.direction * tuning.objective_forward_m,
            orientation: Quat::from_mat3(&Mat3::from_cols(right, up, -lens.direction)),
        },
        fov_y: 2.0 * reach.atan(),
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
    })
}

/// An eye is at the picture, a hand's length away, so it goes before a screen in the scene.
const PRIORITY: i32 = 10;

#[cfg(test)]
mod tests {
    use glam::Vec3;
    use jc3vr_view::controllers::lens_frame::LensDraw;

    use super::*;
    use crate::controllers::weapons::scope::lens::{Lens, draw_of};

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
            armed: true,
            sighting: Some(1),
            hand: None,
            lens: Some(lens),
            reach: Some(0.05),
        };
        let view = request(&frame, &tuning).unwrap();
        let ahead = view.pose.orientation * Vec3::NEG_Z;
        assert!(ahead.distance(lens.direction) < 1e-5);
        assert!((view.pose.orientation * Vec3::Y).y > 0.0, "it is upright");
        let along = view.pose.position - lens.eyepiece;
        assert!(along.distance(lens.direction * tuning.objective_forward_m) < 1e-5);
        assert!(((view.fov_y * 0.5).tan() - 0.05).abs() < 1e-6);
        assert!(view.exclude.player);
    }

    #[test]
    fn nothing_is_drawn_for_a_scope_no_eye_sees_through() {
        let tuning = HANDLING.get().scope.lens;
        let at_eye = LensFrame {
            armed: true,
            sighting: Some(0),
            hand: None,
            lens: Some(lens()),
            reach: Some(0.05),
        };
        assert!(request(&at_eye, &tuning).is_some());
        let away = LensFrame {
            sighting: None,
            ..at_eye
        };
        assert!(request(&away, &tuning).is_none());
        let dark = LensFrame {
            reach: None,
            ..at_eye
        };
        assert!(request(&dark, &tuning).is_none());
    }
}
