//! An extra view's ambient occlusion.
//!
//! The engine's own pass draws through targets of the eyes' size with a history of the eyes, so a view
//! leaves it out and this runs in its place: the same method with the game's own settings, read from the
//! pass ([`SSAOPass::m_SSAOParams`]), over targets of the view's size. It gathers at half the view's
//! resolution as the engine does at half the eyes', blurs, and multiplies the result into the alpha the
//! engine's composite writes, where the lighting looks for it. The occlusion the game places under and
//! around models is drawn for a view already, and joins in the same step.
//!
//! The depth is kept for the view's other effects ([`depth`]).

use anyhow::Context as _;
use glam::{Mat3, Vec3};
use jc3gi::graphics_engine::{
    graphics_engine::GraphicsEngine, render_block::RenderBlockTypeSSAO, ssao::SSAOParams,
};
use jc3vr_view::stereo::{
    engine_context::EngineContext,
    extra_view::{self, ExtraView},
};
use parking_lot::Mutex;
use windows::Win32::Graphics::{
    Direct3D11::{
        D3D11_BLEND_SRC_ALPHA, D3D11_BLEND_ZERO, D3D11_COLOR_WRITE_ENABLE_ALPHA, ID3D11BlendState,
        ID3D11DeviceContext, ID3D11PixelShader, ID3D11ShaderResourceView,
    },
    Dxgi::Common::{DXGI_FORMAT_R32_FLOAT, DXGI_FORMAT_R32G32_FLOAT},
};

use crate::{
    hooks::graphics_engine::ssao::ssao_pass,
    views::gpu::{Constants, Image, ImageDesc, Kit, Quad, Sampling, Scope},
};

/// Draw the occlusion of the view this thread draws, in the place of the engine's pass.
///
/// # Safety
///
/// Draw thread, inside a walk, with `engine` the live engine.
pub(super) unsafe fn draw(engine: &GraphicsEngine) {
    let (Some(view), Some(d3d)) = (extra_view::current(), EngineContext::get()) else {
        return;
    };
    let mut state = STATE.lock();
    if state.failed {
        return;
    }
    // SAFETY: the immediate context under the engine's mutex, and per this function's contract.
    if let Err(error) = d3d.with_lock(|ctx| unsafe { state.draw(ctx, engine, &view) }) {
        state.failed = true;
        tracing::error!("views: no ambient occlusion in the views this session: {error:#}");
    }
}

/// The distance from the camera of every pixel of the view last drawn here, metres, with its smaller
/// levels.
pub(super) fn depth() -> Option<ID3D11ShaderResourceView> {
    let state = STATE.lock();
    Some(state.depth.as_ref()?.shader_view.clone())
}

/// Release the targets and the shaders, for eject.
pub(super) fn release() {
    *STATE.lock() = State::NEW;
}

struct State {
    pipeline: Option<Pipeline>,
    depth: Option<Image>,
    /// The occlusion and the depth it was gathered at, and the blur's other target.
    occlusion: [Option<Image>; 2],
    failed: bool,
}

impl State {
    const NEW: Self = Self {
        pipeline: None,
        depth: None,
        occlusion: [None, None],
        failed: false,
    };

    /// # Safety
    ///
    /// As for [`draw`], with `ctx` the caller-locked immediate context.
    unsafe fn draw(
        &mut self,
        ctx: &ID3D11DeviceContext,
        engine: &GraphicsEngine,
        view: &ExtraView,
    ) -> anyhow::Result<()> {
        // SAFETY: the pass, its block type, and the engine's textures live for the process.
        let (pass, scene_depth, normals, volumes, composite) = unsafe {
            let Some(pass) = ssao_pass().as_ref().filter(|pass| pass.m_EnableSSAO) else {
                return Ok(());
            };
            let composite = RenderBlockTypeSSAO::get()
                .and_then(|block| block.m_FinalRenderSetup.as_ref())
                .and_then(|setup| setup.m_ColorTextures[0].as_ref())
                .context("views: the ambient occlusion has no target")?;
            (
                pass,
                engine
                    .m_MainDepthTexture
                    .as_ref()
                    .context("views: the scene has no depth")?,
                pass.m_NormalBuffer
                    .as_ref()
                    .context("views: the scene has no normals")?,
                engine
                    .m_AOVolumeTexture
                    .as_ref()
                    .context("views: the scene has no occlusion volumes")?,
                composite,
            )
        };
        if self.pipeline.is_none() {
            // SAFETY: the context belongs to the live device.
            let device = unsafe { ctx.GetDevice() }.context("views: no device")?;
            self.pipeline = Some(Pipeline::new(&device)?);
        }
        let pipeline = self.pipeline.as_ref().context("views: no pipeline")?;
        let kit = &pipeline.kit;
        let half = view.size.map(|side| side.div_ceil(2));
        let depth = Image::fitted(
            &mut self.depth,
            kit.device(),
            ImageDesc {
                size: view.size,
                format: DXGI_FORMAT_R32_FLOAT,
                levels: true,
            },
        )?;
        let [first, second] = &mut self.occlusion;
        let desc = ImageDesc {
            size: half,
            format: DXGI_FORMAT_R32G32_FLOAT,
            levels: false,
        };
        let first = Image::fitted(first, kit.device(), desc)?;
        let second = Image::fitted(second, kit.device(), desc)?;

        // SAFETY: per this function's contract; every bound object is live.
        unsafe {
            let _scope = Scope::enter(ctx);
            kit.draw(
                ctx,
                &Quad {
                    shader: &pipeline.depth_shader,
                    target: &depth.target,
                    size: view.size,
                    constants: &[pipeline
                        .depth_constants
                        .upload(ctx, &DepthConstants::new(view.near, view.far))],
                    textures: &[Some(scene_depth.m_SRV.clone())],
                    sampling: Sampling::Point,
                    blend: None,
                },
            );
            ctx.GenerateMips(&depth.shader_view);
            kit.draw(
                ctx,
                &Quad {
                    shader: &pipeline.gather_shader,
                    target: &first.target,
                    size: half,
                    constants: &[pipeline
                        .gather_constants
                        .upload(ctx, &GatherConstants::new(view, &pass.m_SSAOParams))],
                    textures: &[Some(depth.shader_view.clone()), Some(normals.m_SRV.clone())],
                    sampling: Sampling::Point,
                    blend: None,
                },
            );
            for (from, to, across) in [(first, second, [0.0, 1.0]), (second, first, [1.0, 0.0])] {
                let constants = BlurConstants::new(half, across, &pass.m_SSAOParams);
                kit.draw(
                    ctx,
                    &Quad {
                        shader: &pipeline.blur_shader,
                        target: &to.target,
                        size: half,
                        constants: &[pipeline.blur_constants.upload(ctx, &constants)],
                        textures: &[Some(from.shader_view.clone())],
                        sampling: Sampling::Point,
                        blend: None,
                    },
                );
            }
            kit.draw(
                ctx,
                &Quad {
                    shader: &pipeline.apply_shader,
                    target: &composite.m_RTV,
                    size: view.size,
                    constants: &[pipeline.apply_constants.upload(
                        ctx,
                        &[
                            view.size[0] as f32 / view.target[0] as f32,
                            view.size[1] as f32 / view.target[1] as f32,
                            0.0,
                            0.0,
                        ],
                    )],
                    textures: &[Some(first.shader_view.clone()), Some(volumes.m_SRV.clone())],
                    sampling: Sampling::Linear,
                    blend: Some(&pipeline.onto_alpha),
                },
            );
        }
        Ok(())
    }
}

/// The constants of `view_depth_ps.hlsl`.
#[repr(C)]
#[derive(Clone, Copy)]
struct DepthConstants {
    scale: f32,
    bias: f32,
    padding: [f32; 2],
}

impl DepthConstants {
    /// The distance behind a reverse-Z depth between the planes `near` and `far`.
    fn new(near: f32, far: f32) -> Self {
        Self {
            scale: near.recip() - far.recip(),
            bias: far.recip(),
            padding: [0.0; 2],
        }
    }
}

/// The constants of `view_occlusion_ps.hlsl`.
#[repr(C)]
#[derive(Clone, Copy)]
struct GatherConstants {
    tangent: [f32; 2],
    spread: f32,
    range: f32,
    near: [f32; 4],
    far: [f32; 4],
    right: [f32; 4],
    up: [f32; 4],
    forward: [f32; 4],
    size: [f32; 2],
    padding: [f32; 2],
}

impl GatherConstants {
    fn new(view: &ExtraView, params: &SSAOParams) -> Self {
        let tangent = [
            view.projection.x_axis.x.recip(),
            view.projection.y_axis.y.recip(),
        ];
        let axes = Mat3::from_mat4(view.world);
        let row = |axis: Vec3| axis.extend(0.0).to_array();
        Self {
            tangent,
            spread: 0.5 / (2.0 * tangent[1].atan()),
            range: params.m_Range,
            near: [
                params.m_RadiusNear,
                params.m_PowerNear,
                params.m_BiasFactorNear,
                params.m_OcclusionFalloff,
            ],
            far: [
                params.m_RadiusFar,
                params.m_PowerFar,
                params.m_BiasFactorFar,
                0.0,
            ],
            right: row(axes.x_axis),
            up: row(axes.y_axis),
            forward: row(-axes.z_axis),
            size: view.size.map(|side| side as f32),
            padding: [0.0; 2],
        }
    }
}

/// The constants of `view_occlusion_blur_ps.hlsl`.
#[repr(C)]
#[derive(Clone, Copy)]
struct BlurConstants {
    step: [f32; 2],
    sharpness: f32,
    padding: f32,
}

impl BlurConstants {
    /// The engine's scale on [`SSAOParams::m_EdgeSharpness`].
    const SHARPNESS_SCALE: f32 = 2000.0;

    fn new(size: [u32; 2], across: [f32; 2], params: &SSAOParams) -> Self {
        Self {
            step: std::array::from_fn(|axis| {
                across[axis] * params.m_BlurAmount / size[axis] as f32
            }),
            sharpness: params.m_EdgeSharpness * Self::SHARPNESS_SCALE,
            padding: 0.0,
        }
    }
}

struct Pipeline {
    kit: Kit,
    depth_shader: ID3D11PixelShader,
    gather_shader: ID3D11PixelShader,
    blur_shader: ID3D11PixelShader,
    apply_shader: ID3D11PixelShader,
    depth_constants: Constants<DepthConstants>,
    gather_constants: Constants<GatherConstants>,
    blur_constants: Constants<BlurConstants>,
    apply_constants: Constants<[f32; 4]>,
    /// Multiplies what the shader returns onto the target's alpha, and leaves its colour alone.
    onto_alpha: ID3D11BlendState,
}

impl Pipeline {
    fn new(device: &windows::Win32::Graphics::Direct3D11::ID3D11Device) -> anyhow::Result<Self> {
        let kit = Kit::new(device)?;
        Ok(Self {
            depth_shader: kit.pixel_shader(DEPTH_DXBC)?,
            gather_shader: kit.pixel_shader(GATHER_DXBC)?,
            blur_shader: kit.pixel_shader(BLUR_DXBC)?,
            apply_shader: kit.pixel_shader(APPLY_DXBC)?,
            depth_constants: Constants::new(device)?,
            gather_constants: Constants::new(device)?,
            blur_constants: Constants::new(device)?,
            apply_constants: Constants::new(device)?,
            onto_alpha: kit.blend(
                D3D11_BLEND_ZERO,
                D3D11_BLEND_SRC_ALPHA,
                D3D11_COLOR_WRITE_ENABLE_ALPHA.0 as u8,
            )?,
            kit,
        })
    }
}

static STATE: Mutex<State> = Mutex::new(State::NEW);

const DEPTH_DXBC: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/shaders/view_depth_ps.dxbc"
));
const GATHER_DXBC: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/shaders/view_occlusion_ps.dxbc"
));
const BLUR_DXBC: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/shaders/view_occlusion_blur_ps.dxbc"
));
const APPLY_DXBC: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/shaders/view_occlusion_apply_ps.dxbc"
));

#[cfg(test)]
mod tests {
    use test_case::test_case;

    use super::*;

    /// The reverse-Z depth the engine's projection gives a point turns back into its distance.
    #[test_case(0.1)]
    #[test_case(25.0)]
    #[test_case(9_000.0)]
    fn a_depth_turns_back_into_its_distance(distance: f32) {
        let (near, far) = (0.1_f64, 10_000.0_f64);
        let stored = near * (far - f64::from(distance)) / (f64::from(distance) * (far - near));
        let constants = DepthConstants::new(near as f32, far as f32);
        let back = 1.0 / (stored * f64::from(constants.scale) + f64::from(constants.bias));
        assert!((back / f64::from(distance) - 1.0).abs() < 1e-3, "{back}");
    }
}
