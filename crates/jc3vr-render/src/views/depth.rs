//! The distance of every pixel of the view being drawn from its camera, which the view's own effects read
//! in place of the scene's depth.

use anyhow::Context as _;
use jc3gi::graphics_engine::graphics_engine::GraphicsEngine;
use jc3vr_view::stereo::extra_view::ExtraView;
use parking_lot::Mutex;
use windows::Win32::Graphics::{
    Direct3D11::{ID3D11DeviceContext, ID3D11PixelShader, ID3D11ShaderResourceView},
    Dxgi::Common::DXGI_FORMAT_R32_FLOAT,
};

use crate::views::gpu::{Constants, Image, ImageDesc, Kit, Quad, Sampling};

/// Forget the last view's distances. At the start of each walk.
pub(super) fn begin() {
    STATE.lock().drawn = false;
}

/// The distance along the camera's axis of every pixel of `view`, metres, with its smaller levels. Drawn
/// for the first that asks in a walk, once the scene's depth is.
///
/// # Safety
///
/// As for [`Kit::draw`], with `engine` the live engine.
pub(super) unsafe fn of(
    ctx: &ID3D11DeviceContext,
    engine: &GraphicsEngine,
    view: &ExtraView,
) -> anyhow::Result<ID3D11ShaderResourceView> {
    let mut state = STATE.lock();
    let state = &mut *state;
    if state.pipeline.is_none() {
        // SAFETY: the context belongs to the live device.
        let kit = Kit::new(&unsafe { ctx.GetDevice() }.context("views: no device")?)?;
        state.pipeline = Some(Pipeline {
            shader: kit.pixel_shader(DEPTH_DXBC)?,
            constants: Constants::new(kit.device())?,
            kit,
        });
    }
    let pipeline = state.pipeline.as_ref().context("views: no pipeline")?;
    let image = Image::fitted(
        &mut state.image,
        pipeline.kit.device(),
        ImageDesc {
            size: view.size,
            format: DXGI_FORMAT_R32_FLOAT,
            levels: true,
        },
    )?;
    if !std::mem::replace(&mut state.drawn, true) {
        // SAFETY: per this function's contract; the engine's textures live for the process.
        unsafe {
            let depth = engine
                .m_MainDepthTexture
                .as_ref()
                .context("views: the scene has no depth")?;
            let constants = DepthConstants::new(view.near, view.far);
            pipeline.kit.draw(
                ctx,
                &Quad {
                    shader: &pipeline.shader,
                    target: &image.target,
                    also: None,
                    size: view.size,
                    constants: &[pipeline.constants.upload(ctx, &constants)],
                    textures: &[Some(depth.m_SRV.clone())],
                    sampling: Sampling::Point,
                    blend: None,
                },
            );
            ctx.GenerateMips(&image.shader_view);
        }
    }
    Ok(image.shader_view.clone())
}

/// Release the target and the shader, for eject.
pub(super) fn release() {
    *STATE.lock() = State::NEW;
}

/// What turns a reverse-Z depth between two planes back into a distance: one over the depth times `scale`,
/// plus `bias`.
#[repr(C)]
#[derive(Clone, Copy)]
pub(super) struct DepthConstants {
    pub(super) scale: f32,
    pub(super) bias: f32,
    padding: [f32; 2],
}

impl DepthConstants {
    pub(super) fn new(near: f32, far: f32) -> Self {
        Self {
            scale: near.recip() - far.recip(),
            bias: far.recip(),
            padding: [0.0; 2],
        }
    }
}

struct State {
    pipeline: Option<Pipeline>,
    image: Option<Image>,
    /// Whether the image is of the view being drawn.
    drawn: bool,
}

impl State {
    const NEW: Self = Self {
        pipeline: None,
        image: None,
        drawn: false,
    };
}

struct Pipeline {
    kit: Kit,
    shader: ID3D11PixelShader,
    constants: Constants<DepthConstants>,
}

static STATE: Mutex<State> = Mutex::new(State::NEW);

const DEPTH_DXBC: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/shaders/view_depth_ps.dxbc"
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
