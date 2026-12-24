//! The mask of a fullscreen pass an extra view draws, for a pass the engine does not scale to the view's
//! corner ([`CornerMask`]).
//!
//! Such a pass covers whichever target it binds and finds its pixel in the scene by its place on that
//! whole target. The scissor rectangle keeps it to the view's share of the target without moving that
//! place, as it does for an eye's half ([`enter_per_eye_half_with`]). A dispatch is cut to the
//! thread groups that reach the corner. A pass that turns the place into a position in the world also needs
//! [`corner_view_projection`].
//!
//! [`enter_per_eye_half_with`]: crate::hooks::graphics_engine::reconstruction::enter_per_eye_half_with

use std::cell::Cell;

use glam::{Mat4, Vec4};
use windows::Win32::{Foundation::RECT, Graphics::Direct3D11::D3D11_VIEWPORT};

use crate::hooks::graphics_engine::reconstruction::{
    SavedScissor, current_viewport, scissor, with_immediate_context,
};

/// Holds this thread's draws and dispatches to a corner of what they draw to, until dropped.
pub(crate) struct CornerMask {
    saved: Option<SavedScissor>,
}

impl CornerMask {
    /// Hold them to the `share` of the target from its top left. `None` when the device is not up, with
    /// nothing changed.
    pub(crate) fn raise(share: [f32; 2]) -> Option<Self> {
        let viewport = current_viewport()?;
        let saved = with_immediate_context(SavedScissor::read);
        if with_immediate_context(scissor::apply) != Some(true) {
            return None;
        }
        SHARE.set(Some(share));
        clip(viewport, share);
        Some(Self { saved })
    }
}

impl Drop for CornerMask {
    fn drop(&mut self) {
        SHARE.set(None);
        with_immediate_context(scissor::restore);
        if let Some(saved) = &self.saved {
            with_immediate_context(|d3d| saved.restore(d3d));
        }
    }
}

/// Whether a corner mask is up on this thread.
pub(super) fn raised() -> bool {
    SHARE.get().is_some()
}

/// Move the mask to the corner of the target just bound.
pub(super) fn follow() {
    if let (Some(share), Some(viewport)) = (SHARE.get(), current_viewport()) {
        clip(viewport, share);
    }
}

/// The thread groups to dispatch of `groups` that cover a whole target from its top left.
pub(crate) fn dispatch_groups(groups: [u32; 2]) -> [u32; 2] {
    SHARE.get().map_or(groups, |share| within(groups, share))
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

/// How far past the corner the mask reaches, pixels. The pass that reads the result blends a pixel with
/// those around it.
const BORDER: f32 = 2.0;

fn clip(viewport: D3D11_VIEWPORT, share: [f32; 2]) {
    let far = |origin: f32, side: f32, share: f32| {
        (origin + ((side * share).ceil() + BORDER).min(side)) as i32
    };
    let rect = RECT {
        left: viewport.TopLeftX as i32,
        top: viewport.TopLeftY as i32,
        right: far(viewport.TopLeftX, viewport.Width, share[0]),
        bottom: far(viewport.TopLeftY, viewport.Height, share[1]),
    };
    // SAFETY: a two-element slice is a valid scissor-rect array.
    with_immediate_context(|d3d| unsafe { d3d.RSSetScissorRects(Some(&[rect, rect])) });
}

/// The groups that reach a corner, and one more on each axis for the last, which may be partly filled.
fn within(groups: [u32; 2], share: [f32; 2]) -> [u32; 2] {
    std::array::from_fn(|axis| {
        ((groups[axis] as f32 * share[axis]).ceil() as u32 + 1).min(groups[axis])
    })
}

thread_local! {
    static SHARE: Cell<Option<[f32; 2]>> = const { Cell::new(None) };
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

    #[test]
    fn a_dispatch_reaches_the_corner_and_stays_on_the_target() {
        assert_eq!(within([112, 90], [0.25, 0.5]), [29, 46]);
        assert_eq!(within([112, 90], [1.0, 1.0]), [112, 90]);
    }
}
