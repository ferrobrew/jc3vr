//! The active camera's level-of-detail factor.
//!
//! The engine scales the distances at which static models, characters, and vegetation change level
//! by the active camera's [`Camera::m_FOVFactor`], which falls as the field of view widens. The mod
//! tells the game the camera's field of view is the headset's, far wider than the flat game's, but a
//! headset spreads its pixels about as densely as a monitor does, so an object covers as many of them
//! as it would there and needs the same detail. The factor is therefore raised to a narrower field of
//! view's.

use std::sync::atomic::{AtomicBool, Ordering};

use jc3gi::camera::camera::Camera;

use crate::{hooks::camera::config::CAMERA_CONFIG, tuning::VIEW};

/// Raise the active camera's level-of-detail factor to the tuned field of view's. `UpdateRender`
/// writes the factor last, so this runs after it.
pub(super) fn raise_fov_factor(camera: &mut Camera) {
    let enabled = CAMERA_CONFIG.query(|config| config.full_detail_distance);
    let engine = camera.m_FOVFactor;
    if enabled {
        let detail_fov = VIEW.get().camera.lod_fov_deg.to_radians();
        camera.m_FOVFactor = fov_factor(engine, camera.m_FOV, detail_fov);
    }
    if RAISED.swap(enabled, Ordering::Relaxed) != enabled {
        tracing::info!(
            enabled,
            fov_deg = camera.m_FOV.to_degrees(),
            engine_factor = engine,
            factor = camera.m_FOVFactor,
            "camera: the level-of-detail factor's scaling changed",
        );
    }
}

/// The factor `detail_fov` has, from the factor `fov` has. A view already narrower than `detail_fov`
/// keeps its own, larger factor.
fn fov_factor(factor: f32, fov: f32, detail_fov: f32) -> f32 {
    factor * ((fov * 0.5).tan() / (detail_fov * 0.5).tan()).max(1.0)
}

/// Whether the factor was raised on the last update, so that only a change is logged.
static RAISED: AtomicBool = AtomicBool::new(false);

#[cfg(test)]
mod tests {
    use super::*;

    /// The engine's factor for a field of view, with its reference field of view at `reference`.
    fn engine_factor(reference: f32, fov: f32) -> f32 {
        (reference * 0.5).tan() / (fov * 0.5).tan()
    }

    #[test]
    fn a_wide_view_takes_the_detail_views_factor() {
        let reference = 0.8;
        let (wide, detail) = (90f32.to_radians(), 50f32.to_radians());
        let raised = fov_factor(engine_factor(reference, wide), wide, detail);
        assert!((raised - engine_factor(reference, detail)).abs() < 1e-5);
    }

    #[test]
    fn a_narrower_view_keeps_its_own_factor() {
        let (narrow, detail) = (20f32.to_radians(), 50f32.to_radians());
        let factor = engine_factor(0.8, narrow);
        assert_eq!(fov_factor(factor, narrow, detail), factor);
    }
}
