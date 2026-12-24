//! An extra view's screen-space reflections.
//!
//! The engine's pass marches through the eyes' depth and looks up what the eyes last saw, so a view leaves
//! it out and this runs in its place: the same march with the game's own settings, read from the pass
//! ([`ScreenSpaceReflectionPass`]), through the view's depth and over the scene the view itself last showed
//! ([`history`]). What the view does not show, which with a narrow field is most of what the ground
//! mirrors, comes from the eyes' reflections of the same surfaces ([`EyeViews`]), which this frame's pass
//! has left in its targets.
//!
//! The result goes to the view's corner of those two targets, where the lighting and the water look for it.

use anyhow::Context as _;
use glam::{Mat3, Mat4, Vec3};
use jc3gi::{
    camera::camera::Camera,
    graphics_engine::{
        graphics_engine::{GraphicsEngine, RenderContextFlags},
        render_engine::{RenderEngine, RenderPassId},
        render_pass::ScreenSpaceReflectionPass,
        texture::Texture,
    },
};
use jc3vr_view::{
    stereo::{
        engine_context::EngineContext,
        extra_view::{self, ExtraView},
        layout::collapse_active,
    },
    views::ViewId,
};
use parking_lot::Mutex;
use windows::Win32::Graphics::{
    Direct3D11::{
        ID3D11Device, ID3D11DeviceContext, ID3D11PixelShader, ID3D11RenderTargetView,
        ID3D11ShaderResourceView,
    },
    Dxgi::Common::{DXGI_FORMAT_R16G16B16A16_FLOAT, DXGI_FORMAT_R32_FLOAT},
};

use crate::{
    hooks::graphics_engine::reconstruction::half_target_view_projection,
    stereo::single_pass::full_eye_view_projection,
    tuning::RENDER,
    views::{
        depth::{self, DepthConstants},
        gpu::{Constants, Image, ImageDesc, Kit, Quad, Sampling, Scope},
        history::{self, Shown},
    },
};

/// Draw the reflections of the view this thread draws, `id`'s on `frame`, in the place of the engine's
/// pass.
///
/// # Safety
///
/// Draw thread, inside a walk, with `engine` and `renderer` the live engine's.
pub(super) unsafe fn draw(
    engine: &GraphicsEngine,
    renderer: &RenderEngine,
    id: ViewId,
    frame: u32,
    eyes: &EyeViews,
) {
    let (Some(view), Some(d3d)) = (extra_view::current(), EngineContext::get()) else {
        return;
    };
    // SAFETY: the engine makes the one pass at start-up, and keeps it.
    let Some(pass) = (unsafe { reflection_pass(renderer) }).filter(|pass| pass.m_EnableReflection)
    else {
        return;
    };
    let mut state = STATE.lock();
    if state.failed {
        return;
    }
    let last = history::last(id, frame);
    // SAFETY: the immediate context under the engine's mutex, and per this function's contract.
    if let Err(error) =
        d3d.with_lock(|ctx| unsafe { state.draw(ctx, engine, pass, &view, last.as_ref(), eyes) })
    {
        state.failed = true;
        tracing::error!("views: no reflections in the views this session: {error:#}");
    }
}

/// Release the targets and the shaders, for eject.
pub(super) fn release() {
    *STATE.lock() = State::NEW;
}

/// # Safety
///
/// `renderer` is the live render engine, on the draw thread.
unsafe fn reflection_pass(renderer: &RenderEngine) -> Option<&ScreenSpaceReflectionPass> {
    let passes = &renderer.m_RenderPasses[RenderPassId::RP_SCREEN_SPACE_REFLECTIONS as usize];
    if passes.begin.is_null() || passes.begin == passes.end {
        return None;
    }
    // SAFETY: per this function's contract; the id's one pass is of this type.
    unsafe { (*passes.begin).cast::<ScreenSpaceReflectionPass>().as_ref() }
        .filter(|pass| pass.m_Initialized)
}

struct State {
    pipeline: Option<Pipeline>,
    normals: Option<Image>,
    distance: Option<Image>,
    /// The reflections, and the blur's halfway.
    reflections: [Option<Image>; 2],
    failed: bool,
}

impl State {
    const NEW: Self = Self {
        pipeline: None,
        normals: None,
        distance: None,
        reflections: [None, None],
        failed: false,
    };

    /// # Safety
    ///
    /// As for [`draw`], with `ctx` the caller-locked immediate context.
    unsafe fn draw(
        &mut self,
        ctx: &ID3D11DeviceContext,
        engine: &GraphicsEngine,
        pass: &ScreenSpaceReflectionPass,
        view: &ExtraView,
        last: Option<&Shown>,
        eyes: &EyeViews,
    ) -> anyhow::Result<()> {
        if self.pipeline.is_none() {
            // SAFETY: the context belongs to the live device.
            let device = unsafe { ctx.GetDevice() }.context("views: no device")?;
            self.pipeline = Some(Pipeline::new(&device)?);
        }
        let pipeline = self.pipeline.as_ref().context("views: no pipeline")?;
        let kit = &pipeline.kit;
        // SAFETY: the pass's targets live as long as it does.
        let [light, weight] = unsafe {
            let colors = &pass
                .m_ReflectionRenderSetup
                .as_ref()
                .context("views: the reflections have no targets")?
                .m_ColorTextures;
            [target(colors[0])?, target(colors[1])?]
        };
        let corner = [pass.m_WorkingWidth, pass.m_WorkingHeight];
        let corner = std::array::from_fn(|axis| {
            let share = view.size[axis] as f32 / view.target[axis] as f32;
            (corner[axis] as f32 * share).ceil() as u32
        });
        // SAFETY: per this function's contract.
        let _scope = unsafe { Scope::enter(ctx) };
        let out = |step: [f32; 2], textures: &[Option<ID3D11ShaderResourceView>]| {
            // SAFETY: per this function's contract; every bound object is live.
            unsafe {
                kit.draw(
                    ctx,
                    &Quad {
                        shader: &pipeline.blur_shader,
                        target: &light,
                        also: Some(&weight),
                        size: corner,
                        constants: &[pipeline
                            .blur_constants
                            .upload(ctx, &BlurConstants::new(pass, view, step))],
                        textures,
                        sampling: Sampling::Point,
                        blend: None,
                    },
                );
            }
        };
        let half = view.size.map(|side| side.div_ceil(2));
        let desc = |format| ImageDesc {
            size: half,
            format,
            levels: false,
        };
        let device = kit.device();
        let normals = Image::fitted(
            &mut self.normals,
            device,
            desc(DXGI_FORMAT_R16G16B16A16_FLOAT),
        )?;
        let distance = Image::fitted(&mut self.distance, device, desc(DXGI_FORMAT_R32_FLOAT))?;
        let [first, second] = &mut self.reflections;
        let first = Image::fitted(first, device, desc(DXGI_FORMAT_R16G16B16A16_FLOAT))?;
        let second = Image::fitted(second, device, desc(DXGI_FORMAT_R16G16B16A16_FLOAT))?;

        // SAFETY: per this function's contract; every bound object is live.
        unsafe {
            let scene = |texture: *mut Texture| {
                texture
                    .as_ref()
                    .map(|texture| Some(texture.m_SRV.clone()))
                    .context("views: the reflections lack a texture of the scene")
            };
            let full = depth::of(ctx, engine, view)?;
            kit.draw(
                ctx,
                &Quad {
                    shader: &pipeline.surface_shader,
                    target: &normals.target,
                    also: Some(&distance.target),
                    size: half,
                    constants: &[pipeline
                        .surface_constants
                        .upload(ctx, &SurfaceConstants::new(view, engine))],
                    textures: &[
                        Some(full),
                        scene(pass.m_NormalBuffer)?,
                        scene(pass.m_GlossBuffer)?,
                        scene(pass.m_WaterPlaneReflectionProxyTexture)?,
                    ],
                    sampling: Sampling::Point,
                    blend: None,
                },
            );
            kit.draw(
                ctx,
                &Quad {
                    shader: &pipeline.eyes_shader,
                    target: &second.target,
                    also: None,
                    size: half,
                    constants: &[pipeline
                        .eyes_constants
                        .upload(ctx, &EyesConstants::new(view, eyes))],
                    textures: &[
                        Some(distance.shader_view.clone()),
                        scene(pass.m_ReflectionTexture)?,
                        scene(pass.m_ReflectionAlphaTexture)?,
                        scene(pass.m_CompositeReflectionDepthBuffer)?,
                    ],
                    sampling: Sampling::Point,
                    blend: None,
                },
            );
            kit.draw(
                ctx,
                &Quad {
                    shader: &pipeline.march_shader,
                    target: &first.target,
                    also: None,
                    size: half,
                    constants: &[pipeline
                        .march_constants
                        .upload(ctx, &MarchConstants::new(pass, view, half, last))],
                    textures: &[
                        Some(normals.shader_view.clone()),
                        Some(distance.shader_view.clone()),
                        last.map(|last| last.scene.clone()),
                        Some(second.shader_view.clone()),
                    ],
                    sampling: Sampling::Linear,
                    blend: None,
                },
            );
            let across = BlurConstants::new(pass, view, [1.0 / half[0] as f32, 0.0]);
            kit.draw(
                ctx,
                &Quad {
                    shader: &pipeline.blur_shader,
                    target: &second.target,
                    also: None,
                    size: half,
                    constants: &[pipeline.blur_constants.upload(ctx, &across)],
                    textures: &[
                        Some(first.shader_view.clone()),
                        Some(normals.shader_view.clone()),
                        Some(distance.shader_view.clone()),
                    ],
                    sampling: Sampling::Point,
                    blend: None,
                },
            );
        }
        out(
            [0.0, 1.0 / half[1] as f32],
            &[
                Some(second.shader_view.clone()),
                Some(normals.shader_view.clone()),
                Some(distance.shader_view.clone()),
            ],
        );
        Ok(())
    }
}

/// # Safety
///
/// `texture` is null or live.
unsafe fn target(texture: *mut Texture) -> anyhow::Result<ID3D11RenderTargetView> {
    // SAFETY: per this function's contract.
    unsafe { texture.as_ref() }
        .map(|texture| texture.m_RTV.clone())
        .context("views: the reflections lack a target")
}

/// The constants of `view_reflection_surface_ps.hlsl`.
#[repr(C)]
#[derive(Clone, Copy)]
struct SurfaceConstants {
    corner: [f32; 2],
    scale: f32,
    bias: f32,
    water_up: f32,
    padding: [f32; 3],
}

impl SurfaceConstants {
    fn new(view: &ExtraView, engine: &GraphicsEngine) -> Self {
        let depth = DepthConstants::new(view.near, view.far);
        let underwater = engine
            .m_RenderContext
            .m_Flags
            .contains(RenderContextFlags::m_CameraUnderwater);
        Self {
            corner: std::array::from_fn(|axis| view.size[axis] as f32 / view.target[axis] as f32),
            scale: depth.scale,
            bias: depth.bias,
            water_up: if underwater { -1.0 } else { 1.0 },
            padding: [0.0; 3],
        }
    }
}

/// The constants of `view_reflection_ps.hlsl`.
#[repr(C)]
#[derive(Clone, Copy)]
struct MarchConstants {
    tangent: [f32; 2],
    size: [f32; 2],
    right: [f32; 4],
    up: [f32; 4],
    forward: [f32; 4],
    last: [[f32; 4]; 3],
    reach: f32,
    thickness: f32,
    stride: f32,
    far_stride: f32,
    far_stride_from: f32,
    jitter: f32,
    steps: f32,
    fade_from: f32,
    strength: f32,
    towards_camera: f32,
    least_gloss: f32,
    near: f32,
    far: f32,
    padding: [f32; 3],
}

impl MarchConstants {
    fn new(
        pass: &ScreenSpaceReflectionPass,
        view: &ExtraView,
        size: [u32; 2],
        last: Option<&Shown>,
    ) -> Self {
        let axes = Mat3::from_mat4(view.world);
        let row = |axis: Vec3| axis.extend(0.0).to_array();
        Self {
            tangent: [
                view.projection.x_axis.x.recip(),
                view.projection.y_axis.y.recip(),
            ],
            size: size.map(|side| side as f32),
            right: row(axes.x_axis),
            up: row(axes.y_axis),
            forward: row(-axes.z_axis),
            // With no last picture every place is behind its camera.
            last: last.map_or([[0.0; 4]; 3], |last| {
                rows_from(last.view_projection, view.position())
            }),
            reach: pass.m_SSRayTraceMaxDistance,
            thickness: pass.m_SSRayTraceDepthThickness,
            stride: pass.m_SSRayTracePixelSampleStride,
            far_stride: pass.m_SSRayTraceMinStrideFactor,
            far_stride_from: pass.m_SSRayTraceMinStrideZDistance,
            jitter: pass.m_SSRayTraceJitterFactor,
            steps: pass.m_SSRayTraceMaxSampleSteps as f32,
            fade_from: pass.m_SSRayTraceMaxStepFadeoutStart,
            strength: pass.m_LocalReflectionStrength,
            towards_camera: pass.m_TowardsCameraFadeBias,
            least_gloss: pass.m_MinGlossFadeInLevel,
            near: view.near,
            far: view.far,
            padding: [0.0; 3],
        }
    }
}

/// The X, Y, and W rows of `view_projection` for a place given from `camera`, which keeps the places small
/// far from the world's origin.
fn rows_from(view_projection: Mat4, camera: Vec3) -> [[f32; 4]; 3] {
    let from_camera = view_projection * Mat4::from_translation(camera);
    [0, 1, 3].map(|row| from_camera.row(row).to_array())
}

/// Where the eyes of the frame see the world on their target: for each, the world to clip space transform
/// over the whole target, and the part of that clip space across which its picture lies.
#[derive(Clone, Copy, Debug)]
pub(super) struct EyeViews([Option<(Mat4, [f32; 2])>; 2]);

impl EyeViews {
    /// The eyes the dispatch has just drawn, with `camera` its render camera. Before the walk, which puts
    /// the view in their place.
    pub(super) fn of_dispatch(camera: &Camera) -> Self {
        if !collapse_active() {
            return Self([Some((camera.m_ViewProjectionF.into(), [-1.0, 1.0])), None]);
        }
        Self([0, 1].map(|eye| {
            let view_projection = full_eye_view_projection(eye)?;
            Some((
                half_target_view_projection(eye, view_projection.into()),
                [eye as f32 - 1.0, eye as f32],
            ))
        }))
    }
}

/// The constants of `view_reflection_eyes_ps.hlsl`.
#[repr(C)]
#[derive(Clone, Copy)]
struct EyesConstants {
    tangent: [f32; 2],
    far: f32,
    matched: f32,
    right: [f32; 4],
    up: [f32; 4],
    forward: [f32; 4],
    eyes: [EyeConstants; 2],
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct EyeConstants {
    rows: [[f32; 4]; 3],
    across: [f32; 2],
    padding: [f32; 2],
}

impl EyesConstants {
    fn new(view: &ExtraView, eyes: &EyeViews) -> Self {
        let axes = Mat3::from_mat4(view.world);
        let row = |axis: Vec3| axis.extend(0.0).to_array();
        Self {
            tangent: [
                view.projection.x_axis.x.recip(),
                view.projection.y_axis.y.recip(),
            ],
            far: view.far,
            matched: RENDER.get().views.eye_match_share,
            right: row(axes.x_axis),
            up: row(axes.y_axis),
            forward: row(-axes.z_axis),
            eyes: eyes.0.map(|eye| {
                eye.map_or_else(EyeConstants::default, |(view_projection, across)| {
                    EyeConstants {
                        rows: rows_from(view_projection, view.position()),
                        across,
                        padding: [0.0; 2],
                    }
                })
            }),
        }
    }
}

/// The constants of `view_reflection_blur_ps.hlsl`.
#[repr(C)]
#[derive(Clone, Copy)]
struct BlurConstants {
    step: [f32; 2],
    wet: f32,
    least_gloss: f32,
    far: f32,
    padding: [f32; 3],
}

impl BlurConstants {
    fn new(pass: &ScreenSpaceReflectionPass, view: &ExtraView, step: [f32; 2]) -> Self {
        Self {
            step,
            wet: pass.m_MakeItWet,
            least_gloss: pass.m_MinGlossFadeInLevel,
            far: view.far,
            padding: [0.0; 3],
        }
    }
}

struct Pipeline {
    kit: Kit,
    surface_shader: ID3D11PixelShader,
    eyes_shader: ID3D11PixelShader,
    march_shader: ID3D11PixelShader,
    blur_shader: ID3D11PixelShader,
    surface_constants: Constants<SurfaceConstants>,
    eyes_constants: Constants<EyesConstants>,
    march_constants: Constants<MarchConstants>,
    blur_constants: Constants<BlurConstants>,
}

impl Pipeline {
    fn new(device: &ID3D11Device) -> anyhow::Result<Self> {
        let kit = Kit::new(device)?;
        Ok(Self {
            surface_shader: kit.pixel_shader(SURFACE_DXBC)?,
            eyes_shader: kit.pixel_shader(EYES_DXBC)?,
            march_shader: kit.pixel_shader(MARCH_DXBC)?,
            blur_shader: kit.pixel_shader(BLUR_DXBC)?,
            surface_constants: Constants::new(device)?,
            eyes_constants: Constants::new(device)?,
            march_constants: Constants::new(device)?,
            blur_constants: Constants::new(device)?,
            kit,
        })
    }
}

static STATE: Mutex<State> = Mutex::new(State::NEW);

const SURFACE_DXBC: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/shaders/view_reflection_surface_ps.dxbc"
));
const EYES_DXBC: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/shaders/view_reflection_eyes_ps.dxbc"
));
const MARCH_DXBC: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/shaders/view_reflection_ps.dxbc"
));
const BLUR_DXBC: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/shaders/view_reflection_blur_ps.dxbc"
));

#[cfg(test)]
mod tests {
    use glam::Vec4;

    use super::*;

    /// The rows find a place given from the camera where the last picture showed it.
    #[test]
    fn a_place_is_found_in_the_last_picture() {
        let view_projection = Mat4::perspective_rh(0.5, 1.0, 100.0, 0.1)
            * Mat4::look_at_rh(
                Vec3::new(3001.0, 1000.0, 2000.0),
                Vec3::new(3000.0, 1000.0, 1990.0),
                Vec3::Y,
            );
        let camera = Vec3::new(3000.5, 1000.2, 2000.0);
        let place = Vec3::new(3000.3, 1001.0, 1985.0);
        let direct = view_projection * place.extend(1.0);
        let relative = (place - camera).extend(1.0);
        let [x, y, w] =
            rows_from(view_projection, camera).map(|row| Vec4::from_array(row).dot(relative));
        assert!((x / w - direct.x / direct.w).abs() < 1e-3);
        assert!((y / w - direct.y / direct.w).abs() < 1e-3);
    }
}
