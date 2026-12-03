use std::sync::atomic::{AtomicU32, Ordering};

use anyhow::Context as _;
use jc3gi::graphics_engine::{graphics_engine::GraphicsEngine, texture::Texture};
use jc3vr_view::stereo::engine_context::EngineContext;
use windows::Win32::Graphics::Direct3D11::{ID3D11DeviceContext, ID3D11Resource};

use crate::harness::{
    snapshot::{Plane, STATE, StashEntry, State, store::PlaneTexture, wants_eyes},
    stages::Stage,
};

/// Keep `stage`'s texture for a pending snapshot that wants its plane, on a frame it may be taken
/// on. Render thread, from the stage hooks.
pub(crate) fn stage_hook(stage: Stage, texture: impl FnOnce() -> anyhow::Result<*mut Texture>) {
    let Some(plane) = plane_of(stage) else {
        return;
    };
    plane_hook(plane, |_| {
        let texture = texture()?;
        // SAFETY: supplied by a live render hook.
        let texture = unsafe { texture.as_ref() }.context("the stage texture is unavailable")?;
        Ok(texture.m_Texture.clone())
    });
}

/// Keep the texture the ambient-occlusion block's composite wrote, the render target it leaves
/// bound, for a pending snapshot that wants the [`Plane::Ssao`] plane. Render thread, right after the
/// block's draw.
pub(crate) fn ambient_occlusion_hook() {
    plane_hook(Plane::Ssao, |ctx| {
        let mut targets = [None];
        // SAFETY: the context is locked by `plane_hook`; the call fills one slot.
        unsafe { ctx.OMGetRenderTargets(Some(&mut targets), None) };
        let [Some(view)] = targets else {
            anyhow::bail!("the ambient-occlusion block left no render target bound");
        };
        // SAFETY: a live view.
        Ok(unsafe { view.GetResource() }?)
    });
    plane_hook(Plane::SsaoVolumes, |ctx| {
        let mut views = [None, None];
        // SAFETY: the context is locked by `plane_hook`; the call fills two slots.
        unsafe { ctx.PSGetShaderResources(0, Some(&mut views)) };
        let [_, Some(view)] = views else {
            anyhow::bail!("the ambient-occlusion composite left no volume texture bound");
        };
        // SAFETY: a live view.
        Ok(unsafe { view.GetResource() }?)
    });
}

/// Mark the start (`true`) or the end of the ambient-occlusion block's draw, so the draws inside it
/// are counted for the [`Plane::SsaoStep0`] family. Render thread.
pub(crate) fn ambient_occlusion_block(inside: bool) {
    AMBIENT_OCCLUSION_STEP.store(if inside { 0 } else { NOT_IN_BLOCK }, Ordering::Relaxed);
}

/// Keep the render target a draw inside the ambient-occlusion block left, as the next plane of the
/// [`Plane::SsaoStep0`] family, for a pending snapshot that wants it. Render thread, right after an
/// engine draw.
pub(crate) fn ambient_occlusion_draw_hook() {
    let step = AMBIENT_OCCLUSION_STEP.load(Ordering::Relaxed);
    if step == NOT_IN_BLOCK {
        return;
    }
    AMBIENT_OCCLUSION_STEP.store(step + 1, Ordering::Relaxed);
    let Some(plane) = Plane::ssao_step(step) else {
        return;
    };
    plane_hook(plane, |ctx| {
        let mut targets = [None];
        // SAFETY: the context is locked by `plane_hook`; the call fills one slot.
        unsafe { ctx.OMGetRenderTargets(Some(&mut targets), None) };
        let [Some(view)] = targets else {
            anyhow::bail!("the ambient-occlusion draw left no render target bound");
        };
        // SAFETY: a live view.
        Ok(unsafe { view.GetResource() }?)
    });
}

/// The next draw's index inside the ambient-occlusion block, or [`NOT_IN_BLOCK`] outside it.
static AMBIENT_OCCLUSION_STEP: AtomicU32 = AtomicU32::new(NOT_IN_BLOCK);
const NOT_IN_BLOCK: u32 = u32::MAX;

/// Keep `resource`, an eye-sized texture of `eye`'s alone, as that eye's `plane` for a pending
/// snapshot that wants it, whatever the mode. Render thread, with the engine's immediate context
/// locked or not (its critical section is reentrant).
pub(crate) fn eye_plane_hook(plane: Plane, eye: usize, resource: &ID3D11Resource) {
    plane_source_hook(plane, Some(eye), |_| Ok(resource.clone()));
}

/// Keep the resource `source` names for a pending snapshot that wants `plane`, on a frame it may be
/// taken on. Render thread; `source` runs with the engine's immediate context locked.
fn plane_hook(
    plane: Plane,
    source: impl FnOnce(&ID3D11DeviceContext) -> anyhow::Result<ID3D11Resource>,
) {
    plane_source_hook(plane, None, source);
}

/// [`plane_hook`] for `explicit_eye`'s texture alone when it is set, or for the eye being drawn
/// (both eyes side by side under single-pass) when it is not.
fn plane_source_hook(
    plane: Plane,
    explicit_eye: Option<usize>,
    source: impl FnOnce(&ID3D11DeviceContext) -> anyhow::Result<ID3D11Resource>,
) {
    if !wants_eyes() || !crate::testing::visual::ready() {
        return;
    }
    let Some(frame) = crate::harness::frame_identity() else {
        return;
    };
    let eye = explicit_eye.unwrap_or_else(jc3vr_view::stereo::draw_index);
    let Some(context) = EngineContext::get() else {
        return;
    };
    // The engine's context lock is taken before the state's, as the final-image hook does.
    context.with_lock(|ctx| {
        let mut state = STATE.lock();
        let State { pending, stash, .. } = &mut *state;
        let Some(pending) = pending.as_ref() else {
            return;
        };
        if !pending.request.planes.contains(&plane) {
            return;
        }
        if stash.frame != Some(frame) {
            stash.frame = Some(frame);
            stash
                .spare
                .extend(stash.planes.drain(..).map(|entry| entry.texture));
            stash.errors.clear();
        }
        if stash
            .planes
            .iter()
            .any(|entry| entry.plane == plane && entry.eye == eye)
        {
            return;
        }
        let reuse = stash.spare.pop();
        let copied = (|| {
            // SAFETY: the stage hooks run on the render thread with the engine's live device.
            let engine = unsafe { GraphicsEngine::get() }.context("graphics engine unavailable")?;
            let device =
                unsafe { engine.m_Device.as_ref() }.context("graphics device unavailable")?;
            let resource = source(ctx)?;
            // SAFETY: the context is locked and the resource is live.
            unsafe { PlaneTexture::copy(&device.m_Device, ctx, &resource, reuse) }
        })();
        match copied {
            Ok(texture) => stash.planes.push(StashEntry {
                plane,
                eye,
                one_eye: explicit_eye.is_some(),
                texture,
            }),
            Err(error) => stash.errors.push((plane, format!("{error:#}"))),
        }
    });
}

fn plane_of(stage: Stage) -> Option<Plane> {
    match stage {
        Stage::GeometryDepth => Some(Plane::Depth),
        Stage::GBuffer0 => Some(Plane::Albedo),
        Stage::GBuffer1 => Some(Plane::Normals),
        Stage::Velocity => Some(Plane::Velocity),
        Stage::PostResolve => Some(Plane::PostResolve),
        Stage::PreAtmosphere => Some(Plane::PreAtmosphere),
        Stage::PostAtmosphere => Some(Plane::PostAtmosphere),
        Stage::PostSun => Some(Plane::PostSun),
        Stage::MainColor => Some(Plane::MainColor),
        Stage::PreAa => Some(Plane::PreAa),
        Stage::PostAa => Some(Plane::PostAa),
        _ => None,
    }
}
