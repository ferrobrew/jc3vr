//! The render setups a view draws through that the engine does not scale with the scene's: given the
//! view's corner while its walk runs.
//!
//! The blended foliage sorts itself in two volumes of the eyes' size, at each fragment's own pixel, and
//! its last draw reads them at the pixel it blends and empties them again. So with the corner's viewport
//! on both its setups it needs nothing else, and leaves nothing behind.
//!
//! The outlines are drawn into a target of half the size and blurred there, and every step after the
//! first looks the last one up by its place in the viewport times the engine's scale. So the corner's
//! viewport is nearly all they need too. The engine empties the target each time it draws outlines, but not
//! the second one, which the blur down writes and the blur across reads, a little past the corner's edge as
//! well. The eyes' outlines still lie there, so it is emptied first.

use jc3gi::graphics_engine::{
    graphics_engine::{HRenderSetup_t, SetRenderSetupViewport},
    render_block::RenderBlockTypeOutlineEffectBlur,
    render_engine::{RenderEngine, RenderPassId},
    render_pass::{RenderPass, RenderPassState, VegetationTransparentPass},
};
use jc3vr_view::stereo::engine_context::EngineContext;

/// The setups, held to the corner until this drops.
pub(super) struct CornerSetups([*mut HRenderSetup_t; 5]);

impl CornerSetups {
    /// Hold the setups to the corner of their targets that is `size` in a target of size `target`.
    ///
    /// # Safety
    ///
    /// Draw thread, with the engine up and `renderer` its render engine.
    pub(super) unsafe fn hold(renderer: &RenderEngine, size: [u32; 2], target: [u32; 2]) -> Self {
        // SAFETY: per this function's contract.
        let ([sorted, resolved], [drawn, down, across]) =
            unsafe { (foliage(renderer), outlines(renderer)) };
        for setup in [sorted, resolved] {
            // SAFETY: per this function's contract.
            unsafe { narrow(setup, Some(size)) };
        }
        // SAFETY: per this function's contract.
        unsafe {
            if outlining(renderer) {
                empty(down);
            }
        }
        for setup in [drawn, down, across] {
            // SAFETY: per this function's contract; a setup's targets live as long as it does.
            unsafe {
                let whole = setup
                    .as_ref()
                    .and_then(|setup| setup.m_ColorTextures[0].as_ref())
                    .map(|texture| [texture.m_Width, texture.m_Height]);
                if let Some(whole) = whole {
                    narrow(setup, Some(corner_of(whole, size, target)));
                }
            }
        }
        Self([sorted, resolved, drawn, down, across])
    }
}

impl Drop for CornerSetups {
    fn drop(&mut self) {
        for &setup in &self.0 {
            // SAFETY: as in `hold`.
            unsafe { narrow(setup, None) };
        }
    }
}

/// The corner of a target of size `whole` that a `size` corner of a target of size `target` covers.
fn corner_of(whole: [u16; 2], size: [u32; 2], target: [u32; 2]) -> [u32; 2] {
    std::array::from_fn(|axis| {
        (u32::from(whole[axis]) * size[axis])
            .div_ceil(target[axis].max(1))
            .max(1)
    })
}

/// Give `setup` a viewport of `size`, or the whole of its target again.
///
/// # Safety
///
/// `setup` is null or a live setup, and this thread is the draw thread, which alone binds it.
unsafe fn narrow(setup: *mut HRenderSetup_t, size: Option<[u32; 2]>) {
    if setup.is_null() {
        return;
    }
    let [width, height] = size.unwrap_or_default().map(|side| side as i32);
    // SAFETY: per this function's contract.
    unsafe { SetRenderSetupViewport(setup, size.is_some(), width, 0, height, 0, 1.0, 0.0) };
}

/// The blended foliage's two setups.
///
/// # Safety
///
/// As for [`CornerSetups::hold`].
unsafe fn foliage(renderer: &RenderEngine) -> [*mut HRenderSetup_t; 2] {
    // SAFETY: per this function's contract; the engine makes the one pass at start-up, and keeps it and
    // its setups.
    let pass = unsafe {
        first(renderer, RenderPassId::RP_VEGETATION_TRANSPARENT_AOIT)
            .and_then(|pass| pass.cast::<VegetationTransparentPass>().as_ref())
            .filter(|pass| pass.m_Initialized)
    };
    pass.map_or([std::ptr::null_mut(); 2], |pass| {
        [pass.m_AOITRenderSetup, pass.m_AOITResolveRenderSetup]
    })
}

/// The setups the outlines are drawn and blurred with.
///
/// # Safety
///
/// As for [`CornerSetups::hold`].
unsafe fn outlines(renderer: &RenderEngine) -> [*mut HRenderSetup_t; 3] {
    let null = std::ptr::null_mut();
    // SAFETY: per this function's contract; the engine keeps the passes and the block type for good, and
    // makes their setups anew only when it is resized, which no draw overlaps. The two outline passes
    // share theirs.
    unsafe {
        let drawn = first(renderer, RenderPassId::RP_OUTLINE_EFFECT)
            .and_then(|pass| pass.as_ref())
            .map_or(null, |pass| pass.m_RenderSetup);
        let blur = RenderBlockTypeOutlineEffectBlur::get();
        let [down, across] = blur.map_or([null; 2], |blur| [blur.m_BlurV, blur.m_BlurH]);
        [drawn, down, across]
    }
}

/// Whether the engine outlines anything on this frame.
///
/// # Safety
///
/// As for [`CornerSetups::hold`].
unsafe fn outlining(renderer: &RenderEngine) -> bool {
    // SAFETY: per this function's contract.
    unsafe {
        first(renderer, RenderPassId::RP_OUTLINE_EFFECT_BLUR)
            .and_then(|pass| pass.as_ref())
            .is_some_and(|pass| pass.m_StateFlags.contains(RenderPassState::m_Enabled))
    }
}

/// Empty the whole of what `setup` draws to.
///
/// # Safety
///
/// `setup` is null or a live setup with live targets, on the draw thread.
unsafe fn empty(setup: *mut HRenderSetup_t) {
    // SAFETY: per this function's contract.
    let target = unsafe {
        setup
            .as_ref()
            .and_then(|setup| setup.m_ColorTextures[0].as_ref())
    };
    if let (Some(target), Some(d3d)) = (target, EngineContext::get()) {
        // SAFETY: the immediate context under the engine's mutex, and a live view of the target.
        d3d.with_lock(|ctx| unsafe { ctx.ClearRenderTargetView(&target.m_RTV, &[0.0; 4]) });
    }
}

/// The first of the engine's passes with `id`.
///
/// # Safety
///
/// `renderer` is the live render engine, on the draw thread.
unsafe fn first(renderer: &RenderEngine, id: RenderPassId) -> Option<*mut RenderPass> {
    let passes = &renderer.m_RenderPasses[id as usize];
    // SAFETY: per this function's contract.
    (!passes.begin.is_null() && passes.begin != passes.end).then(|| unsafe { *passes.begin })
}

#[cfg(test)]
mod tests {
    use test_case::test_case;

    use super::*;

    #[test_case([1024, 512], [1024, 1024], [2048, 1024] => [512, 512]; "half the size")]
    #[test_case([1023, 511], [100, 100], [2047, 1023] => [50, 50]; "rounded up")]
    #[test_case([4, 4], [1, 1], [4096, 4096] => [1, 1]; "never empty")]
    fn the_corner_is_the_same_share_of_a_smaller_target(
        whole: [u16; 2],
        size: [u32; 2],
        target: [u32; 2],
    ) -> [u32; 2] {
        corner_of(whole, size, target)
    }
}
