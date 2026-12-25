//! The draw of an enclosed cabin's camera screen: the picture of the cabin's own [view](crate::views) on
//! its dashboard, for each eye.
//!
//! It goes onto the eye's final image, as a lit screen that the scene's exposure does not dim, before the
//! overlay and the panels, and under whatever the scene has before it: a hand, or the steering wheel. A
//! cabin whose model has no inside gets a plain room first, which the eyes see wherever the player's own
//! models are not before it.
//!
//! The shaders share `cabin.hlsli`. The picture lights the room and the frame in its own colours, and is shown
//! as a monitor shows it, behind glass that mirrors the room's lamp ([`CabinScreenTuning`]).
//!
//! An [extra view](crate::views) from inside the cabin, such as a scope's, shows them too ([`draw_in_view`]).
//!
//! The picture is the last frame's, since the view is drawn after the eyes, and no older than the seat:
//! until the first one is there, the dashboard shows the art it is modelled with.

use anyhow::Context as _;
use glam::Vec3;
use jc3gi::graphics_engine::{
    device::Device,
    graphics_engine::{GraphicsEngine, get_render_frame_counters},
    texture::Texture,
};
use jc3vr_view::{
    controllers::cabin_screen::{CabinScreen, VIEW, placed},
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
    tuning::{CabinScreenTuning, RENDER},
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
    let Some((view, viewport)) = view::current(eye) else {
        return;
    };
    let Some(shown) = state.shown(frame) else {
        return;
    };
    let Some(depth) = scene_depth() else {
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
        constants: Constants::new(&shown, &view, size(target), size(depth)),
        room: shown.screen.draw_room,
        picture: shown.picture,
        depth: depth.m_SRV.clone(),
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
    let eye = camera.pose.position;
    let Some(shown) = state
        .shown(frame)
        .filter(|shown| shown.screen.room.holds(eye))
    else {
        return;
    };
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
        constants: Constants::new(&shown, &view, corner, corner),
        room: shown.screen.draw_room,
        picture: shown.picture,
        depth: depth.m_SRV.clone(),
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
    /// How the screen and the room look, with the noise of this picture.
    look: CabinScreenTuning,
    /// The engine's index of the frame.
    frame: u32,
}

/// The constants of the shaders' `cbuffer Cabin`, which says what each one is. Places are metres in the
/// room's own space.
#[repr(C)]
#[derive(Debug, Copy, Clone, PartialEq)]
struct Constants {
    /// The eye's view-projection of a position relative to it.
    view_projection: [f32; 16],
    centre_from_eye: [f32; 3],
    room_base: f32,
    right: [f32; 3],
    room_glow: f32,
    up: [f32; 3],
    room_bounce: f32,
    back: [f32; 3],
    black_level: f32,
    room_half: [f32; 3],
    reflectance: f32,
    screen_at: [f32; 3],
    edge_darkening: f32,
    screen_right: [f32; 3],
    pixel_grid: f32,
    screen_up: [f32; 3],
    pixel_size: f32,
    noise: f32,
    room_lamp: f32,
    brightness: f32,
    depth_tolerance: f32,
    /// Depth texels per target pixel.
    depth_scale: [f32; 2],
    /// The eye's projection's z row, from which the depth's view distance follows.
    depth_z_row: [f32; 2],
    /// The last depth texel.
    depth_max: [f32; 2],
    framed: [f32; 2],
    seed: u32,
    padding: [f32; 3],
}

impl Constants {
    /// The constants of `shown` as `eye` sees it, on a target and through a depth of these sizes.
    fn new(shown: &Shown, eye: &EyeView, target: [f32; 2], depth: [f32; 2]) -> Self {
        let Shown { screen, look, .. } = shown;
        let room = &screen.room;
        let axes = [room.right, room.up, room.back].map(|axis| axis.normalize_or_zero());
        let along = |way: Vec3| axes.map(|axis| way.dot(axis));
        let framed = [screen.right, screen.up].map(|half| {
            let half = half.length().max(f32::MIN_POSITIVE);
            (half + screen.frame_m) / half
        });
        let [right, up, back] = axes.map(|axis| axis.to_array());
        Self {
            view_projection: eye.offset_view_projection.to_cols_array(),
            centre_from_eye: (room.centre - eye.position).to_array(),
            room_base: look.room_base,
            right,
            room_glow: look.room_glow,
            up,
            room_bounce: look.room_bounce,
            back,
            black_level: look.black_level,
            room_half: [room.right, room.up, room.back].map(Vec3::length),
            reflectance: look.reflectance,
            screen_at: along(screen.centre - room.centre),
            edge_darkening: look.edge_darkening,
            screen_right: along(screen.right),
            pixel_grid: look.pixel_grid,
            screen_up: along(screen.up),
            pixel_size: look.pixel_m,
            noise: look.noise,
            // A cabin that the vehicle's model has shows no lamp of the mod's.
            room_lamp: if screen.draw_room {
                look.room_lamp
            } else {
                0.0
            },
            brightness: screen.brightness,
            depth_tolerance: look.depth_tolerance_m,
            depth_scale: [depth[0] / target[0], depth[1] / target[1]],
            depth_z_row: eye.z_row().into(),
            depth_max: depth.map(|side| side - 1.0),
            framed,
            seed: shown.frame,
            padding: [0.0; 3],
        }
    }
}

/// One eye's or view's draw.
struct Pass {
    viewport: D3D11_VIEWPORT,
    constants: Constants,
    /// Whether to draw the room around the screen.
    room: bool,
    /// The screen's picture, once there is one.
    picture: Option<ID3D11ShaderResourceView>,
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

    /// What there is to show in a cabin on `frame`, if anything.
    fn shown(&mut self, frame: u32) -> Option<Shown> {
        let (enabled, monitor_look) =
            VIEWS_CONFIG.query(|config| (config.enabled, config.monitor_look));
        let Some(screen) = placed().filter(|_| enabled) else {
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
        let picture = image(VIEW).filter(|image| frame.wrapping_sub(image.frame) <= oldest);
        if picture.is_none() && !screen.draw_room {
            return None;
        }
        let exposure = picture.as_ref().map_or(0.0, |image| image.exposure);
        Some(Shown {
            screen,
            picture: picture.map(|image| image.shader_view),
            look: RENDER.get().cabin_screen.of(exposure, monitor_look),
            frame,
        })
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
            upload(context, &pipeline.constants, &pass.constants)?;
            let constants = [Some(pipeline.constants.clone())];
            context.VSSetConstantBuffers(0, Some(&constants));
            context.PSSetConstantBuffers(0, Some(&constants));
            let shows = pass.picture.is_some();
            // Without a picture yet, the shaders read black: the room is there, and unlit.
            context.VSSetShaderResources(0, Some(std::slice::from_ref(&pass.picture)));
            context.PSSetShaderResources(0, Some(&[pass.picture, Some(pass.depth)]));
            if pass.room {
                pipeline.room.bind(context);
                context.Draw(ROOM_VERTICES, 0);
            }
            if shows {
                pipeline.screen.bind(context);
                context.Draw(4, 0);
            }
            context.VSSetShaderResources(0, Some(&[None]));
            context.PSSetShaderResources(0, Some(&[None, None]));
        }
        Ok(())
    }
}

static STATE: Mutex<State> = Mutex::new(State::new());

struct Pipeline {
    quad: QuadPipeline,
    constants: ID3D11Buffer,
    room: Stage,
    screen: Stage,
}

impl Pipeline {
    fn new(d3d: &ID3D11Device) -> anyhow::Result<Self> {
        Ok(Self {
            quad: QuadPipeline::new(d3d)?,
            constants: constant_buffer::<Constants>(d3d)?,
            room: Stage::new(d3d, ROOM_VERTEX_DXBC, ROOM_PIXEL_DXBC)?,
            screen: Stage::new(d3d, VERTEX_DXBC, PIXEL_DXBC)?,
        })
    }
}

/// A pair of shaders.
struct Stage {
    vertex_shader: ID3D11VertexShader,
    pixel_shader: ID3D11PixelShader,
}

impl Stage {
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
        })
    }

    /// Bind the shaders.
    ///
    /// # Safety
    ///
    /// `context` must be the caller-locked immediate context, its state saved.
    unsafe fn bind(&self, context: &ID3D11DeviceContext) {
        // SAFETY: both shaders are ours, on the context of this function's contract.
        unsafe {
            context.VSSetShader(&self.vertex_shader, None);
            context.PSSetShader(&self.pixel_shader, None);
        }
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
    use glam::{Mat4, Quat};
    use jc3vr_view::controllers::cabin_screen::CabinRoom;

    use super::*;

    fn shown(turn: Quat, frame_m: f32) -> Shown {
        Shown {
            screen: CabinScreen {
                centre: turn * Vec3::new(0.1, 2.3, 0.12),
                right: turn * Vec3::X,
                up: turn * Vec3::Y * 0.5,
                frame_m,
                brightness: 1.0,
                room: CabinRoom {
                    centre: turn * Vec3::new(0.0, 2.0, 1.0),
                    right: turn * Vec3::X * 0.75,
                    up: turn * Vec3::Y * 0.8,
                    back: turn * Vec3::Z * 0.9,
                },
                draw_room: true,
            },
            picture: None,
            look: RENDER.get().cabin_screen,
            frame: 0,
        }
    }

    const EYE: EyeView = EyeView {
        position: Vec3::ZERO,
        offset_view_projection: Mat4::IDENTITY,
        projection: Mat4::IDENTITY,
    };

    #[test]
    fn the_constants_fill_whole_registers() {
        assert_eq!(size_of::<Constants>(), 256);
    }

    /// The depth is read where the pixel is, whichever of the two targets is the larger.
    #[test]
    fn a_pixel_finds_its_depth_at_another_size() {
        let shown = shown(Quat::IDENTITY, 0.25);
        let constants = Constants::new(&shown, &EYE, [2000.0, 1000.0], [1000.0, 500.0]);
        assert_eq!(constants.depth_scale, [0.5, 0.5]);
        assert_eq!(constants.depth_max, [999.0, 499.0]);
        // The frame is as wide on every side of a screen that is not square.
        assert_eq!(constants.framed, [1.25, 1.5]);
    }

    /// The screen is where it is in the room, however the vehicle is turned.
    #[test]
    fn the_room_has_the_screen_in_place_in_a_turned_vehicle() {
        let shown = shown(Quat::from_rotation_y(1.0), 0.0);
        let constants = Constants::new(&shown, &EYE, [1.0; 2], [1.0; 2]);
        for (at, expected) in [
            (constants.screen_at, Vec3::new(0.1, 0.3, -0.88)),
            (constants.screen_right, Vec3::X),
            (constants.screen_up, Vec3::Y * 0.5),
            (constants.room_half, Vec3::new(0.75, 0.8, 0.9)),
        ] {
            let at = Vec3::from_array(at);
            assert!(at.abs_diff_eq(expected, 1e-5), "{at} is not {expected}");
        }
    }
}
