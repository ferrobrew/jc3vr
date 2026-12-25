//! The walk that draws an extra view: the engine's own G-buffer and scene ranges once more, over the
//! draw lists the eyes were drawn from, with the view's camera, into the top-left corner of the eyes'
//! targets.
//!
//! The corner is the engine's dynamic resolution at work: every render setup the engine lists for it
//! takes a viewport scaled to the view's size, and `m_UVScale` tells the fullscreen passes how much of
//! the targets that is. [`Walk`] holds the engine there and puts everything back when it drops, on
//! every way out.

use jc3gi::{
    camera::{camera::Camera, camera_manager::CameraManager},
    graphics_engine::{
        draw::ResetContext,
        graphics_engine::{
            GraphicsEngine, HContext_t, HRenderSetup_t, RenderContext, ScaleRenderSetups,
            SetRenderSetup,
        },
        render_engine::RenderEngine,
        render_pass::RenderPass,
    },
};
use jc3vr_view::stereo::extra_view::{self, ExtraView, ExtraViewScope};

use crate::{
    hooks::graphics_engine::invalidate_terrain_bakes,
    views::{corner::CornerSetups, frame::corner_scale, light_grid::KeptGrid, skin::SkinTargets},
};

/// The engine set up to draw an extra view, until this drops.
pub(super) struct Walk {
    engine: *mut GraphicsEngine,
    renderer: *mut RenderEngine,
    context: *mut HContext_t,
    /// The setup the dispatch had bound, which the engine binds again after its interface.
    bound: *mut HRenderSetup_t,
    uv_scale: [f32; 2],
    grid: Option<KeptGrid>,
    skin: Option<SkinTargets>,
    setups: Option<CornerSetups>,
    scope: Option<ExtraViewScope>,
}

impl Walk {
    /// Set the engine up to draw with `camera` into the `size` corner of targets of size `target`.
    ///
    /// # Safety
    ///
    /// Draw thread, after the dispatch's `PostDraw`, with `engine`, `renderer`, and `context` the live
    /// ones of the dispatch. `camera` must outlive the walk.
    pub(super) unsafe fn begin(
        engine: *mut GraphicsEngine,
        renderer: *mut RenderEngine,
        context: *mut HContext_t,
        camera: &Camera,
        size: [u32; 2],
        target: [u32; 2],
    ) -> anyhow::Result<Self> {
        // SAFETY: per this function's contract; nothing else touches the dispatch's render context, the
        // listed setups, or the passes' lists while the draw thread is here.
        unsafe {
            let rc = &raw mut (*engine).m_RenderContext;
            // Stamps the context with the setup bound now, and with the light manager's targets.
            RenderPass::SetupRenderContext(rc, std::ptr::null_mut(), context);
            let bound = (*rc).m_RenderSetup;
            // The last step that can fail, so before the first change the drop puts back.
            let grid = KeptGrid::keep(&*rc)?;
            // The post chain leaves samplers unbound that the engine's record still holds, the sun
            // shadow's comparison among them, and the passes would skip binding those again.
            ResetContext(context);
            let walk = Self {
                engine,
                renderer,
                context,
                bound,
                uv_scale: (*engine).m_UVScale,
                grid: Some(grid),
                skin: Some(SkinTargets::keep(size)),
                setups: Some(CornerSetups::hold(&*renderer, size, target)),
                scope: Some(extra_view::enter(ExtraView::new(camera, size, target))),
            };
            let scale = [
                corner_scale(target[0], size[0]),
                corner_scale(target[1], size[1]),
            ];
            (*engine).m_UVScale = scale;
            ScaleRenderSetups(
                &raw mut (*engine).m_DynamicResolutionSetups,
                scale[0],
                scale[1],
            );
            invalidate_terrain_bakes();
            set_frame_up(engine, renderer, context, camera);
            Ok(walk)
        }
    }

    /// Draw the passes. The pass range detour leaves out the ones the view does not draw.
    pub(super) fn draw(&mut self) {
        // SAFETY: per `begin`'s contract. The last two arguments are registers the engine's own call
        // leaves unset.
        unsafe {
            (*self.renderer).DrawGBuffer(self.context, 0, std::ptr::null_mut());
            (*self.renderer).Draw(self.context);
        }
    }
}

impl Drop for Walk {
    fn drop(&mut self) {
        // The render camera is the eyes' again from here on.
        self.scope.take();
        // SAFETY: per `begin`'s contract.
        unsafe {
            (*self.engine).m_UVScale = self.uv_scale;
            // The engine leaves a viewport of the full size on these setups every frame.
            ScaleRenderSetups(&raw mut (*self.engine).m_DynamicResolutionSetups, 1.0, 1.0);
            invalidate_terrain_bakes();
            if let Some(eyes) =
                CameraManager::get().and_then(|manager| manager.m_RenderCamera.as_ref())
            {
                set_frame_up(self.engine, self.renderer, self.context, eyes);
            }
            SetRenderSetup(self.context, self.bound, true);
        }
        self.setups.take();
        self.skin.take();
        self.grid.take();
    }
}

/// Stage `camera` as the engine's draw task does before its first pass: the dispatch's render context,
/// the light buffer placed around the camera, and the global constants with the shadow lookup
/// anchored to it.
///
/// # Safety
///
/// As for [`Walk::begin`].
unsafe fn set_frame_up(
    engine: *mut GraphicsEngine,
    renderer: *mut RenderEngine,
    context: *mut HContext_t,
    camera: &Camera,
) {
    // SAFETY: per this function's contract.
    unsafe {
        let rc: *mut RenderContext = &raw mut (*engine).m_RenderContext;
        RenderPass::SetupRenderContext(rc, std::ptr::null_mut(), context);
        SetRenderSetup(context, std::ptr::null_mut(), true);
        RenderPass::SetRenderContextCamera(rc, camera);
        (*renderer).SetGlobalShaderConstants(rc);
        (*renderer).SetAllGlobalShaderProgramConstants(rc);
    }
}
