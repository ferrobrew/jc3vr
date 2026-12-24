//! The lens pixel shader's arithmetic (`shaders/scope_lens_ps.hlsl` in the render crate), for the tests
//! of the lens's geometry and of its picture: where a point of the lens looks, and whether it is lit.

use glam::{Vec2, Vec3};
use jc3vr_view::controllers::lens_frame::LensConstants;

/// Where the shader looks for what an eye sees at `q` (the lens's unit disc, +x right and +y up): the
/// scene point relative to the source's camera, and the tangents off the sight line the eye sees that
/// point of the lens at, where the crosshair is at zero.
pub(super) fn sample_point(c: &LensConstants, q: Vec2) -> (Vec3, Vec2) {
    let [right, up, direction] = [c.right, c.up, c.direction].map(Vec3::from_array);
    let from_eye = Vec3::from_array(c.eyepiece_from_eye) + (right * q.x + up * q.y) * c.radius;
    let seen = Vec2::new(from_eye.dot(right), from_eye.dot(up)) / from_eye.dot(direction);
    let along = (direction + (right * seen.x + up * seen.y) / c.zoom).normalize();
    (
        Vec3::from_array(c.eyepiece_from_source) + along * c.focus,
        seen,
    )
}

/// Whether the shader lights the point `q` of the lens for the constants' eye.
pub(super) fn lit(c: &LensConstants, q: Vec2) -> bool {
    let [right, up, from_eye] = [c.right, c.up, c.eyepiece_from_eye].map(Vec3::from_array);
    let eye = -Vec2::new(from_eye.dot(right), from_eye.dot(up));
    let crossing = eye * c.pupil_share + q * c.radius * (1.0 - c.pupil_share);
    crossing.length() < c.pupil_radius
}

/// Points all over the lens's unit disc, its edge included, at an even spacing.
pub(super) fn over_the_lens() -> impl Iterator<Item = Vec2> {
    const RINGS: i32 = 40;
    (0..=RINGS).flat_map(|ring| {
        let steps = (6 * ring).max(1);
        (0..steps).map(move |step| {
            let angle = step as f32 * std::f32::consts::TAU / steps as f32;
            Vec2::from_angle(angle) * (ring as f32 / RINGS as f32)
        })
    })
}

/// Eyes all about a lens at the origin that looks along -Z: from close to it to past arm's length, on
/// the axis and off it on every side.
pub(super) fn eyes_about() -> impl Iterator<Item = Vec3> {
    [
        0.01, 0.03, 0.06, 0.1, 0.119, 0.121, 0.17, 0.25, 0.4, 0.6, 0.9,
    ]
    .into_iter()
    .flat_map(|z| {
        [
            0.0, 0.002, 0.005, 0.01, 0.015, 0.02, 0.032, 0.05, 0.064, 0.1, 0.2,
        ]
        .into_iter()
        .flat_map(move |aside| {
            [0.0_f32, 1.1, 2.9, 4.6]
                .into_iter()
                .map(move |angle| (Vec2::from_angle(angle) * aside).extend(z))
        })
    })
}
