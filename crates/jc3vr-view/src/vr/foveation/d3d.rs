//! The D3D11 helpers the foveation passes share with the other passes that borrow the engine's
//! immediate context: capturing and restoring the pipeline state a pass overwrites, and borrowing the
//! COM views stored inline in an engine texture.

use std::ffi::c_void;

use windows::{
    Win32::Graphics::Direct3D11::{
        D3D11_VIEWPORT, ID3D11BlendState, ID3D11DepthStencilState, ID3D11DepthStencilView,
        ID3D11DeviceContext, ID3D11RasterizerState, ID3D11RenderTargetView, ID3D11Texture2D,
    },
    core::Interface as _,
};

/// The engine pipeline state a foveation pass overwrites, captured so it can be restored afterwards. The
/// engine's render loop binds render targets, the depth-stencil state, the viewport, and the rasterizer
/// once per pass (not per draw) and assumes they persist; a foveation pass that changed them without
/// restoring would leave the following passes rendering into the wrong (or no) target -- whole passes
/// vanish. The per-draw state (shaders, input layout, constant buffers, shader resources) is re-bound by
/// every engine draw, so it is not captured.
pub(crate) struct StateBackup {
    blend_state: Option<ID3D11BlendState>,
    blend_factor: [f32; 4],
    sample_mask: u32,
    render_targets: [Option<ID3D11RenderTargetView>; 8],
    depth_stencil_view: Option<ID3D11DepthStencilView>,
    depth_stencil_state: Option<ID3D11DepthStencilState>,
    stencil_ref: u32,
    viewports: Vec<D3D11_VIEWPORT>,
    rasterizer: Option<ID3D11RasterizerState>,
}

/// Capture the pipeline state a foveation pass is about to overwrite.
///
/// # Safety
/// `context` must be the live engine immediate context, held under its mutex.
pub(crate) unsafe fn capture_state(context: &ID3D11DeviceContext) -> StateBackup {
    let mut render_targets: [Option<ID3D11RenderTargetView>; 8] = std::array::from_fn(|_| None);
    let mut depth_stencil_view: Option<ID3D11DepthStencilView> = None;
    let mut depth_stencil_state: Option<ID3D11DepthStencilState> = None;
    let mut stencil_ref: u32 = 0;
    let mut num_viewports: u32 = 0;
    let mut blend_state: Option<ID3D11BlendState> = None;
    let mut blend_factor = [0.0f32; 4];
    let mut sample_mask: u32 = 0xFFFF_FFFF;
    unsafe {
        context.OMGetRenderTargets(Some(&mut render_targets), Some(&mut depth_stencil_view));
        context.OMGetDepthStencilState(Some(&mut depth_stencil_state), Some(&mut stencil_ref));
        context.OMGetBlendState(
            Some(&mut blend_state),
            Some(&mut blend_factor),
            Some(&mut sample_mask),
        );
        context.RSGetViewports(&mut num_viewports, None);
    }
    let mut viewports = vec![D3D11_VIEWPORT::default(); num_viewports as usize];
    if num_viewports > 0 {
        unsafe { context.RSGetViewports(&mut num_viewports, Some(viewports.as_mut_ptr())) };
    }
    let rasterizer = unsafe { context.RSGetState() }.ok();
    StateBackup {
        blend_state,
        blend_factor,
        sample_mask,
        render_targets,
        depth_stencil_view,
        depth_stencil_state,
        stencil_ref,
        viewports,
        rasterizer,
    }
}

/// Restore the pipeline state captured by [`capture_state`].
///
/// # Safety
/// `context` must be the live engine immediate context, held under its mutex.
pub(crate) unsafe fn restore_state(context: &ID3D11DeviceContext, backup: &StateBackup) {
    unsafe {
        context.OMSetRenderTargets(
            Some(&backup.render_targets),
            backup.depth_stencil_view.as_ref(),
        );
        context.OMSetDepthStencilState(backup.depth_stencil_state.as_ref(), backup.stencil_ref);
        context.OMSetBlendState(
            backup.blend_state.as_ref(),
            Some(&backup.blend_factor),
            backup.sample_mask,
        );
        if !backup.viewports.is_empty() {
            context.RSSetViewports(Some(&backup.viewports));
        }
        context.RSSetState(backup.rasterizer.as_ref());
    }
}

/// Borrow a COM view stored inline in an engine `Texture` (its `m_SRV`/`m_RTV`/`m_DSV` fields) as an owned
/// (AddRef'd) handle, returning `None` if the slot is null. The field is read as a raw pointer so a null
/// slot never materializes a non-null-invariant `windows` interface.
pub(crate) fn view_ptr<T: windows::core::Interface>(field: *const T) -> Option<T> {
    // SAFETY: `field` addresses a live `Texture`'s inline COM slot; reading it as a raw pointer and
    // borrowing (no AddRef) is sound, and `.map(Clone::clone)` AddRefs only a non-null handle.
    let raw = unsafe { *(field as *const *mut c_void) };
    unsafe { T::from_raw_borrowed(&raw) }.cloned()
}

/// Borrow the engine `Texture`'s inline `ID3D11Resource` (`m_Texture`) and query it to `ID3D11Texture2D`,
/// returning `None` if the slot is null or the cast fails.
pub(crate) fn resource_as_texture(
    field: *const jc3gi::graphics_engine::texture::ID3D11Resource,
) -> Option<ID3D11Texture2D> {
    let raw = unsafe { *(field as *const *mut c_void) };
    let resource =
        unsafe { windows::Win32::Graphics::Direct3D11::ID3D11Resource::from_raw_borrowed(&raw) }?;
    resource.cast::<ID3D11Texture2D>().ok()
}
