//! The draw of an enclosed cabin's camera screen: the picture of the cabin's own [view](crate::views) on
//! its dashboard, for each eye.
//!
//! It goes onto the eye's final image, as a lit screen that the scene's exposure does not dim, before the
//! overlay and the panels, and under whatever the scene has before it: a hand, or the steering wheel. A
//! screen right before the eyes is a window instead: each eye sees through it what lies the way it looks,
//! so that the two agree on a picture far away.
//!
//! The picture is the last frame's, since the view is drawn after the eyes, and no older than the seat:
//! until the first one is there, the dashboard shows the art it is modelled with.

use anyhow::Context as _;
use jc3gi::graphics_engine::{
    device::Device,
    graphics_engine::{GraphicsEngine, get_render_frame_counters},
    texture::Texture,
};
use jc3vr_view::{
    controllers::cabin_screen::{CabinScreen, VIEW, placed},
    views::{ViewCamera, image},
};
use parking_lot::Mutex;
use windows::{
    Win32::Graphics::Direct3D11::{
        D3D11_VIEWPORT, ID3D11Buffer, ID3D11Device, ID3D11DeviceContext, ID3D11PixelShader,
        ID3D11Resource, ID3D11ShaderResourceView, ID3D11VertexShader,
    },
    core::Interface as _,
};

use crate::{
    controllers::{
        draw_state::DrawStateGuard,
        overlay::{view, view::EyeView},
        quad::{QuadPipeline, TargetView, constant_buffer, upload},
    },
    stereo::single_pass::create_own_shader,
    tuning::RENDER,
    views::config::VIEWS_CONFIG,
};

/// Release the pipeline, for eject: it holds a view of the engine's back buffer.
pub fn release_on_eject() {
    *STATE.lock() = State::new();
}

/// Draw the cabin's screen onto `target` for `eye`, when the frame has one. Called under the engine's
/// context lock while the depth is still the eyes' scene's, with `target` the dispatch's final back buffer;
/// under the collapse, the caller has selected the eye with `set_collapse_ui_eye`.
pub fn draw(context: &ID3D11DeviceContext, device: &Device, target: &Texture, eye: usize) {
    let mut state = STATE.lock();
    let Some(screen) = placed().filter(|_| VIEWS_CONFIG.query(|config| config.enabled)) else {
        state.since = None;
        return;
    };
    if state.failed || jc3vr_core::clean_view::hides_everything() {
        return;
    }
    // SAFETY: the counters live for the process, and stand still while a dispatch draws.
    let frame = unsafe { get_render_frame_counters() }.m_FrameIndex;
    let since = *state.since.get_or_insert(frame);
    // An image from before the seat is of another cabin's camera, and one that is no longer renewed would
    // show a road that stands still.
    let oldest = RENDER
        .get()
        .views
        .history_frames
        .min(frame.wrapping_sub(since));
    let Some(picture) = image(VIEW).filter(|image| frame.wrapping_sub(image.frame) <= oldest)
    else {
        return;
    };
    // SAFETY: the engine singleton and its main depth texture are live while the engine renders.
    let depth = unsafe { GraphicsEngine::get().and_then(|g| g.m_MainDepthTexture.as_ref()) };
    let Some(depth) = depth.filter(|depth| !depth.m_SRV.as_raw().is_null()) else {
        return;
    };
    let Some((view, viewport)) = view::current(eye) else {
        return;
    };
    let size =
        |texture: &Texture| [texture.m_Width, texture.m_Height].map(|side| f32::from(side.max(1)));
    let pass = Pass {
        target: &target.m_Texture,
        viewport: viewport.unwrap_or(D3D11_VIEWPORT {
            TopLeftX: 0.0,
            TopLeftY: 0.0,
            Width: f32::from(target.m_Width),
            Height: f32::from(target.m_Height),
            MinDepth: 0.0,
            MaxDepth: 1.0,
        }),
        constants: constants(
            &screen,
            &view,
            &picture.camera,
            size(target),
            size(depth),
            RENDER.get().cabin_screen.depth_tolerance_m,
        ),
        picture: picture.shader_view,
        depth: depth.m_SRV.clone(),
    };
    if let Err(error) = state.draw(&device.m_Device, context, pass) {
        state.failed = true;
        tracing::error!(target: "views", "cabin screen: not drawn: {error:#}");
    }
}

/// The constants of the shaders' `cbuffer Screen`.
#[repr(C)]
#[derive(Debug, Copy, Clone, PartialEq)]
struct Constants {
    /// The eye's view-projection of a position relative to it.
    view_projection: [f32; 16],
    /// The picture's camera's view-projection of a position relative to it.
    picture_view_projection: [f32; 16],
    centre_from_eye: [f32; 3],
    brightness: f32,
    /// To the middle of the frame's right edge, and of its top edge.
    right: [f32; 3],
    /// How much nearer than the screen the scene must be to cover it, metres.
    depth_tolerance: f32,
    up: [f32; 3],
    /// 1 for a window, 0 for a flat picture.
    window: f32,
    /// Depth texels per target pixel.
    depth_scale: [f32; 2],
    /// The eye's projection's z row, from which the depth's view distance follows.
    depth_z_row: [f32; 2],
    /// The last depth texel.
    depth_max: [f32; 2],
    /// The share of the framed screen that is the picture, across and down.
    picture: [f32; 2],
}

/// The constants of `screen` as `eye` sees it, showing what `camera` saw, on a target and through a depth of
/// these sizes.
fn constants(
    screen: &CabinScreen,
    eye: &EyeView,
    camera: &ViewCamera,
    target: [f32; 2],
    depth: [f32; 2],
    depth_tolerance: f32,
) -> Constants {
    let half = [screen.right, screen.up].map(|half| half.length().max(f32::MIN_POSITIVE));
    let framed = half.map(|half| (half + screen.frame_m) / half);
    Constants {
        view_projection: eye.offset_view_projection.to_cols_array(),
        picture_view_projection: camera.offset_view_projection().to_cols_array(),
        centre_from_eye: (screen.centre - eye.position).to_array(),
        brightness: screen.brightness,
        right: (screen.right * framed[0]).to_array(),
        depth_tolerance: depth_tolerance + screen.sunk_m,
        up: (screen.up * framed[1]).to_array(),
        window: f32::from(u8::from(screen.window)),
        depth_scale: [depth[0] / target[0], depth[1] / target[1]],
        depth_z_row: eye.z_row().into(),
        depth_max: depth.map(|side| side - 1.0),
        picture: framed.map(f32::recip),
    }
}

/// One eye's draw.
struct Pass<'a> {
    target: &'a ID3D11Resource,
    viewport: D3D11_VIEWPORT,
    constants: Constants,
    picture: ID3D11ShaderResourceView,
    depth: ID3D11ShaderResourceView,
}

struct State {
    pipeline: Option<Pipeline>,
    target: TargetView,
    /// Set when the screen could not be drawn, so that it is not tried again every frame.
    failed: bool,
    /// The engine's index of the frame the cabin's screen first came up on, while there is one.
    since: Option<u32>,
}

impl State {
    const fn new() -> Self {
        Self {
            pipeline: None,
            target: TargetView::new(),
            failed: false,
            since: None,
        }
    }

    /// Draw one eye's screen. The caller must hold the engine context mutex.
    fn draw(
        &mut self,
        d3d: &ID3D11Device,
        context: &ID3D11DeviceContext,
        pass: Pass<'_>,
    ) -> anyhow::Result<()> {
        if self.pipeline.is_none() {
            self.pipeline = Some(Pipeline::new(d3d)?);
        }
        let Some(pipeline) = &self.pipeline else {
            return Ok(());
        };
        let target = self.target.of(d3d, pass.target)?;
        // SAFETY: every bound object is ours or the engine's live resources; the context is the
        // caller-locked immediate context, and the saved state is restored before returning.
        unsafe {
            upload(context, &pipeline.constants, &pass.constants)?;

            let _state = DrawStateGuard::capture(context);
            // The target first: it takes the scene's depth off the output, so it can be read.
            context.OMSetRenderTargets(Some(&[Some(target)]), None);
            context.OMSetBlendState(&pipeline.quad.blend, None, 0xffff_ffff);
            pipeline.quad.bind(context, &pass.viewport);
            let constants = [Some(pipeline.constants.clone())];
            context.VSSetShader(&pipeline.vertex_shader, None);
            context.VSSetConstantBuffers(0, Some(&constants));
            context.PSSetShader(&pipeline.pixel_shader, None);
            context.PSSetConstantBuffers(0, Some(&constants));
            context.PSSetShaderResources(0, Some(&[Some(pass.picture), Some(pass.depth)]));
            context.PSSetSamplers(0, Some(&[Some(pipeline.quad.sampler.clone())]));

            context.Draw(4, 0);

            context.PSSetShaderResources(0, Some(&[None, None]));
        }
        Ok(())
    }
}

static STATE: Mutex<State> = Mutex::new(State::new());

struct Pipeline {
    quad: QuadPipeline,
    vertex_shader: ID3D11VertexShader,
    pixel_shader: ID3D11PixelShader,
    constants: ID3D11Buffer,
}

impl Pipeline {
    fn new(d3d: &ID3D11Device) -> anyhow::Result<Self> {
        let (mut vertex_shader, mut pixel_shader) = (None, None);
        // SAFETY: `d3d` is the live engine device, and both are whole compiled shaders.
        unsafe {
            create_own_shader(|| {
                d3d.CreateVertexShader(VERTEX_DXBC, None, Some(&mut vertex_shader))
            })
            .context("cabin screen: creating the vertex shader")?;
            d3d.CreatePixelShader(PIXEL_DXBC, None, Some(&mut pixel_shader))
                .context("cabin screen: creating the pixel shader")?;
        }
        Ok(Self {
            quad: QuadPipeline::new(d3d)?,
            vertex_shader: vertex_shader.context("cabin screen: no vertex shader was created")?,
            pixel_shader: pixel_shader.context("cabin screen: no pixel shader was created")?,
            constants: constant_buffer::<Constants>(d3d)?,
        })
    }
}

/// The committed, precompiled shaders (entry point `main`).
const VERTEX_DXBC: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/shaders/cabin_screen_vs.dxbc"
));
const PIXEL_DXBC: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/shaders/cabin_screen_ps.dxbc"
));

#[cfg(test)]
mod tests {
    use glam::{Mat4, Vec3};
    use jc3vr_view::views::Pose;

    use super::*;

    #[test]
    fn the_constants_fill_whole_registers() {
        assert_eq!(size_of::<Constants>(), 208);
    }

    /// The depth is read where the pixel is, whichever of the two targets is the larger.
    #[test]
    fn a_pixel_finds_its_depth_at_another_size() {
        let screen = CabinScreen {
            centre: Vec3::new(1.0, 2.0, -3.0),
            right: Vec3::X,
            up: Vec3::Y * 0.5,
            frame_m: 0.25,
            window: true,
            sunk_m: 0.1,
            brightness: 1.0,
        };
        let camera = ViewCamera {
            pose: Pose::IDENTITY,
            projection: Mat4::IDENTITY,
        };
        let eye = EyeView {
            position: Vec3::new(1.0, 2.0, 0.0),
            offset_view_projection: Mat4::IDENTITY,
            projection: Mat4::IDENTITY,
        };
        let sizes = [[2000.0, 1000.0], [1000.0, 500.0]];
        let constants = constants(&screen, &eye, &camera, sizes[0], sizes[1], 0.01);
        assert_eq!(constants.centre_from_eye, [0.0, 0.0, -3.0]);
        assert_eq!(constants.depth_scale, [0.5, 0.5]);
        assert_eq!(constants.depth_max, [999.0, 499.0]);
        // The frame is as wide on every side of a screen that is not square.
        assert_eq!(constants.right, [1.25, 0.0, 0.0]);
        assert_eq!(constants.up, [0.0, 0.75, 0.0]);
        assert_eq!(constants.picture, [0.8, 0.5 / 0.75]);
    }
}
