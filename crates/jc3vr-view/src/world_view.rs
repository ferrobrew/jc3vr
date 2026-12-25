//! Whose view the engine picks each frame's world for.
//!
//! The engine chooses the terrain, the vegetation, the models, the lights, the roads, the particles, and
//! the ground the sun's shadows cover once a frame, for one camera. That camera stands for both eyes, and
//! each hook that widens it to them asks [`cull_projection`] for the projection to give it. While an extra
//! view has taken the world ([`set`]), the answer is that view's instead, turned so that it holds in the
//! engine's own camera's space: whatever that camera's pose, what comes out is what the view sees.

use std::sync::atomic::{AtomicBool, Ordering};

use glam::{Mat4, Vec3};
use jc3gi::types::math::Matrix4;
use parking_lot::RwLock;

use crate::vr;

/// The camera of a view that has the world.
#[derive(Clone, Copy, Debug)]
pub struct WorldView {
    /// The camera's place in the world, looking along its negative Z.
    world: Mat4,
    /// Its standard-depth projection.
    projection: Mat4,
}

impl WorldView {
    pub fn new(world: Mat4, projection: Mat4) -> Self {
        Self { world, projection }
    }

    /// The camera's place in the world.
    pub fn world(&self) -> Mat4 {
        self.world
    }

    /// The world to view transform.
    pub fn view(&self) -> Matrix4 {
        Matrix4::from(self.world.as_dmat4().inverse().as_mat4())
    }

    /// The camera's axis that points away from what it looks at.
    pub fn back(&self) -> Vec3 {
        self.world.z_axis.truncate()
    }

    /// The camera's standard-depth projection.
    pub fn projection(&self) -> Matrix4 {
        Matrix4::from(self.projection)
    }

    /// The projection that shows a camera with the world to view transform `view` what this one sees.
    fn seen_from(&self, view: Mat4) -> Mat4 {
        // The two cameras are near each other and far from the world's origin.
        let from_view = view.as_dmat4().inverse();
        (self.projection.as_dmat4() * self.world.as_dmat4().inverse() * from_view).as_mat4()
    }
}

/// Give the world of the frames prepared from here on to `view`, or back to the eyes. Game thread.
pub fn set(view: Option<WorldView>) {
    if view.is_some() || TAKEN.load(Ordering::Acquire) {
        *VIEW.write() = view;
        if TAKEN.swap(view.is_some(), Ordering::AcqRel) != view.is_some() {
            tracing::info!(target: "views", taken = view.is_some(), "views: the world is picked for a view");
        }
    }
}

/// The view that has the world, if one has. Costs one load while the eyes have it.
#[inline]
pub fn current() -> Option<WorldView> {
    if !TAKEN.load(Ordering::Acquire) {
        return None;
    }
    *VIEW.read()
}

/// The standard-depth projection for the engine's camera with the world to view transform `view` to pick the
/// world by: the one that bounds both eyes, or the one that shows it what the view with the world sees.
/// `None` when no VR frame is rendering and no view has the world.
#[inline]
pub fn cull_projection(view: &Matrix4) -> Option<Matrix4> {
    match current() {
        Some(world) => Some(Matrix4::from(world.seen_from(Mat4::from(*view)))),
        None => vr::cull_projection_standard(),
    }
}

static TAKEN: AtomicBool = AtomicBool::new(false);
static VIEW: RwLock<Option<WorldView>> = RwLock::new(None);

#[cfg(test)]
mod tests {
    use glam::Quat;

    use super::*;

    /// A camera that looks the other way sees through the projection what the view sees.
    #[test]
    fn another_camera_sees_what_the_view_sees() {
        let place = |yaw: f32, offset: Vec3| {
            Mat4::from_rotation_translation(
                Quat::from_rotation_y(yaw),
                Vec3::new(7586.0, 1514.0, -4081.0) + offset,
            )
        };
        let projection = Mat4::perspective_rh(1.0, 1.5, 0.1, 10_000.0);
        let view = WorldView::new(place(2.8, Vec3::new(0.5, 1.0, -2.0)), projection);
        let eyes = place(0.1, Vec3::ZERO);
        let shown = view.seen_from(eyes.inverse()) * eyes.inverse();
        for offset in [Vec3::new(3.0, 1.0, -20.0), Vec3::new(-8.0, -2.0, -50.0)] {
            let point = view.world.transform_point3(offset);
            let expected = projection.project_point3(offset);
            assert!((shown.project_point3(point) - expected).truncate().length() < 1e-2);
        }
    }
}
