//! One-frame geometry and post-chain captures for the screenshot harness.

use std::{
    ffi::c_void,
    sync::atomic::{AtomicBool, Ordering},
};

mod lake_samples;
pub(crate) mod proxy;
pub(crate) mod ssr;
pub(crate) mod velocity;
pub(crate) use lake_samples::LakeSampleTargets;
mod lake_projection;
pub(crate) use lake_projection::{capture_producer_context, observe_producer_draw};
pub(crate) mod aa;
pub(crate) mod dof;
mod late_sky;
pub(crate) mod patch_owners;
pub(crate) use late_sky::{
    capture_before_fog_apply, capture_fog_generation, capture_fog_inputs, capture_late_sky,
    complete_late_sky,
};
mod readback;
mod record;
mod sun_inputs;
mod water_inputs;
use anyhow::{Context as _, bail};
use jc3gi::graphics_engine::{
    graphics_engine::GraphicsEngine, post_effects::PostEffectsManager, texture::Texture,
};
use jc3vr_view::stereo::{draw_index, engine_context::EngineContext};
use parking_lot::Mutex;
pub(crate) use sun_inputs::{
    capture_before_sun, complete_sun_inputs, complete_sun_treatment, fail_sun_treatment,
    record_sun_treatment,
};
pub(crate) use water_inputs::{
    WaterInputSlot, capture_water_inputs, complete_water_inputs, complete_water_treatment,
    record_water_treatment,
};
use windows::Win32::{
    Foundation::RECT,
    Graphics::Direct3D11::{D3D11_RASTERIZER_DESC, D3D11_VIEWPORT, ID3D11DeviceContext},
};

pub(crate) use crate::harness::stages::record::{
    Scissor, Source, SplitMean, Stage, StageArtifact, StageImage, StageRecord, SunInputMetadata,
    Viewport, WaterInputMetadata,
};
use crate::harness::{
    screenshot_wants_eyes,
    stages::readback::{
        format_byte_width, read_stage, read_texture, stage_image, staging_format, validate_desc,
    },
};

pub(crate) fn capture_prefix_depth(stage: Stage) {
    capture(stage, || {
        let ge =
            unsafe { GraphicsEngine::get() }.context("early depth: graphics engine unavailable")?;
        Ok(ge.m_MainDepthTexture)
    });
}

pub(crate) fn capture_near_patch(after: bool, tess: bool) {
    let (depth, albedo) = if tess && after {
        (Stage::AfterTessPatchDepth, Stage::AfterTessPatchAlbedo)
    } else if tess {
        (Stage::BeforeTessPatchDepth, Stage::BeforeTessPatchAlbedo)
    } else if after {
        (Stage::AfterNearPatchDepth, Stage::AfterNearPatchAlbedo)
    } else {
        (Stage::BeforeNearPatchDepth, Stage::BeforeNearPatchAlbedo)
    };
    capture_patch_planes(depth, albedo);
}

pub(crate) fn capture_patch_submission(after: bool) {
    if after {
        capture_patch_planes(Stage::AfterPatchDrawDepth, Stage::AfterPatchDrawAlbedo);
    } else {
        capture_patch_planes(Stage::BeforePatchDrawDepth, Stage::BeforePatchDrawAlbedo);
    }
}

fn capture_patch_planes(depth: Stage, albedo: Stage) {
    for stage in [depth, albedo] {
        capture(stage, || {
            let ge = unsafe { GraphicsEngine::get() }.context("graphics engine unavailable")?;
            Ok(if stage == depth {
                ge.m_MainDepthTexture
            } else {
                ge.m_GBufferTexture[0]
            })
        });
    }
}

pub(crate) fn capture_geometry() {
    for (stage, index) in [
        (Stage::GeometryDepth, None),
        (Stage::GBuffer0, Some(0)),
        (Stage::GBuffer1, Some(1)),
        (Stage::GBuffer2, Some(2)),
        (Stage::GBuffer3, Some(3)),
    ] {
        capture(stage, || {
            // SAFETY: the geometry range hook runs on the render thread with live textures.
            let ge = unsafe { GraphicsEngine::get() }.context("graphics engine unavailable")?;
            Ok(index.map_or(ge.m_MainDepthTexture, |i| ge.m_GBufferTexture[i]))
        });
    }
    capture(Stage::Velocity, || {
        // SAFETY: as above.
        let ge = unsafe { GraphicsEngine::get() }.context("graphics engine unavailable")?;
        Ok(ge.m_VelocityBufferTexture)
    });
}

pub(crate) fn capture_main_color() {
    capture_hdr(HdrStage::MainColor);
}

pub(crate) fn capture_before_atmosphere() {
    capture_hdr(HdrStage::PreAtmosphere);
}

pub(crate) fn capture_after_atmosphere() {
    capture_hdr(HdrStage::PostAtmosphere);
}

pub(crate) fn capture_after_resolve() {
    capture_hdr(HdrStage::PostResolve);
}

pub(crate) fn capture_after_sun() {
    capture_hdr(HdrStage::PostSun);
}

pub(crate) fn capture_water_before() {
    let (color, depth) = water_before_stages();
    capture_hdr(color);
    capture_water_depth(depth);
}

pub(crate) fn capture_water_after(eye: usize) {
    let Some((color, depth)) = water_after_stages(eye) else {
        return;
    };
    capture_hdr(color);
    capture_water_depth(depth);
}

pub(crate) fn capture_slot(stage: Stage, mgr: *mut c_void, slot: u32) {
    capture(stage, || {
        if mgr.is_null() {
            bail!("post-effects manager unavailable");
        }
        // SAFETY: the post-chain hook supplies the manager and its current result slot.
        Ok(unsafe {
            (mgr as *const *mut Texture)
                .add(slot as usize + PostEffectsManager::RESULT_TEXTURE_SLOT_BASE as usize)
                .read()
        })
    });
}

pub(crate) fn capture_texture(stage: Stage, texture: *mut Texture) {
    capture(stage, || Ok(texture));
}

pub(crate) fn take(frame: i64) -> (Vec<StageRecord>, Vec<StageImage>) {
    let mut state = STATE.lock();
    if state.frame != Some(frame) {
        return (Vec::new(), Vec::new());
    }
    state.frame = None;
    (
        std::mem::take(&mut state.records),
        std::mem::take(&mut state.images),
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HdrStage {
    MainColor,
    AfterApplyClouds,
    BeforeFogVolumeApply,
    AfterFogVolumeApply,
    PreAtmosphere,
    PostAtmosphere,
    PostResolve,
    PostSun,
    WaterBefore,
    WaterAfterLeft,
    WaterAfterRight,
}

impl HdrStage {
    pub(super) fn stage(self) -> Stage {
        match self {
            Self::MainColor => Stage::MainColor,
            Self::AfterApplyClouds => Stage::AfterApplyClouds,
            Self::BeforeFogVolumeApply => Stage::BeforeFogVolumeApply,
            Self::AfterFogVolumeApply => Stage::AfterFogVolumeApply,
            Self::PreAtmosphere => Stage::PreAtmosphere,
            Self::PostAtmosphere => Stage::PostAtmosphere,
            Self::PostResolve => Stage::PostResolve,
            Self::PostSun => Stage::PostSun,
            Self::WaterBefore => Stage::WaterBefore,
            Self::WaterAfterLeft => Stage::WaterAfterLeft,
            Self::WaterAfterRight => Stage::WaterAfterRight,
        }
    }
}

fn capture_hdr(stage: HdrStage) {
    capture(stage.stage(), || {
        // SAFETY: the render hook runs on the render thread with live engine textures.
        unsafe { GraphicsEngine::get() }
            .map(|ge| ge.m_MainColorBuffer)
            .context("MainColor unavailable")
    });
}

fn water_before_stages() -> (HdrStage, Stage) {
    (HdrStage::WaterBefore, Stage::WaterDepthBefore)
}

fn water_after_stages(eye: usize) -> Option<(HdrStage, Stage)> {
    match eye {
        0 => Some((HdrStage::WaterAfterLeft, Stage::WaterDepthAfterLeft)),
        1 => Some((HdrStage::WaterAfterRight, Stage::WaterDepthAfterRight)),
        _ => None,
    }
}

fn capture_water_depth(stage: Stage) {
    capture(stage, || {
        // SAFETY: the water hook runs on the render thread with live engine textures.
        let ge = unsafe { GraphicsEngine::get() }.context("graphics engine unavailable")?;
        Ok(ge.m_MainDepthTexture)
    });
}

#[derive(Default)]
pub(super) struct State {
    pub(super) frame: Option<i64>,
    pub(super) records: Vec<StageRecord>,
    pub(super) images: Vec<StageImage>,
}

pub(super) static STATE: Mutex<State> = Mutex::new(State {
    frame: None,
    records: Vec::new(),
    images: Vec::new(),
});

fn capture(stage: Stage, texture: impl Fn() -> anyhow::Result<*mut Texture>) {
    crate::harness::snapshot::stage_hook(stage, &texture);
    if !screenshot_wants_eyes() || !crate::testing::visual::ready() {
        return;
    }
    if GEOMETRY_ONLY.load(Ordering::Relaxed) && !GEOMETRY_STAGES.contains(&stage) {
        return;
    }
    let Some(frame) = jc3vr_view::vr::capture_views().map(|v| v.predicted_display_time_ns) else {
        return;
    };
    let eye = draw_index();
    let mut state = STATE.lock();
    if state.frame != Some(frame) {
        state.frame = Some(frame);
        state.records.clear();
        state.images.clear();
    }
    if state
        .records
        .iter()
        .any(|r| r.stage == stage && r.eye == eye)
    {
        return;
    }
    let mut record = empty_stage_record(frame, eye, stage);
    let result = (|| {
        let context = EngineContext::get().context("graphics context unavailable")?;
        context.with_lock(|ctx| {
            capture_raster_state(ctx, &mut record);
            let texture = texture()?;
            // SAFETY: supplied by a live render hook while the immediate context is locked.
            let texture = unsafe { texture.as_ref() }.context("stage texture unavailable")?;
            read_stage(ctx, texture, &mut record)
        })
    })();
    match result {
        Ok(artifact) => {
            let index = state.records.len();
            state.images.push(StageImage {
                record: index,
                artifact,
            });
        }
        Err(error) => record.error = Some(format!("screenshot stages: {error:#}")),
    }
    state.records.push(record);
}

/// Restrict the stages every capture writes to [`GEOMETRY_STAGES`], for a configuration that asks
/// for light captures (a large eye size makes every stage image tens of megabytes).
pub(crate) fn set_geometry_only(only: bool) {
    GEOMETRY_ONLY.store(only, Ordering::Relaxed);
}

/// Whether [`set_geometry_only`] is in force.
static GEOMETRY_ONLY: AtomicBool = AtomicBool::new(false);

/// The stages a geometry-only capture writes.
const GEOMETRY_STAGES: [Stage; 4] = [
    Stage::GeometryDepth,
    Stage::GBuffer0,
    Stage::GBuffer1,
    Stage::Velocity,
];

pub(crate) fn record_camera_submission(eye: usize, secondary: bool) {
    if let Some(frame) = jc3vr_view::vr::capture_views().map(|v| v.predicted_display_time_ns) {
        let mut state = STATE.lock();
        if state.frame == Some(frame) {
            state.records.push(empty_stage_record(
                frame,
                eye,
                if secondary {
                    Stage::SecondCameraSubmission
                } else {
                    Stage::DomainCameraSubmission
                },
            ));
        }
    }
}

fn empty_stage_record(frame: i64, eye: usize, stage: Stage) -> StageRecord {
    StageRecord {
        frame,
        stage,
        eye,
        source: None,
        viewports: Vec::new(),
        scissors: Vec::new(),
        scissor_enabled: None,
        means: None,
        png: None,
        raw: None,
        error: None,
        water_input: None,
        velocity: None,
        aa: None,
        sun_input: None,
    }
}

pub(super) fn capture_raster_state(ctx: &ID3D11DeviceContext, record: &mut StageRecord) {
    // SAFETY: the immediate context is locked; each count matches its writable array.
    unsafe {
        let mut count = 0;
        ctx.RSGetViewports(&mut count, None);
        let mut slots = vec![D3D11_VIEWPORT::default(); count as usize];
        if count > 0 {
            ctx.RSGetViewports(&mut count, Some(slots.as_mut_ptr()));
        }
        record.viewports = slots
            .into_iter()
            .take(count as usize)
            .map(|v| Viewport {
                x: v.TopLeftX,
                y: v.TopLeftY,
                width: v.Width,
                height: v.Height,
                min_depth: v.MinDepth,
                max_depth: v.MaxDepth,
            })
            .collect();
        ctx.RSGetScissorRects(&mut count, None);
        let mut slots = vec![RECT::default(); count as usize];
        if count > 0 {
            ctx.RSGetScissorRects(&mut count, Some(slots.as_mut_ptr()));
        }
        record.scissors = slots
            .into_iter()
            .take(count as usize)
            .map(|r| Scissor {
                left: r.left,
                top: r.top,
                right: r.right,
                bottom: r.bottom,
            })
            .collect();
        if let Ok(state) = ctx.RSGetState() {
            let mut desc = D3D11_RASTERIZER_DESC::default();
            state.GetDesc(&mut desc);
            record.scissor_enabled = Some(desc.ScissorEnable.as_bool());
        } else {
            // The D3D11 default rasterizer disables scissoring.
            record.scissor_enabled = Some(false);
        }
    }
}

#[cfg(test)]
mod tests;
