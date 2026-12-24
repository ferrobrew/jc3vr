//! The clustered light grid kept across an extra view's walk.
//!
//! The walk assigns the lights for its own camera into the one grid the engine has. The foliage and
//! the road junctions of the eyes' next frame read the grid before that frame rebuilds it, so it is
//! copied before the walk and copied back after.

use anyhow::Context as _;
use jc3gi::graphics_engine::graphics_engine::RenderContext;
use jc3vr_view::stereo::engine_context::EngineContext;
use parking_lot::Mutex;
use windows::{
    Win32::Graphics::Direct3D11::{
        D3D11_TEXTURE3D_DESC, D3D11_USAGE_DEFAULT, ID3D11DeviceContext, ID3D11Resource,
        ID3D11Texture3D,
    },
    core::Interface as _,
};

/// The grid as it was at [`keep`](Self::keep), put back when dropped.
pub(super) struct KeptGrid {
    d3d: EngineContext,
    grid: ID3D11Resource,
    copy: ID3D11Texture3D,
}

impl KeptGrid {
    /// Copy the grid `rc`'s light assignment fills.
    ///
    /// # Safety
    ///
    /// `rc` must be a live render context the light manager has filled, on the draw thread.
    pub(super) unsafe fn keep(rc: &RenderContext) -> anyhow::Result<Self> {
        let d3d = EngineContext::get().context("views: no context")?;
        // SAFETY: per this function's contract; the assignment's setup and its target live for the
        // process.
        let grid = unsafe {
            rc.m_LightAssignmentFillRenderSetup
                .as_ref()
                .and_then(|setup| setup.m_ColorTextures[0].as_ref())
        }
        .context("views: the light assignment has no target")?
        .m_Texture
        .clone();
        let copy = d3d.with_lock(|ctx| {
            let copy = copy_of(ctx, &grid)?;
            // SAFETY: both textures are live and of one description.
            unsafe { ctx.CopyResource(&copy, &grid) };
            Ok::<_, anyhow::Error>(copy)
        })?;
        Ok(Self { d3d, grid, copy })
    }
}

impl Drop for KeptGrid {
    fn drop(&mut self) {
        // SAFETY: as in `keep`.
        self.d3d
            .with_lock(|ctx| unsafe { ctx.CopyResource(&self.grid, &self.copy) });
    }
}

/// Release the copy, for eject.
pub(super) fn release() {
    COPY.lock().take();
}

/// The texture the grid is copied to, made to match it.
fn copy_of(ctx: &ID3D11DeviceContext, grid: &ID3D11Resource) -> anyhow::Result<ID3D11Texture3D> {
    let grid: ID3D11Texture3D = grid
        .cast()
        .context("views: the light grid is not a volume texture")?;
    let mut wanted = D3D11_TEXTURE3D_DESC::default();
    // SAFETY: a live texture.
    unsafe { grid.GetDesc(&mut wanted) };
    wanted.Usage = D3D11_USAGE_DEFAULT;
    wanted.BindFlags = 0;
    wanted.CPUAccessFlags = 0;
    wanted.MiscFlags = 0;
    let mut held = COPY.lock();
    if let Some((desc, copy)) = held.as_ref()
        && *desc == wanted
    {
        return Ok(copy.clone());
    }
    let mut copy = None;
    // SAFETY: the context's live device, and a valid description.
    unsafe {
        ctx.GetDevice()?
            .CreateTexture3D(&wanted, None, Some(&mut copy))
    }
    .context("views: creating the light grid's copy")?;
    let copy: ID3D11Texture3D = copy.context("views: no light grid copy was created")?;
    *held = Some((wanted, copy.clone()));
    Ok(copy)
}

static COPY: Mutex<Option<(D3D11_TEXTURE3D_DESC, ID3D11Texture3D)>> = Mutex::new(None);
