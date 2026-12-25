//! The mask of a fullscreen pass an extra view draws, for a pass the engine does not scale to the view's
//! corner ([`CornerMask`]).
//!
//! Such a pass covers whichever target it binds and finds its pixel in the scene by its place on that
//! whole target. The scissor rectangle keeps it to the view's share of the target without moving that
//! place, as it does for an eye's half ([`enter_per_eye_half_with`]). A pass that turns the place into a
//! position in the world also needs [`corner_view_projection`]. A draw whose viewport is not the whole of
//! its target is held to given pixels instead.
//!
//! [`enter_per_eye_half_with`]: crate::hooks::graphics_engine::reconstruction::enter_per_eye_half_with

use std::cell::Cell;

use glam::{Mat4, Vec4};
use windows::Win32::{Foundation::RECT, Graphics::Direct3D11::D3D11_VIEWPORT};

use crate::hooks::graphics_engine::reconstruction::{
    SavedScissor, current_viewport, scissor, with_immediate_context,
};

/// A part of what is drawn to.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Corner {
    /// So large a share of each target from its top left, where the viewport covers the target.
    Share([f32; 2]),
    /// These pixels of each target, whatever the viewport is.
    Pixels(RECT),
}

impl Corner {
    /// The `size` corner, from the top left.
    pub(crate) fn of_size([width, height]: [u32; 2]) -> Self {
        Self::Pixels(RECT {
            left: 0,
            top: 0,
            right: width as i32,
            bottom: height as i32,
        })
    }
}

/// Holds this thread's draws to a part of what they draw to, until dropped.
pub(crate) struct CornerMask {
    saved: Option<SavedScissor>,
}

impl CornerMask {
    /// Hold them to `corner`. `None` when the device is not up, with nothing changed.
    pub(crate) fn raise(corner: Corner) -> Option<Self> {
        let viewport = current_viewport()?;
        let saved = with_immediate_context(SavedScissor::read);
        if with_immediate_context(scissor::apply) != Some(true) {
            return None;
        }
        CORNER.set(Some(corner));
        clip(viewport, corner);
        Some(Self { saved })
    }
}

impl Drop for CornerMask {
    fn drop(&mut self) {
        CORNER.set(None);
        with_immediate_context(scissor::restore);
        if let Some(saved) = &self.saved {
            with_immediate_context(|d3d| saved.restore(d3d));
        }
    }
}

/// Whether a corner mask is up on this thread.
pub(super) fn raised() -> bool {
    CORNER.get().is_some()
}

/// Move the mask to the corner of the target just bound.
pub(super) fn follow() {
    if let (Some(corner), Some(viewport)) = (CORNER.get(), current_viewport()) {
        clip(viewport, corner);
    }
}

/// `view_projection` over a whole target whose `share` from the top left the view is drawn into, so that
/// its inverse turns a place on the target into the position the view shows there.
pub(crate) fn corner_view_projection(share: [f32; 2], view_projection: Mat4) -> Mat4 {
    let [x, y] = share;
    Mat4::from_cols(
        Vec4::X * x,
        Vec4::Y * y,
        Vec4::Z,
        Vec4::new(x - 1.0, 1.0 - y, 0.0, 1.0),
    ) * view_projection
}

fn clip(viewport: D3D11_VIEWPORT, corner: Corner) {
    let rect = match corner {
        Corner::Share([x, y]) => {
            let far = |origin: f32, side: f32, share: f32| (origin + (side * share).ceil()) as i32;
            RECT {
                left: viewport.TopLeftX as i32,
                top: viewport.TopLeftY as i32,
                right: far(viewport.TopLeftX, viewport.Width, x),
                bottom: far(viewport.TopLeftY, viewport.Height, y),
            }
        }
        Corner::Pixels(rect) => rect,
    };
    // SAFETY: a two-element slice is a valid scissor-rect array.
    with_immediate_context(|d3d| unsafe { d3d.RSSetScissorRects(Some(&[rect, rect])) });
}

thread_local! {
    static CORNER: Cell<Option<Corner>> = const { Cell::new(None) };
}

#[cfg(test)]
mod tests {
    use glam::Vec3;
    use test_case::test_case;

    use super::*;

    /// A point the view shows at a place of its picture is found at that place of the corner.
    #[test_case([0.0, 0.0]; "top left")]
    #[test_case([1.0, 1.0]; "bottom right")]
    #[test_case([0.25, 0.7]; "within")]
    fn a_place_on_the_target_turns_into_what_the_view_shows_there(place: [f32; 2]) {
        let share = [0.3, 0.6];
        let view_projection = Mat4::perspective_rh(0.5, 1.0, 100.0, 0.1)
            * Mat4::look_at_rh(Vec3::new(3.0, 2.0, 1.0), Vec3::ZERO, Vec3::Y);
        let to_ndc = |[u, v]: [f32; 2]| Vec3::new(u * 2.0 - 1.0, 1.0 - v * 2.0, 0.4);
        let shown = view_projection.inverse().project_point3(to_ndc(place));
        let on_target = [place[0] * share[0], place[1] * share[1]];
        let found = corner_view_projection(share, view_projection)
            .inverse()
            .project_point3(to_ndc(on_target));
        assert!(shown.distance(found) < 1e-3, "{shown} {found}");
    }
}
