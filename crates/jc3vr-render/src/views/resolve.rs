//! An extra view's finish: the corner of the lit scene copied to a texture of the view's own, exposed
//! and tone mapped as the eyes were (`shaders/view_resolve_ps.hlsl`).
//!
//! The view runs none of the engine's post chain. Instead, [`capture_composite`] keeps what the
//! engine's composite drew the eyes with on the same dispatch (its constants, the operator, and the
//! grading table), and the resolve applies the same curve with them.

use anyhow::Context as _;
use jc3gi::graphics_engine::{
    graphics_engine::{GraphicsEngine, HContext_t},
    post_effects::PostEffectContext,
};
use jc3vr_view::{
    stereo::engine_context::EngineContext,
    views::{ViewCamera, ViewId, ViewImage, publish_image, requests},
};
use parking_lot::Mutex;
use windows::Win32::Graphics::{
    Direct3D::D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST,
    Direct3D11::{
        D3D11_BIND_CONSTANT_BUFFER, D3D11_BIND_RENDER_TARGET, D3D11_BIND_SHADER_RESOURCE,
        D3D11_BUFFER_DESC, D3D11_COMPARISON_NEVER, D3D11_CULL_NONE, D3D11_DEPTH_STENCIL_DESC,
        D3D11_FILL_SOLID, D3D11_FILTER_MIN_MAG_MIP_LINEAR, D3D11_RASTERIZER_DESC,
        D3D11_SAMPLER_DESC, D3D11_SUBRESOURCE_DATA, D3D11_TEXTURE_ADDRESS_CLAMP,
        D3D11_TEXTURE2D_DESC, D3D11_USAGE_DEFAULT, D3D11_USAGE_IMMUTABLE, D3D11_VIEWPORT,
        ID3D11Buffer, ID3D11DepthStencilState, ID3D11Device, ID3D11DeviceContext,
        ID3D11PixelShader, ID3D11RasterizerState, ID3D11RenderTargetView, ID3D11SamplerState,
        ID3D11ShaderResourceView, ID3D11Texture2D, ID3D11VertexShader,
    },
    Dxgi::Common::{DXGI_FORMAT_R8G8B8A8_UNORM, DXGI_SAMPLE_DESC},
};

use crate::controllers::draw_state::DrawStateGuard;

/// Keep what the engine's composite just drew with, for a view drawn later in the dispatch. Called
/// after the composite's draw, while its bindings are still in place; costs one load when no view
/// is wanted.
///
/// # Safety
///
/// `context` and `effects` are the live arguments of the engine's composite, on the draw thread.
pub(crate) unsafe fn capture_composite(
    context: *const HContext_t,
    effects: *const PostEffectContext,
) {
    // While the mod shuts down, frames still run after the views' resources are released.
    if requests().is_none() || context.is_null() || jc3vr_core::is_shutting_down() {
        return;
    }
    // SAFETY: per this function's contract.
    let Some(effects) = (unsafe { effects.as_ref() }) else {
        return;
    };
    let Some(d3d) = EngineContext::get() else {
        return;
    };
    let mut state = STATE.lock();
    // SAFETY: the immediate context under the engine's mutex.
    let kept = d3d.with_lock(|ctx| unsafe {
        Composite::keep(
            ctx,
            effects.m_ToneMappingTechnique as u32,
            state.composite.take(),
        )
    });
    match kept {
        Ok(composite) => state.composite = Some(composite),
        // This frame gets no view, and a later one's composite may be kept.
        Err(error) if !std::mem::replace(&mut state.composite_warned, true) => {
            tracing::warn!("views: no view on a frame whose composite is not kept: {error:#}");
        }
        Err(_) => {}
    }
}

/// Whether a view drawn now can be finished: the composite has run with a view wanted.
pub(super) fn ready() -> bool {
    let state = STATE.lock();
    state.composite.is_some() && !state.failed
}

/// Copy the `size` corner of the engine's lit scene to `id`'s image, and publish it as drawn with
/// `camera` on frame `frame`.
pub(super) fn resolve(
    engine: &GraphicsEngine,
    id: ViewId,
    size: [u32; 2],
    camera: ViewCamera,
    frame: u32,
) {
    // SAFETY: the scene's colour target is live while its dispatch draws.
    let Some(scene) = (unsafe { engine.m_MainColorBuffer.as_ref() }) else {
        return;
    };
    let Some(d3d) = EngineContext::get() else {
        return;
    };
    let mut state = STATE.lock();
    // SAFETY: the immediate context under the engine's mutex, on the draw thread.
    let drawn = d3d.with_lock(|ctx| unsafe { state.draw(ctx, &scene.m_SRV, id, size) });
    match drawn {
        Ok(target) => publish_image(
            id,
            ViewImage {
                texture: target.texture,
                shader_view: target.shader_view,
                camera,
                size,
                frame,
            },
        ),
        Err(error) => state.report(&error),
    }
}

/// Release every resource of the resolve, for eject.
pub(super) fn release() {
    *STATE.lock() = State::NEW;
}

/// The operator, the constants, and the grading table of the engine's last composite.
struct Composite {
    operator: u32,
    constants: ID3D11Buffer,
    /// The bytes of `constants`.
    width: u32,
    grading: Option<ID3D11ShaderResourceView>,
}

impl Composite {
    /// Copy the bindings of the draw that has just run, into `last`'s buffer when it fits.
    ///
    /// # Safety
    ///
    /// `ctx` is the caller-locked immediate context.
    unsafe fn keep(
        ctx: &ID3D11DeviceContext,
        operator: u32,
        last: Option<Self>,
    ) -> anyhow::Result<Self> {
        let mut bound = [None];
        let mut grading = [None];
        // SAFETY: per this function's contract; the out-pointers are live locals.
        unsafe {
            ctx.PSGetConstantBuffers(COMPOSITE_CONSTANTS_SLOT, Some(&mut bound));
            ctx.PSGetShaderResources(COMPOSITE_GRADING_SLOT, Some(&mut grading));
        }
        let [bound] = bound;
        let [grading] = grading;
        let bound: ID3D11Buffer = bound.context("views: the composite has no constants bound")?;
        let mut desc = D3D11_BUFFER_DESC::default();
        // SAFETY: `bound` is a live buffer.
        unsafe { bound.GetDesc(&mut desc) };
        anyhow::ensure!(
            desc.ByteWidth >= COMPOSITE_ROWS * 16,
            "views: the composite's constants are {} bytes, short of its {COMPOSITE_ROWS} rows",
            desc.ByteWidth
        );
        let constants = match last {
            Some(last) if last.width == desc.ByteWidth => last.constants,
            _ => {
                let mut created = None;
                // SAFETY: a valid description of a buffer the copy below fills.
                unsafe {
                    ctx.GetDevice()?.CreateBuffer(
                        &D3D11_BUFFER_DESC {
                            ByteWidth: desc.ByteWidth,
                            Usage: D3D11_USAGE_DEFAULT,
                            BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
                            ..Default::default()
                        },
                        None,
                        Some(&mut created),
                    )
                }
                .context("views: creating the copy of the composite's constants")?;
                created.context("views: no constant buffer was created")?
            }
        };
        // SAFETY: both buffers are live and of one size.
        unsafe { ctx.CopyResource(&constants, &bound) };
        Ok(Self {
            operator,
            constants,
            width: desc.ByteWidth,
            grading,
        })
    }
}

/// Where the engine's composite reads its constants and its grading table, and how many rows of the
/// constants it reads.
const COMPOSITE_CONSTANTS_SLOT: u32 = 1;
const COMPOSITE_GRADING_SLOT: u32 = 11;
const COMPOSITE_ROWS: u32 = 17;

/// The fixed pipeline of the resolve's one draw.
struct Pipeline {
    vertex_shader: ID3D11VertexShader,
    pixel_shader: ID3D11PixelShader,
    rasterizer: ID3D11RasterizerState,
    depth_stencil: ID3D11DepthStencilState,
    sampler: ID3D11SamplerState,
}

impl Pipeline {
    fn new(device: &ID3D11Device) -> anyhow::Result<Self> {
        let mut vertex_shader = None;
        let mut pixel_shader = None;
        let mut rasterizer = None;
        let mut depth_stencil = None;
        let mut sampler = None;
        // SAFETY: the live engine device, and descriptions valid for each call.
        unsafe {
            device
                .CreateVertexShader(jc3vr_view::CAPTURE_VS, None, Some(&mut vertex_shader))
                .context("views: creating the resolve's vertex shader")?;
            device
                .CreatePixelShader(PIXEL_DXBC, None, Some(&mut pixel_shader))
                .context("views: creating the resolve's pixel shader")?;
            device
                .CreateRasterizerState(
                    &D3D11_RASTERIZER_DESC {
                        FillMode: D3D11_FILL_SOLID,
                        CullMode: D3D11_CULL_NONE,
                        ..Default::default()
                    },
                    Some(&mut rasterizer),
                )
                .context("views: creating the resolve's rasterizer state")?;
            device
                .CreateDepthStencilState(
                    &D3D11_DEPTH_STENCIL_DESC::default(),
                    Some(&mut depth_stencil),
                )
                .context("views: creating the resolve's depth-stencil state")?;
            device
                .CreateSamplerState(
                    &D3D11_SAMPLER_DESC {
                        Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR,
                        AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
                        AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
                        AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
                        MaxAnisotropy: 1,
                        ComparisonFunc: D3D11_COMPARISON_NEVER,
                        MaxLOD: f32::MAX,
                        ..Default::default()
                    },
                    Some(&mut sampler),
                )
                .context("views: creating the resolve's sampler")?;
        }
        Ok(Self {
            vertex_shader: vertex_shader.context("views: no vertex shader was created")?,
            pixel_shader: pixel_shader.context("views: no pixel shader was created")?,
            rasterizer: rasterizer.context("views: no rasterizer state was created")?,
            depth_stencil: depth_stencil.context("views: no depth-stencil state was created")?,
            sampler: sampler.context("views: no sampler was created")?,
        })
    }
}

/// One view's image.
#[derive(Clone)]
struct Target {
    texture: ID3D11Texture2D,
    shader_view: ID3D11ShaderResourceView,
    render_view: ID3D11RenderTargetView,
    size: [u32; 2],
}

impl Target {
    fn new(device: &ID3D11Device, size: [u32; 2]) -> anyhow::Result<Self> {
        let [width, height] = size;
        let mut texture = None;
        let mut shader_view = None;
        let mut render_view = None;
        // SAFETY: the live engine device, and a description valid for a sampled render target.
        unsafe {
            device
                .CreateTexture2D(
                    &D3D11_TEXTURE2D_DESC {
                        Width: width,
                        Height: height,
                        MipLevels: 1,
                        ArraySize: 1,
                        Format: DXGI_FORMAT_R8G8B8A8_UNORM,
                        SampleDesc: DXGI_SAMPLE_DESC {
                            Count: 1,
                            Quality: 0,
                        },
                        Usage: D3D11_USAGE_DEFAULT,
                        BindFlags: (D3D11_BIND_SHADER_RESOURCE.0 | D3D11_BIND_RENDER_TARGET.0)
                            as u32,
                        ..Default::default()
                    },
                    None,
                    Some(&mut texture),
                )
                .with_context(|| format!("views: creating a {width}x{height} image"))?;
            let created: &ID3D11Texture2D =
                texture.as_ref().context("views: no image was created")?;
            device
                .CreateShaderResourceView(created, None, Some(&mut shader_view))
                .context("views: creating the image's shader view")?;
            device
                .CreateRenderTargetView(created, None, Some(&mut render_view))
                .context("views: creating the image's render-target view")?;
        }
        Ok(Self {
            texture: texture.context("views: no image was created")?,
            shader_view: shader_view.context("views: no shader view was created")?,
            render_view: render_view.context("views: no render-target view was created")?,
            size,
        })
    }
}

struct State {
    composite: Option<Composite>,
    /// Set once a composite that could not be kept has been logged.
    composite_warned: bool,
    pipeline: Option<Pipeline>,
    /// The buffer behind the shader's `View` constants, with what it holds.
    view_constants: Option<([u32; 4], ID3D11Buffer)>,
    targets: Vec<(ViewId, Target)>,
    /// Set by the first failure, so that a broken resolve is neither retried nor logged every frame.
    failed: bool,
}

impl State {
    const NEW: Self = Self {
        composite: None,
        composite_warned: false,
        pipeline: None,
        view_constants: None,
        targets: Vec::new(),
        failed: false,
    };

    fn report(&mut self, error: &anyhow::Error) {
        if !std::mem::replace(&mut self.failed, true) {
            tracing::error!("views: no more views are drawn this session: {error:#}");
        }
    }

    /// Draw the resolve into `id`'s image.
    ///
    /// # Safety
    ///
    /// `ctx` is the caller-locked immediate context, inside the view's walk, where a plain viewport
    /// bind is not split between the eyes.
    unsafe fn draw(
        &mut self,
        ctx: &ID3D11DeviceContext,
        scene: &ID3D11ShaderResourceView,
        id: ViewId,
        size: [u32; 2],
    ) -> anyhow::Result<Target> {
        // SAFETY: the context belongs to the live device.
        let device = unsafe { ctx.GetDevice() }.context("views: no device")?;
        let composite = self
            .composite
            .as_ref()
            .context("views: the composite has not run")?;
        let words = [
            composite.operator,
            u32::from(composite.grading.is_some()),
            0,
            0,
        ];
        let view_constants = match &self.view_constants {
            Some((held, buffer)) if *held == words => buffer.clone(),
            _ => {
                let buffer = immutable_constants(&device, &words)?;
                self.view_constants = Some((words, buffer.clone()));
                buffer
            }
        };
        if self.pipeline.is_none() {
            self.pipeline = Some(Pipeline::new(&device)?);
        }
        let pipeline = self.pipeline.as_ref().context("views: no pipeline")?;
        let held = self
            .targets
            .iter()
            .position(|(held, target)| *held == id && target.size == size);
        let target = match held {
            Some(index) => self.targets[index].1.clone(),
            None => {
                let target = Target::new(&device, size)?;
                self.targets.retain(|(held, _)| *held != id);
                self.targets.push((id, target.clone()));
                target
            }
        };

        // SAFETY: every bound object is live, and the guard puts the engine's back.
        unsafe {
            let _state = DrawStateGuard::capture(ctx);
            // The scene's passes come right before, and terrain and water are tessellated.
            ctx.HSSetShader(None, None);
            ctx.DSSetShader(None, None);
            ctx.GSSetShader(None, None);
            // The image first: it takes the scene off the output, so it can be read.
            ctx.OMSetRenderTargets(Some(&[Some(target.render_view.clone())]), None);
            ctx.RSSetViewports(Some(&[D3D11_VIEWPORT {
                TopLeftX: 0.0,
                TopLeftY: 0.0,
                Width: size[0] as f32,
                Height: size[1] as f32,
                MinDepth: 0.0,
                MaxDepth: 1.0,
            }]));
            ctx.OMSetBlendState(None, None, 0xffff_ffff);
            ctx.OMSetDepthStencilState(&pipeline.depth_stencil, 0);
            ctx.RSSetState(&pipeline.rasterizer);
            ctx.IASetInputLayout(None);
            ctx.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            ctx.VSSetShader(&pipeline.vertex_shader, None);
            ctx.PSSetShader(&pipeline.pixel_shader, None);
            ctx.PSSetConstantBuffers(
                0,
                Some(&[Some(composite.constants.clone()), Some(view_constants)]),
            );
            ctx.PSSetShaderResources(0, Some(&[Some(scene.clone()), composite.grading.clone()]));
            ctx.PSSetSamplers(0, Some(&[Some(pipeline.sampler.clone())]));
            ctx.Draw(3, 0);
            ctx.PSSetShaderResources(0, Some(&[None, None]));
        }
        Ok(target)
    }
}

fn immutable_constants(device: &ID3D11Device, words: &[u32; 4]) -> anyhow::Result<ID3D11Buffer> {
    let mut buffer = None;
    // SAFETY: a valid description of an immutable buffer with its whole contents.
    unsafe {
        device.CreateBuffer(
            &D3D11_BUFFER_DESC {
                ByteWidth: size_of_val(words) as u32,
                Usage: D3D11_USAGE_IMMUTABLE,
                BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
                ..Default::default()
            },
            Some(&D3D11_SUBRESOURCE_DATA {
                pSysMem: words.as_ptr().cast(),
                ..Default::default()
            }),
            Some(&mut buffer),
        )
    }
    .context("views: creating the resolve's constants")?;
    buffer.context("views: no constant buffer was created")
}

static STATE: Mutex<State> = Mutex::new(State::NEW);

/// The committed, precompiled resolve shader (entry point `main`).
const PIXEL_DXBC: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/shaders/view_resolve_ps.dxbc"
));
