//! The draw of an enclosed cabin's camera screen: the picture of the cabin's own [view](crate::views) on
//! its dashboard, for each eye.
//!
//! It goes onto the eye's final image, as a lit screen that the scene's exposure does not dim, before the
//! overlay and the panels, and under whatever the scene has before it: a hand, or the steering wheel. A
//! cabin whose model has no inside gets a plain room first, which the eyes see wherever the player's own
//! models are not before it.
//!
//! An [extra view](crate::views) from inside the cabin, such as a scope's, shows them too ([`draw_in_view`]).
//!
//! The picture is the last frame's, since the view is drawn after the eyes, and no older than the seat:
//! until the first one is there, the dashboard shows the art it is modelled with.

use std::marker::PhantomData;

use anyhow::Context as _;
use jc3gi::graphics_engine::{
    device::Device,
    graphics_engine::{GraphicsEngine, get_render_frame_counters},
    texture::Texture,
};
use jc3vr_view::{
    controllers::cabin_screen::{CabinRoom, CabinScreen, VIEW, placed},
    views::{ViewCamera, ViewId, image},
};
use parking_lot::Mutex;
use windows::{
    Win32::Graphics::Direct3D11::{
        D3D11_VIEWPORT, ID3D11Buffer, ID3D11Device, ID3D11DeviceContext, ID3D11PixelShader,
        ID3D11RenderTargetView, ID3D11ShaderResourceView, ID3D11VertexShader,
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
    // SAFETY: the counters live for the process, and stand still while a dispatch draws.
    let frame = unsafe { get_render_frame_counters() }.m_FrameIndex;
    let Some(shown) = state.shown(frame) else {
        return;
    };
    let Some(depth) = scene_depth() else {
        return;
    };
    let Some((view, viewport)) = view::current(eye) else {
        return;
    };
    let size =
        |texture: &Texture| [texture.m_Width, texture.m_Height].map(|side| f32::from(side.max(1)));
    let pass = Pass {
        viewport: viewport.unwrap_or(D3D11_VIEWPORT {
            TopLeftX: 0.0,
            TopLeftY: 0.0,
            Width: f32::from(target.m_Width),
            Height: f32::from(target.m_Height),
            MinDepth: 0.0,
            MaxDepth: 1.0,
        }),
        ..Pass::of(shown, &view, size(target), size(depth), depth)
    };
    let drawn = state
        .target
        .of(&device.m_Device, &target.m_Texture)
        .and_then(|target| state.draw(context, target, pass));
    state.note(drawn);
}

/// Draw the cabin's screen, and its room, onto the finished picture `target` of the extra view `id`, of
/// `size`, which `camera` drew into that corner of the scene's targets. The screen's own view shows neither,
/// nor does a view from outside the room.
///
/// # Safety
///
/// `context` is the caller-locked immediate context, inside the view's walk.
pub(crate) unsafe fn draw_in_view(
    context: &ID3D11DeviceContext,
    target: &ID3D11RenderTargetView,
    id: ViewId,
    camera: &ViewCamera,
    size: [u32; 2],
    frame: u32,
) {
    if id == VIEW {
        return;
    }
    let mut state = STATE.lock();
    let Some(shown) = state.shown(frame) else {
        return;
    };
    let eye = camera.pose.position;
    if shown.screen.room.is_some_and(|room| !room.holds(eye)) {
        return;
    }
    let Some(depth) = scene_depth() else {
        return;
    };
    let view = EyeView {
        position: eye,
        offset_view_projection: camera.offset_view_projection(),
        projection: camera.projection,
    };
    // The view's corner of the depth is as large as its picture.
    let corner = size.map(|side| side as f32);
    let pass = Pass {
        viewport: D3D11_VIEWPORT {
            TopLeftX: 0.0,
            TopLeftY: 0.0,
            Width: corner[0],
            Height: corner[1],
            MinDepth: 0.0,
            MaxDepth: 1.0,
        },
        ..Pass::of(shown, &view, corner, corner, depth)
    };
    let drawn = state.draw(context, target.clone(), pass);
    state.note(drawn);
}

/// The scene's depth, while the engine renders.
fn scene_depth() -> Option<&'static Texture> {
    // SAFETY: the engine singleton and its main depth texture are live while the engine renders.
    unsafe { GraphicsEngine::get().and_then(|engine| engine.m_MainDepthTexture.as_ref()) }
        .filter(|depth| !depth.m_SRV.as_raw().is_null())
}

/// What a frame shows in the cabin.
struct Shown {
    screen: CabinScreen,
    /// The screen's picture, once there is one.
    picture: Option<ID3D11ShaderResourceView>,
}

/// The constants of the shaders' `cbuffer Screen`.
#[repr(C)]
#[derive(Debug, Copy, Clone, PartialEq)]
struct Constants {
    /// The eye's view-projection of a position relative to it.
    view_projection: [f32; 16],
    centre_from_eye: [f32; 3],
    brightness: f32,
    /// To the middle of the frame's right edge, and of its top edge.
    right: [f32; 3],
    /// How much nearer than the screen the scene must be to cover it, metres.
    depth_tolerance: f32,
    up: [f32; 3],
    padding: f32,
    /// Depth texels per target pixel.
    depth_scale: [f32; 2],
    /// The eye's projection's z row, from which the depth's view distance follows.
    depth_z_row: [f32; 2],
    /// The last depth texel.
    depth_max: [f32; 2],
    /// The share of the framed screen that is the picture, across and down.
    picture: [f32; 2],
}

/// The constants of `screen` as `eye` sees it, on a target and through a depth of these sizes.
fn constants(
    screen: &CabinScreen,
    eye: &EyeView,
    target: [f32; 2],
    depth: [f32; 2],
    depth_tolerance: f32,
) -> Constants {
    let half = [screen.right, screen.up].map(|half| half.length().max(f32::MIN_POSITIVE));
    let framed = half.map(|half| (half + screen.frame_m) / half);
    Constants {
        view_projection: eye.offset_view_projection.to_cols_array(),
        centre_from_eye: (screen.centre - eye.position).to_array(),
        brightness: screen.brightness,
        right: (screen.right * framed[0]).to_array(),
        depth_tolerance,
        up: (screen.up * framed[1]).to_array(),
        padding: 0.0,
        depth_scale: [depth[0] / target[0], depth[1] / target[1]],
        depth_z_row: eye.z_row().into(),
        depth_max: depth.map(|side| side - 1.0),
        picture: framed.map(f32::recip),
    }
}

/// The constants of the room's shaders' `cbuffer Room`.
#[repr(C)]
#[derive(Debug, Copy, Clone, PartialEq)]
struct RoomConstants {
    /// The eye's view-projection of a position relative to it.
    view_projection: [f32; 16],
    centre_from_eye: [f32; 3],
    base: f32,
    right: [f32; 3],
    glow: f32,
    up: [f32; 3],
    padding0: f32,
    back: [f32; 3],
    padding1: f32,
    /// The screen's centre from the room's, along the room's axes, metres.
    screen_at: [f32; 3],
    /// The screen's area, square metres.
    screen_area: f32,
    depth_scale: [f32; 2],
    depth_z_row: [f32; 2],
    depth_max: [f32; 2],
    padding2: [f32; 2],
}

impl RoomConstants {
    /// The constants of `room`, lit by `screen`, as `eye` sees it.
    fn new(
        room: &CabinRoom,
        screen: &CabinScreen,
        eye: &EyeView,
        target: [f32; 2],
        depth: [f32; 2],
    ) -> Self {
        let look = &RENDER.get().cabin_screen;
        let to_screen = screen.centre - room.centre;
        let along =
            [room.right, room.up, room.back].map(|axis| to_screen.dot(axis.normalize_or_zero()));
        Self {
            view_projection: eye.offset_view_projection.to_cols_array(),
            centre_from_eye: (room.centre - eye.position).to_array(),
            base: look.room_base,
            right: room.right.to_array(),
            glow: look.room_glow * screen.brightness,
            up: room.up.to_array(),
            padding0: 0.0,
            back: room.back.to_array(),
            padding1: 0.0,
            screen_at: along,
            screen_area: 4.0 * screen.right.length() * screen.up.length(),
            depth_scale: [depth[0] / target[0], depth[1] / target[1]],
            depth_z_row: eye.z_row().into(),
            depth_max: depth.map(|side| side - 1.0),
            padding2: [0.0; 2],
        }
    }
}

/// One eye's or view's draw.
struct Pass {
    viewport: D3D11_VIEWPORT,
    /// The room around the screen, when the cabin has none of its own.
    room: Option<RoomConstants>,
    /// The screen and its picture, once there is one.
    picture: Option<(Constants, ID3D11ShaderResourceView)>,
    depth: ID3D11ShaderResourceView,
}

impl Pass {
    /// The draw of `shown` as `eye` sees it, on a target and through a depth of these sizes. The viewport is
    /// the caller's to set.
    fn of(
        shown: Shown,
        eye: &EyeView,
        target: [f32; 2],
        depth_size: [f32; 2],
        depth: &Texture,
    ) -> Self {
        let Shown { screen, picture } = shown;
        Self {
            viewport: D3D11_VIEWPORT::default(),
            room: screen
                .room
                .map(|room| RoomConstants::new(&room, &screen, eye, target, depth_size)),
            picture: picture.map(|picture| {
                let tolerance = RENDER.get().cabin_screen.depth_tolerance_m;
                (
                    constants(&screen, eye, target, depth_size, tolerance),
                    picture,
                )
            }),
            depth: depth.m_SRV.clone(),
        }
    }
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

    /// What there is to show in a cabin on `frame`, if anything.
    fn shown(&mut self, frame: u32) -> Option<Shown> {
        let Some(screen) = placed().filter(|_| VIEWS_CONFIG.query(|config| config.enabled)) else {
            self.since = None;
            return None;
        };
        if self.failed || jc3vr_core::clean_view::hides_everything() {
            return None;
        }
        let since = *self.since.get_or_insert(frame);
        // An image from before the seat is of another cabin's camera, and one that is no longer renewed would
        // show a road that stands still.
        let oldest = RENDER
            .get()
            .views
            .history_frames
            .min(frame.wrapping_sub(since));
        let picture = image(VIEW)
            .filter(|image| frame.wrapping_sub(image.frame) <= oldest)
            .map(|image| image.shader_view);
        (picture.is_some() || screen.room.is_some()).then_some(Shown { screen, picture })
    }

    /// Draw nothing more this session once a draw has failed.
    fn note(&mut self, drawn: anyhow::Result<()>) {
        if let Err(error) = drawn {
            self.failed = true;
            tracing::error!(target: "views", "cabin screen: not drawn: {error:#}");
        }
    }

    /// Draw one eye's or view's room and screen. The caller must hold the engine context mutex.
    fn draw(
        &mut self,
        context: &ID3D11DeviceContext,
        target: ID3D11RenderTargetView,
        pass: Pass,
    ) -> anyhow::Result<()> {
        if self.pipeline.is_none() {
            // SAFETY: the context belongs to the live device.
            let d3d = unsafe { context.GetDevice() }.context("cabin screen: no device")?;
            self.pipeline = Some(Pipeline::new(&d3d)?);
        }
        let Some(pipeline) = &self.pipeline else {
            return Ok(());
        };
        // SAFETY: every bound object is ours or the engine's live resources; the context is the
        // caller-locked immediate context, and the saved state is restored before returning.
        unsafe {
            let _state = DrawStateGuard::capture(context);
            // The target first: it takes the scene's depth off the output, so it can be read.
            context.OMSetRenderTargets(Some(&[Some(target)]), None);
            context.OMSetBlendState(&pipeline.quad.blend, None, 0xffff_ffff);
            pipeline.quad.bind(context, &pass.viewport);
            context.PSSetSamplers(0, Some(&[Some(pipeline.quad.sampler.clone())]));
            if let Some(room) = &pass.room {
                pipeline.room.bind(context, room)?;
                context.PSSetShaderResources(0, Some(&[Some(pass.depth.clone())]));
                context.Draw(ROOM_VERTICES, 0);
            }
            if let Some((constants, picture)) = pass.picture {
                pipeline.screen.bind(context, &constants)?;
                context.PSSetShaderResources(0, Some(&[Some(picture), Some(pass.depth)]));
                context.Draw(4, 0);
            }
            context.PSSetShaderResources(0, Some(&[None, None]));
        }
        Ok(())
    }
}

static STATE: Mutex<State> = Mutex::new(State::new());

struct Pipeline {
    quad: QuadPipeline,
    room: Stage<RoomConstants>,
    screen: Stage<Constants>,
}

impl Pipeline {
    fn new(d3d: &ID3D11Device) -> anyhow::Result<Self> {
        Ok(Self {
            quad: QuadPipeline::new(d3d)?,
            room: Stage::new(d3d, ROOM_VERTEX_DXBC, ROOM_PIXEL_DXBC)?,
            screen: Stage::new(d3d, VERTEX_DXBC, PIXEL_DXBC)?,
        })
    }
}

/// A pair of shaders that share the constants `C`.
struct Stage<C> {
    vertex_shader: ID3D11VertexShader,
    pixel_shader: ID3D11PixelShader,
    constants: ID3D11Buffer,
    of: PhantomData<C>,
}

impl<C: Copy> Stage<C> {
    fn new(d3d: &ID3D11Device, vertex: &[u8], pixel: &[u8]) -> anyhow::Result<Self> {
        let (mut vertex_shader, mut pixel_shader) = (None, None);
        // SAFETY: `d3d` is the live engine device, and both are whole compiled shaders.
        unsafe {
            create_own_shader(|| d3d.CreateVertexShader(vertex, None, Some(&mut vertex_shader)))
                .context("cabin screen: creating the vertex shader")?;
            d3d.CreatePixelShader(pixel, None, Some(&mut pixel_shader))
                .context("cabin screen: creating the pixel shader")?;
        }
        Ok(Self {
            vertex_shader: vertex_shader.context("cabin screen: no vertex shader was created")?,
            pixel_shader: pixel_shader.context("cabin screen: no pixel shader was created")?,
            constants: constant_buffer::<C>(d3d)?,
            of: PhantomData,
        })
    }

    /// Bind the shaders with `constants`.
    ///
    /// # Safety
    ///
    /// `context` must be the caller-locked immediate context, its state saved.
    unsafe fn bind(&self, context: &ID3D11DeviceContext, constants: &C) -> anyhow::Result<()> {
        // SAFETY: every bound object is ours, on the context of this function's contract.
        unsafe {
            upload(context, &self.constants, constants)?;
            let buffers = [Some(self.constants.clone())];
            context.VSSetShader(&self.vertex_shader, None);
            context.VSSetConstantBuffers(0, Some(&buffers));
            context.PSSetShader(&self.pixel_shader, None);
            context.PSSetConstantBuffers(0, Some(&buffers));
        }
        Ok(())
    }
}

/// The strip of triangles that covers a box.
const ROOM_VERTICES: u32 = 14;

/// The committed, precompiled shaders (entry point `main`).
const VERTEX_DXBC: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/shaders/cabin_screen_vs.dxbc"
));
const PIXEL_DXBC: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/shaders/cabin_screen_ps.dxbc"
));

const ROOM_VERTEX_DXBC: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/shaders/cabin_room_vs.dxbc"
));
const ROOM_PIXEL_DXBC: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/shaders/cabin_room_ps.dxbc"
));

#[cfg(test)]
mod tests {
    use glam::{Mat4, Quat, Vec3};

    use super::*;

    #[test]
    fn the_constants_fill_whole_registers() {
        assert_eq!(size_of::<Constants>(), 144);
        assert_eq!(size_of::<RoomConstants>(), 176);
    }

    /// The depth is read where the pixel is, whichever of the two targets is the larger.
    #[test]
    fn a_pixel_finds_its_depth_at_another_size() {
        let screen = CabinScreen {
            centre: Vec3::new(1.0, 2.0, -3.0),
            right: Vec3::X,
            up: Vec3::Y * 0.5,
            frame_m: 0.25,
            brightness: 1.0,
            room: None,
        };
        let eye = EyeView {
            position: Vec3::new(1.0, 2.0, 0.0),
            offset_view_projection: Mat4::IDENTITY,
            projection: Mat4::IDENTITY,
        };
        let sizes = [[2000.0, 1000.0], [1000.0, 500.0]];
        let constants = constants(&screen, &eye, sizes[0], sizes[1], 0.01);
        assert_eq!(constants.centre_from_eye, [0.0, 0.0, -3.0]);
        assert_eq!(constants.depth_scale, [0.5, 0.5]);
        assert_eq!(constants.depth_max, [999.0, 499.0]);
        // The frame is as wide on every side of a screen that is not square.
        assert_eq!(constants.right, [1.25, 0.0, 0.0]);
        assert_eq!(constants.up, [0.0, 0.75, 0.0]);
        assert_eq!(constants.picture, [0.8, 0.5 / 0.75]);
    }

    /// The walls are lit from where the screen is on them, however the vehicle is turned.
    #[test]
    fn the_room_has_the_screen_where_it_is_in_a_turned_vehicle() {
        let turn = Quat::from_rotation_y(1.0);
        let room = CabinRoom {
            centre: turn * Vec3::new(0.0, 2.0, 1.0),
            right: turn * Vec3::X * 0.75,
            up: turn * Vec3::Y * 0.8,
            back: turn * Vec3::Z * 0.9,
        };
        let screen = CabinScreen {
            centre: turn * Vec3::new(0.1, 2.3, 0.12),
            right: turn * Vec3::X * 0.3,
            up: turn * Vec3::Y * 0.2,
            frame_m: 0.0,
            brightness: 1.0,
            room: Some(room),
        };
        let eye = EyeView {
            position: Vec3::ZERO,
            offset_view_projection: Mat4::IDENTITY,
            projection: Mat4::IDENTITY,
        };
        let constants = RoomConstants::new(&room, &screen, &eye, [1.0; 2], [1.0; 2]);
        let at = Vec3::from_array(constants.screen_at);
        assert!(at.abs_diff_eq(Vec3::new(0.1, 0.3, -0.88), 1e-5), "{at}");
        assert!((constants.screen_area - 0.24).abs() < 1e-5);
    }
}
