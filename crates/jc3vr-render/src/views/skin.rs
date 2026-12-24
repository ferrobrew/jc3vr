//! The characters' skin in an extra view.
//!
//! The engine lights skin apart from the rest: the pass draws the light that falls on it into a target
//! of its own, blurs that in the space of the screen, and the deferred lighting reads the result. The
//! targets are not among those the engine scales to a corner, and the blur looks its source up by
//! its place in the whole target. So the setup that takes the light is given the view's viewport while
//! the pass runs, and those of the blur's steps an empty one, which draws nothing: the last of them
//! would add onto the light itself. The light is handed on as it is, unblurred, which is too fine to
//! see in a view.
//!
//! The eyes' next frame expects these targets to be black where it does not draw, so the corner is
//! wiped when the walk ends ([`SkinTargets`]).

use jc3gi::graphics_engine::{
    graphics_engine::{HRenderSetup_t, SetRenderSetupViewport},
    render_block::ScreenSpaceSubSurfaceSkinPass,
    render_engine::{RenderEngine, RenderPassId},
    render_pass::{RBILists, RenderPass},
};
use jc3vr_view::stereo::engine_context::EngineContext;
use windows::{
    Win32::{
        Foundation::RECT,
        Graphics::Direct3D11::{D3D11_BOX, ID3D11DeviceContext1, ID3D11RenderTargetView},
    },
    core::Interface as _,
};

/// Run `draw`, the skin block's draw, into the `size` corner of the pass's targets, and hand the
/// lighting its unblurred result.
///
/// # Safety
///
/// `draw` must be the block's draw for the pass of the live engine, on the draw thread, inside a walk
/// that holds [`SkinTargets`].
pub(super) unsafe fn draw(size: [u32; 2], draw: impl FnOnce()) {
    // SAFETY: per this function's contract.
    let Some(pass) = (unsafe { pass() }) else {
        return;
    };
    let [width, height] = size.map(|side| side as i32);
    let set = |enable: bool| {
        for (step, &setup) in pass.m_RenderSetups.iter().enumerate() {
            if setup.is_null() {
                continue;
            }
            let (width, height) = if step == 0 { (width, height) } else { (0, 0) };
            // SAFETY: the pass's setups live as long as it does, and only this thread binds them.
            unsafe { SetRenderSetupViewport(setup, enable, width, 0, height, 0, 1.0, 0.0) };
        }
    };
    set(true);
    draw();
    set(false);
    // SAFETY: the pass's textures live as long as it does.
    let (Some(light), Some(output)) = (unsafe {
        (
            pass.m_SkinDiffuseTexture.as_ref(),
            pass.m_OutputTexture.as_ref(),
        )
    }) else {
        return;
    };
    let Some(d3d) = EngineContext::get() else {
        return;
    };
    let corner = D3D11_BOX {
        left: 0,
        top: 0,
        front: 0,
        right: size[0],
        bottom: size[1],
        back: 1,
    };
    // SAFETY: both textures are live, of one description, and hold the corner; the block has unbound
    // them.
    d3d.with_lock(|ctx| unsafe {
        ctx.CopySubresourceRegion(
            &output.m_Texture,
            0,
            0,
            0,
            0,
            &light.m_Texture,
            0,
            Some(&corner),
        );
    });
}

/// The skin pass as the eyes left it, put back when dropped: its targets wiped in the corner a view
/// used, and its list without the entry the view's draw adds to the next frame's.
pub(super) struct SkinTargets {
    size: [u32; 2],
    /// The entries in the list the next frame draws.
    added: Option<u32>,
}

impl SkinTargets {
    /// # Safety
    ///
    /// Draw thread, with the engine up.
    pub(super) unsafe fn keep(size: [u32; 2]) -> Self {
        // SAFETY: per this function's contract.
        let added = unsafe { next_list().map(|list| list.m_NumElements) };
        Self { size, added }
    }
}

impl Drop for SkinTargets {
    fn drop(&mut self) {
        // SAFETY: as in `keep`; only the pass's draw, on this thread, adds to the list.
        if let (Some(added), Some(list)) = (self.added, unsafe { next_list() }) {
            list.m_NumElements = added;
        }
        // SAFETY: as in `keep`.
        let Some(pass) = (unsafe { pass() }) else {
            return;
        };
        let Some(d3d) = EngineContext::get() else {
            return;
        };
        let corner = [RECT {
            left: 0,
            top: 0,
            right: self.size[0] as i32,
            bottom: self.size[1] as i32,
        }];
        d3d.with_lock(|ctx| {
            let Ok(ctx) = ctx.cast::<ID3D11DeviceContext1>() else {
                return;
            };
            for &setup in &pass.m_RenderSetups {
                // SAFETY: the pass's setups and their targets live as long as it does.
                if let Some(target) = unsafe { target_of(setup) } {
                    // SAFETY: a live view of a target that holds the corner.
                    unsafe { ctx.ClearView(target, &[0.0; 4], Some(&corner)) };
                }
            }
        });
    }
}

/// # Safety
///
/// `setup` must be null or live.
unsafe fn target_of<'a>(setup: *mut HRenderSetup_t) -> Option<&'a ID3D11RenderTargetView> {
    // SAFETY: per this function's contract.
    unsafe { Some(&setup.as_ref()?.m_ColorTextures[0].as_ref()?.m_RTV) }
}

/// The engine's skin pass.
///
/// # Safety
///
/// Draw thread, with the engine up.
unsafe fn pass() -> Option<&'static ScreenSpaceSubSurfaceSkinPass> {
    // SAFETY: per this function's contract; the engine creates the one pass at start-up, and keeps it.
    unsafe { base()?.cast::<ScreenSpaceSubSurfaceSkinPass>().as_ref() }
}

/// The list the skin pass's draw appends to, which the next frame draws.
///
/// # Safety
///
/// Draw thread, with the engine up, and no other reference to the list.
unsafe fn next_list() -> Option<&'static mut RBILists> {
    // SAFETY: per this function's contract.
    unsafe { base()?.as_ref()?.m_CurrentAddList.as_mut() }
}

/// # Safety
///
/// Draw thread, with the engine up.
unsafe fn base() -> Option<*mut RenderPass> {
    // SAFETY: per this function's contract.
    unsafe {
        let passes = &RenderEngine::get()?.m_RenderPasses
            [RenderPassId::RP_SCREEN_SPACE_SUBSURFACE_SKIN as usize];
        (!passes.begin.is_null() && passes.begin != passes.end).then(|| *passes.begin)
    }
}
