//! The render setups a view draws through that the engine does not scale with the scene's: given the
//! view's corner while its walk runs.
//!
//! The blended foliage sorts itself in two volumes of the eyes' size, at each fragment's own pixel, and
//! its last draw reads them at the pixel it blends and empties them again. So with the corner's viewport
//! on both its setups it needs nothing else, and leaves nothing behind.

use jc3gi::graphics_engine::{
    graphics_engine::{HRenderSetup_t, SetRenderSetupViewport},
    render_engine::{RenderEngine, RenderPassId},
    render_pass::VegetationTransparentPass,
};

/// The setups, held to the corner until this drops.
pub(super) struct CornerSetups([*mut HRenderSetup_t; 2]);

impl CornerSetups {
    /// Hold the setups to the `size` corner of their targets.
    ///
    /// # Safety
    ///
    /// Draw thread, with the engine up and `renderer` its render engine.
    pub(super) unsafe fn hold(renderer: &RenderEngine, size: [u32; 2]) -> Self {
        let passes =
            &renderer.m_RenderPasses[RenderPassId::RP_VEGETATION_TRANSPARENT_AOIT as usize];
        let mut setups = [std::ptr::null_mut(); 2];
        if !passes.begin.is_null() && passes.begin != passes.end {
            // SAFETY: the engine makes the one pass at start-up, and keeps it and its setups.
            unsafe {
                if let Some(foliage) = (*passes.begin).cast::<VegetationTransparentPass>().as_ref()
                    && foliage.m_Initialized
                {
                    setups = [foliage.m_AOITRenderSetup, foliage.m_AOITResolveRenderSetup];
                }
            }
        }
        let held = Self(setups);
        held.set(Some(size));
        held
    }

    fn set(&self, size: Option<[u32; 2]>) {
        let [width, height] = size.unwrap_or_default().map(|side| side as i32);
        for &setup in self.0.iter().filter(|setup| !setup.is_null()) {
            // SAFETY: the setups live for the process, and only the draw thread binds them.
            unsafe { SetRenderSetupViewport(setup, size.is_some(), width, 0, height, 0, 1.0, 0.0) };
        }
    }
}

impl Drop for CornerSetups {
    fn drop(&mut self) {
        self.set(None);
    }
}
