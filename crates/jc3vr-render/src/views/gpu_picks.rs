//! What the GPU picks for one camera a frame, picked again for a view that looks elsewhere.
//!
//! Before the scene is drawn, compute passes decide which quads of the ground near the camera get their
//! detail, and which plants of the picked patches are drawn, and fill the buffers that the scene's passes
//! draw both from. They run once a frame, with the camera the frame's world is picked with. A view whose
//! camera the world was picked for beside that one ([`crate::views::shared`]) has the ground's patches and the
//! plants' in its lists, but not in those buffers.
//!
//! The eyes are done with the buffers when a view is drawn, so such a view has the passes fill them again
//! with its own camera ([`repick`]), and so does every view the frame draws after it. The next frame's own
//! passes start afresh.
//!
//! The ground's detail is still chosen by the distance from the eyes
//! ([`crate::stereo::terrain_prep`]), as the level of the patches it is part of is.

use std::ptr;

use anyhow::Context as _;
use jc3gi::{
    camera::camera::Camera,
    graphics_engine::{
        graphics_engine::HContext_t,
        render_block::{RenderBlockTypeVegUpdate, VegCullPlane, VegUpdateConstants},
        render_engine::{RenderEngine, RenderPassId},
    },
    types::math::{Vector3, Vector4},
};
use jc3vr_view::stereo::engine_context::EngineContext;
use windows::Win32::Graphics::Direct3D11::{
    D3D11_MAP_WRITE_NO_OVERWRITE, D3D11_MAPPED_SUBRESOURCE, ID3D11Buffer, ID3D11DeviceContext,
};

/// Have the passes fill their buffers for the view this thread draws.
///
/// # Safety
///
/// Draw thread, inside a view's walk and before its scene, with the live `renderer` and `context` of the
/// dispatch.
pub(super) unsafe fn repick(renderer: *mut RenderEngine, context: *mut HContext_t) {
    for (first, last) in PASSES {
        // SAFETY: per this function's contract; the engine draws the same passes the same way before the
        // eyes' scene.
        unsafe { (*renderer).DrawRenderPassRange(context, ptr::null_mut(), first, last) };
    }
}

/// Aim the update of the plants, whose constants the engine has just uploaded, at what `camera` sees. The
/// plants of the shadows stay as they are.
///
/// # Safety
///
/// Draw thread, between the upload and the dispatch that reads it. `update` and `camera` are live.
pub(crate) unsafe fn aim_plants(
    update: *const RenderBlockTypeVegUpdate,
    camera: *const Camera,
) -> anyhow::Result<()> {
    let d3d = EngineContext::get().context("views: no device context")?;
    // SAFETY: per this function's contract.
    let (update, camera) = unsafe {
        (
            update.as_ref().context("views: no plant update")?,
            camera.as_ref().context("views: no camera")?,
        )
    };
    // SAFETY: the handles are the update's own for the process, and hold at least what is written.
    let (planes, constants) = unsafe {
        (
            update.m_CullPlanes.as_ref().context("views: no planes")?,
            update.m_Constants.as_ref().context("views: no constants")?,
        )
    };
    d3d.with_lock(|context| {
        // SAFETY: as above, under the engine's context lock. The engine mapped both with a discard for this
        // update, and nothing has read them since. Both are mapped before either is written, so a failure
        // leaves the frame's.
        unsafe {
            let planes = Mapped::<VegCullPlane>::map(context, &planes.m_Buffer)?;
            let constants = Mapped::<VegUpdateConstants>::map(context, &constants.m_Buffer)?;
            for (index, plane) in cull_planes(camera).into_iter().enumerate() {
                planes.start.add(index).write(plane);
            }
            (&raw mut (*constants.start).m_CameraPosition).write(position(camera));
            (&raw mut (*constants.start).m_AABNormal).write(normals(camera));
        }
        Ok(())
    })
}

/// A dynamic buffer mapped to change its start, of which the rest stays as it is, until this drops.
struct Mapped<'a, T> {
    context: &'a ID3D11DeviceContext,
    buffer: &'a ID3D11Buffer,
    start: *mut T,
}

impl<'a, T> Mapped<'a, T> {
    /// # Safety
    ///
    /// `context` is the caller-locked immediate context, `buffer` a live dynamic buffer whose start is a `T`, or
    /// some of them, and the GPU is not yet to read what is written there.
    unsafe fn map(
        context: &'a ID3D11DeviceContext,
        buffer: &'a ID3D11Buffer,
    ) -> anyhow::Result<Self> {
        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        // SAFETY: per this function's contract.
        unsafe {
            context.Map(
                buffer,
                0,
                D3D11_MAP_WRITE_NO_OVERWRITE,
                0,
                Some(&mut mapped),
            )
        }
        .context("views: mapping the plants' constants")?;
        Ok(Self {
            context,
            buffer,
            start: mapped.pData.cast(),
        })
    }
}

impl<T> Drop for Mapped<'_, T> {
    fn drop(&mut self) {
        // SAFETY: mapped by `map` on the same context, still locked by its caller.
        unsafe { self.context.Unmap(self.buffer, 0) };
    }
}

fn cull_planes(camera: &Camera) -> [VegCullPlane; 6] {
    let normal = |index: usize| {
        let [x, y, z, _] = camera.m_AABNormal[index].data;
        Vector3 { data: [x, y, z] }
    };
    std::array::from_fn(|plane| VegCullPlane {
        m_Distance: camera.m_Distance[plane],
        m_NormalMin: normal(2 * plane),
        m_NormalMax: normal(2 * plane + 1),
    })
}

fn normals(camera: &Camera) -> [Vector4; 12] {
    std::array::from_fn(|index| {
        let [x, y, z, _] = camera.m_AABNormal[index].data;
        let distance = camera.m_Distance.get(index).copied().unwrap_or(0.0);
        Vector4 {
            data: [x, y, z, distance],
        }
    })
}

fn position(camera: &Camera) -> Vector3 {
    Vector3 {
        data: [12, 13, 14].map(|at| camera.m_TransformF.data[at]),
    }
}

/// The passes that fill the buffers, each run of them up to the one after its last: the ground's detail, and the
/// plants.
const PASSES: [(RenderPassId, RenderPassId); 2] = [
    (
        RenderPassId::RP_TERRAINPATCH_CLEAR,
        RenderPassId::PRE_RP_SKY_LIGHTING,
    ),
    (
        RenderPassId::PRE_RP_VEGETATION_UPDATE,
        RenderPassId::PRE_RP_VEG_INT_RECENTER,
    ),
];
