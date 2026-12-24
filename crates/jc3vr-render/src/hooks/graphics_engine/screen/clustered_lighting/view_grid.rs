//! The clustered lights of an extra view, assigned into the corner of the tile grid that its pixels
//! read.
//!
//! The lit shaders take a pixel's tile from its position in the target, and `DrawClustered` spreads
//! the camera's whole field over the grid it sizes from the display. A view drawn into a corner of the
//! display's size therefore needs its field spread over the tiles of that corner alone. For the
//! length of the call the display size is the view's, which the engine takes the tile counts and the
//! aspect ratio from, and the two assignment render setups are bound over those tiles.
//!
//! The grid outlives the walk: the eyes' next frame reads it before rebuilding it, so the walk keeps
//! a copy and puts it back ([`crate::views`]).

use jc3gi::graphics_engine::graphics_engine::{D3D11Viewport, HRenderSetup_t, RenderContext};
use jc3vr_view::stereo::extra_view::ExtraView;

use crate::hooks::graphics_engine::{
    clustered_lighting::split::TILE_SIZE, reconstruction::with_immediate_context,
};

/// The render context and the assignment setups held at an extra view's size for one
/// `DrawClustered`.
pub(super) struct ViewGrid {
    rc: *mut RenderContext,
    display: (i32, i32, f32),
    setups: [Option<SavedViewport>; 2],
}

impl ViewGrid {
    /// Hold `rc` and its assignment setups at `view`'s size, and unbind the reflections of the eyes'
    /// screen from the resolve.
    ///
    /// # Safety
    ///
    /// `rc` must be null or the live render context `DrawClustered` is about to run on, and stay live
    /// until the guard drops.
    pub(super) unsafe fn stage(rc: *mut RenderContext, view: &ExtraView) -> Option<Self> {
        // SAFETY: per this function's contract.
        let context = unsafe { rc.as_mut() }?;
        let [width, height] = view.size;
        let display = (
            context.m_DisplayWidth,
            context.m_DisplayHeight,
            context.m_DisplayRatio,
        );
        context.m_DisplayWidth = width as i32;
        context.m_DisplayHeight = height as i32;
        context.m_DisplayRatio = width as f32 / height as f32;
        let tiles = view.size.map(|side| side.div_ceil(TILE_SIZE) as f32);
        // SAFETY: the light manager's setups live for the process, and only the draw thread, inside
        // this call, binds them.
        let setups = unsafe {
            [
                SavedViewport::replace(context.m_LightAssignmentRenderSetup, tiles),
                SavedViewport::replace(context.m_LightAssignmentFillRenderSetup, tiles),
            ]
        };
        with_immediate_context(|d3d| {
            // SAFETY: the immediate context on the draw thread. The engine binds these slots again for
            // every pass, and keeps no record of them that this would contradict.
            unsafe { d3d.PSSetShaderResources(REFLECTIONS_SLOT, Some(&[None, None])) };
        });
        Some(Self {
            rc,
            display,
            setups,
        })
    }
}

impl Drop for ViewGrid {
    fn drop(&mut self) {
        // SAFETY: `stage`'s contract keeps the context live until the guard drops.
        if let Some(context) = unsafe { self.rc.as_mut() } {
            (
                context.m_DisplayWidth,
                context.m_DisplayHeight,
                context.m_DisplayRatio,
            ) = self.display;
        }
        for setup in self.setups.iter().flatten() {
            // SAFETY: as in `stage`.
            unsafe { setup.restore() };
        }
    }
}

/// The resolve's screen-space reflection colour, with its alpha in the slot after. The walk makes
/// no reflections, and the resolve looks these up by the pixel's place in the target, so left bound
/// they would show the eyes'. Unbound, the alpha reads zero and the environment's reflections stand.
const REFLECTIONS_SLOT: u32 = 29;

/// A render setup's own viewport, while another stands in for it.
struct SavedViewport {
    setup: *mut HRenderSetup_t,
    custom: bool,
    viewport: [f32; 6],
}

impl SavedViewport {
    /// Give `setup` a viewport of `size` at the target's top left.
    ///
    /// # Safety
    ///
    /// `setup` must be null or live, and written by no other thread until it is restored.
    unsafe fn replace(setup: *mut HRenderSetup_t, size: [f32; 2]) -> Option<Self> {
        // SAFETY: per this function's contract.
        let live = unsafe { setup.as_mut() }?;
        let saved = Self {
            setup,
            custom: live.m_HasCustomViewport,
            viewport: fields(&live.m_Viewport),
        };
        live.m_HasCustomViewport = true;
        live.m_Viewport = viewport([0.0, 0.0, size[0], size[1], 0.0, 1.0]);
        Some(saved)
    }

    /// # Safety
    ///
    /// As for [`replace`](Self::replace).
    unsafe fn restore(&self) {
        // SAFETY: per this function's contract.
        if let Some(live) = unsafe { self.setup.as_mut() } {
            live.m_HasCustomViewport = self.custom;
            live.m_Viewport = viewport(self.viewport);
        }
    }
}

fn fields(viewport: &D3D11Viewport) -> [f32; 6] {
    [
        viewport.TopLeftX,
        viewport.TopLeftY,
        viewport.Width,
        viewport.Height,
        viewport.MinDepth,
        viewport.MaxDepth,
    ]
}

fn viewport(fields: [f32; 6]) -> D3D11Viewport {
    let [x, y, width, height, min_depth, max_depth] = fields;
    D3D11Viewport {
        TopLeftX: x,
        TopLeftY: y,
        Width: width,
        Height: height,
        MinDepth: min_depth,
        MaxDepth: max_depth,
    }
}
