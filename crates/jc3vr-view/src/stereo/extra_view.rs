//! The extra view this thread is drawing: a camera of the mod's own that the render crate walks the
//! engine's scene passes with, after the frame's eyes are finished.
//!
//! An extra view is a plain mono render into a corner of the eyes' targets, drawn with the shaders the
//! stereo modes have rewritten. Every hook that acts for an eye must therefore stand aside for it or
//! answer with the view's own camera. The state is per thread: the walk runs on the draw thread
//! while the game thread prepares the next frame, whose code must keep seeing the eyes.
//!
//! [`enter`] also pins this thread's [stereo layout](crate::stereo::layout) to no collapse, so each
//! gate on [`collapse_active`](crate::stereo::layout::collapse_active) follows without naming the
//! view. The rest ask [`drawing`] or [`current`].

use std::cell::Cell;

use glam::{Mat4, Vec3};
use jc3gi::camera::camera::Camera;

use crate::stereo::layout::{LayoutFlags, replace_dispatch_layout, restore_dispatch_layout};

/// The view a thread is drawing.
#[derive(Clone, Copy, Debug)]
pub struct ExtraView {
    /// The camera's world transform, looking along its negative Z.
    pub world: Mat4,
    /// The view's reverse-Z projection.
    pub projection: Mat4,
    pub near: f32,
    pub far: f32,
    /// The size of the corner the view is drawn into, pixels.
    pub size: [u32; 2],
    /// The size of the targets the corner is part of, pixels.
    pub target: [u32; 2],
    /// The engine camera the passes draw with in place of the render camera.
    camera: *const Camera,
}

impl ExtraView {
    /// The view `camera` draws into the `size` corner of targets of size `target`.
    pub fn new(camera: &Camera, size: [u32; 2], target: [u32; 2]) -> Self {
        Self {
            world: Mat4::from(camera.m_TransformF),
            projection: Mat4::from(camera.m_ProjectionF),
            near: camera.m_Near,
            far: camera.m_Far,
            size,
            target,
            camera,
        }
    }

    pub fn position(&self) -> Vec3 {
        self.world.w_axis.truncate()
    }

    /// The engine camera the passes draw with.
    pub fn camera(&self) -> *const Camera {
        self.camera
    }
}

/// Whether this thread is drawing an extra view.
#[inline]
pub fn drawing() -> bool {
    CURRENT.with(|current| current.get().is_some())
}

/// The extra view this thread is drawing, if any.
#[inline]
pub fn current() -> Option<ExtraView> {
    CURRENT.get()
}

/// Draw `view` on this thread until the returned guard drops.
///
/// # Safety
///
/// The camera `view` was made from must outlive the guard.
#[must_use = "the view ends when the guard is dropped"]
pub unsafe fn enter(view: ExtraView) -> ExtraViewScope {
    ExtraViewScope {
        view: CURRENT.replace(Some(view)),
        layout: replace_dispatch_layout(LayoutFlags::default()),
    }
}

/// Holds this thread on an extra view; see [`enter`].
pub struct ExtraViewScope {
    view: Option<ExtraView>,
    layout: Option<LayoutFlags>,
}

impl Drop for ExtraViewScope {
    fn drop(&mut self) {
        CURRENT.set(self.view);
        restore_dispatch_layout(self.layout);
    }
}

thread_local! {
    static CURRENT: Cell<Option<ExtraView>> = const { Cell::new(None) };
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view() -> ExtraView {
        ExtraView {
            world: Mat4::from_translation(Vec3::new(1.0, 2.0, 3.0)),
            projection: Mat4::IDENTITY,
            near: 0.1,
            far: 100.0,
            size: [64, 64],
            target: [128, 64],
            camera: std::ptr::null(),
        }
    }

    #[test]
    fn the_view_lasts_as_long_as_its_scope_and_stays_on_its_thread() {
        assert!(!drawing());
        // SAFETY: nothing dereferences the camera.
        let scope = unsafe { enter(view()) };
        assert!(drawing());
        assert_eq!(
            current().map(|view| view.position()),
            Some(Vec3::new(1.0, 2.0, 3.0))
        );
        assert!(!std::thread::spawn(drawing).join().unwrap());
        drop(scope);
        assert!(!drawing());
    }
}
