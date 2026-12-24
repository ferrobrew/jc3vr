//! The upsample of an extra view's volumetric fog.
//!
//! The engine draws the fog of a view at a low resolution, into the view's corner of its target, and later
//! adds the upsampled fog to the scene (the fog volume detour). Its own upsample between the two covers the
//! whole target, and blends the target's far edges into its first rows and columns, which are the view's.
//! This runs in its place.

use anyhow::Context as _;
use jc3gi::graphics_engine::{
    graphics_engine::GraphicsEngine, render_block::RenderBlockTypeFogVolume,
};
use jc3vr_view::stereo::{
    engine_context::EngineContext,
    extra_view::{self, ExtraView},
};
use parking_lot::Mutex;
use windows::Win32::Graphics::Direct3D11::{ID3D11DeviceContext, ID3D11PixelShader};

use crate::views::{
    depth,
    gpu::{Constants, Kit, Quad, Sampling, Scope},
};

/// Upsample the fog of the view this thread draws, in the place of the engine's pass.
///
/// # Safety
///
/// Draw thread, inside a walk, with `engine` the live engine.
pub(super) unsafe fn draw(engine: &GraphicsEngine) {
    let (Some(view), Some(d3d)) = (extra_view::current(), EngineContext::get()) else {
        return;
    };
    // SAFETY: the block type lives for the process.
    let Some(fog) = (unsafe { RenderBlockTypeFogVolume::get() }).filter(|fog| fog.m_Enabled) else {
        return;
    };
    let mut state = STATE.lock();
    if state.failed {
        return;
    }
    // SAFETY: the immediate context under the engine's mutex, and per this function's contract.
    if let Err(error) = d3d.with_lock(|ctx| unsafe { state.draw(ctx, engine, fog, &view) }) {
        state.failed = true;
        tracing::error!("views: the views' fog is not upsampled this session: {error:#}");
    }
}

/// Release the shader, for eject.
pub(super) fn release() {
    *STATE.lock() = State::NEW;
}

struct State {
    pipeline: Option<Pipeline>,
    failed: bool,
}

impl State {
    const NEW: Self = Self {
        pipeline: None,
        failed: false,
    };

    /// # Safety
    ///
    /// As for [`draw`], with `ctx` the caller-locked immediate context.
    unsafe fn draw(
        &mut self,
        ctx: &ID3D11DeviceContext,
        engine: &GraphicsEngine,
        fog: &RenderBlockTypeFogVolume,
        view: &ExtraView,
    ) -> anyhow::Result<()> {
        if self.pipeline.is_none() {
            // SAFETY: the context belongs to the live device.
            let kit = Kit::new(&unsafe { ctx.GetDevice() }.context("views: no device")?)?;
            self.pipeline = Some(Pipeline {
                shader: kit.pixel_shader(UPSAMPLE_DXBC)?,
                constants: Constants::new(kit.device())?,
                kit,
            });
        }
        let pipeline = self.pipeline.as_ref().context("views: no pipeline")?;
        // SAFETY: the block type's textures live until the engine is resized, which no draw overlaps.
        let (generated, upsampled) = unsafe {
            fog.m_GeneratedTexture
                .as_ref()
                .zip(fog.m_UpsampledTexture.as_ref())
        }
        .context("views: the fog has no targets")?;
        let corner = |[width, height]: [u16; 2]| -> [f32; 2] {
            let target = [f32::from(width), f32::from(height)];
            std::array::from_fn(|axis| {
                target[axis] * view.size[axis] as f32 / view.target[axis] as f32
            })
        };
        let size = corner([generated.m_Width, generated.m_Height]);
        let constants = UpsampleConstants {
            last: size.map(|side| side.ceil() as i32 - 1),
            size,
            sharpness: fog.m_EdgeSharpness,
            padding: [0.0; 3],
        };
        // SAFETY: per this function's contract; every bound object is live.
        unsafe {
            let _scope = Scope::enter(ctx);
            let distance = depth::of(ctx, engine, view)?;
            pipeline.kit.draw(
                ctx,
                &Quad {
                    shader: &pipeline.shader,
                    target: &upsampled.m_RTV,
                    also: None,
                    size: corner([upsampled.m_Width, upsampled.m_Height])
                        .map(|side| side.ceil() as u32),
                    constants: &[pipeline.constants.upload(ctx, &constants)],
                    textures: &[Some(generated.m_SRV.clone()), Some(distance)],
                    sampling: Sampling::Point,
                    blend: None,
                },
            );
        }
        Ok(())
    }
}

/// The constants of `view_fog_upsample_ps.hlsl`.
#[repr(C)]
#[derive(Clone, Copy)]
struct UpsampleConstants {
    last: [i32; 2],
    size: [f32; 2],
    sharpness: f32,
    padding: [f32; 3],
}

struct Pipeline {
    kit: Kit,
    shader: ID3D11PixelShader,
    constants: Constants<UpsampleConstants>,
}

static STATE: Mutex<State> = Mutex::new(State::NEW);

const UPSAMPLE_DXBC: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/shaders/view_fog_upsample_ps.dxbc"
));
