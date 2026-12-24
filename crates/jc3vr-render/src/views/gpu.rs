//! What the views' own fullscreen passes share: the fixed pipeline of a triangle over a target, the
//! targets, the constants, and one draw ([`Kit::draw`]).
//!
//! The passes run inside a view's walk, between the engine's own. The engine's record of what is bound
//! must stay true, so a run of them holds a [`Scope`], which puts back all they bind.

use std::marker::PhantomData;

use anyhow::Context as _;
use windows::Win32::Graphics::{
    Direct3D::D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST,
    Direct3D11::{
        D3D11_BIND_CONSTANT_BUFFER, D3D11_BIND_RENDER_TARGET, D3D11_BIND_SHADER_RESOURCE,
        D3D11_BLEND, D3D11_BLEND_DESC, D3D11_BLEND_ONE, D3D11_BLEND_OP_ADD, D3D11_BLEND_ZERO,
        D3D11_BUFFER_DESC, D3D11_COMMONSHADER_INPUT_RESOURCE_SLOT_COUNT, D3D11_COMPARISON_NEVER,
        D3D11_CULL_NONE, D3D11_DEPTH_STENCIL_DESC, D3D11_FILL_SOLID, D3D11_FILTER,
        D3D11_FILTER_MIN_MAG_MIP_LINEAR, D3D11_FILTER_MIN_MAG_MIP_POINT, D3D11_RASTERIZER_DESC,
        D3D11_RENDER_TARGET_BLEND_DESC, D3D11_RESOURCE_MISC_GENERATE_MIPS, D3D11_SAMPLER_DESC,
        D3D11_TEXTURE_ADDRESS_CLAMP, D3D11_TEXTURE2D_DESC, D3D11_USAGE_DEFAULT, D3D11_VIEWPORT,
        D3D11_VIEWPORT_AND_SCISSORRECT_OBJECT_COUNT_PER_PIPELINE, ID3D11BlendState, ID3D11Buffer,
        ID3D11DepthStencilState, ID3D11Device, ID3D11DeviceContext, ID3D11PixelShader,
        ID3D11RasterizerState, ID3D11RenderTargetView, ID3D11SamplerState,
        ID3D11ShaderResourceView, ID3D11Texture2D, ID3D11VertexShader,
    },
    Dxgi::Common::{DXGI_FORMAT, DXGI_SAMPLE_DESC},
};

use crate::controllers::draw_state::DrawStateGuard;

/// The parts of the pipeline every pass uses.
pub(super) struct Kit {
    device: ID3D11Device,
    vertex_shader: ID3D11VertexShader,
    rasterizer: ID3D11RasterizerState,
    depth_stencil: ID3D11DepthStencilState,
    linear: ID3D11SamplerState,
    point: ID3D11SamplerState,
}

/// How a pass's texture is read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Sampling {
    Linear,
    Point,
}

/// One draw over a target.
pub(super) struct Quad<'a> {
    pub(super) shader: &'a ID3D11PixelShader,
    pub(super) target: &'a ID3D11RenderTargetView,
    /// The target of the shader's second output, which is of the same size.
    pub(super) also: Option<&'a ID3D11RenderTargetView>,
    /// The part of the target drawn over, from its top left, pixels.
    pub(super) size: [u32; 2],
    pub(super) constants: &'a [Option<ID3D11Buffer>],
    pub(super) textures: &'a [Option<ID3D11ShaderResourceView>],
    pub(super) sampling: Sampling,
    pub(super) blend: Option<&'a ID3D11BlendState>,
}

/// The most textures a [`Quad`] reads, which is how many slots a [`Scope`] puts back.
const MAX_TEXTURES: usize = 4;

impl Kit {
    pub(super) fn new(device: &ID3D11Device) -> anyhow::Result<Self> {
        let mut vertex_shader = None;
        let mut rasterizer = None;
        let mut depth_stencil = None;
        // SAFETY: the live engine device, and descriptions valid for each call.
        unsafe {
            device
                .CreateVertexShader(jc3vr_view::CAPTURE_VS, None, Some(&mut vertex_shader))
                .context("views: creating the fullscreen vertex shader")?;
            device
                .CreateRasterizerState(
                    &D3D11_RASTERIZER_DESC {
                        FillMode: D3D11_FILL_SOLID,
                        CullMode: D3D11_CULL_NONE,
                        ..Default::default()
                    },
                    Some(&mut rasterizer),
                )
                .context("views: creating the fullscreen rasterizer state")?;
            device
                .CreateDepthStencilState(
                    &D3D11_DEPTH_STENCIL_DESC::default(),
                    Some(&mut depth_stencil),
                )
                .context("views: creating the fullscreen depth-stencil state")?;
        }
        Ok(Self {
            device: device.clone(),
            vertex_shader: vertex_shader.context("views: no vertex shader was created")?,
            rasterizer: rasterizer.context("views: no rasterizer state was created")?,
            depth_stencil: depth_stencil.context("views: no depth-stencil state was created")?,
            linear: sampler(device, D3D11_FILTER_MIN_MAG_MIP_LINEAR)?,
            point: sampler(device, D3D11_FILTER_MIN_MAG_MIP_POINT)?,
        })
    }

    pub(super) fn device(&self) -> &ID3D11Device {
        &self.device
    }

    pub(super) fn pixel_shader(&self, code: &[u8]) -> anyhow::Result<ID3D11PixelShader> {
        let mut shader = None;
        // SAFETY: the live engine device, and a whole compiled shader.
        unsafe { self.device.CreatePixelShader(code, None, Some(&mut shader)) }
            .context("views: creating a pixel shader")?;
        shader.context("views: no pixel shader was created")
    }

    /// A blend that writes the channels of `mask`, each `source` times what the shader returns plus
    /// `target` times what is there.
    pub(super) fn blend(
        &self,
        source: D3D11_BLEND,
        target: D3D11_BLEND,
        mask: u8,
    ) -> anyhow::Result<ID3D11BlendState> {
        let mut desc = D3D11_BLEND_DESC::default();
        desc.RenderTarget[0] = D3D11_RENDER_TARGET_BLEND_DESC {
            BlendEnable: (source != D3D11_BLEND_ONE || target != D3D11_BLEND_ZERO).into(),
            SrcBlend: source,
            DestBlend: target,
            BlendOp: D3D11_BLEND_OP_ADD,
            SrcBlendAlpha: source,
            DestBlendAlpha: target,
            BlendOpAlpha: D3D11_BLEND_OP_ADD,
            RenderTargetWriteMask: mask,
        };
        let mut blend = None;
        // SAFETY: the live engine device, and a valid description.
        unsafe { self.device.CreateBlendState(&desc, Some(&mut blend)) }
            .context("views: creating a blend state")?;
        blend.context("views: no blend state was created")
    }

    /// Draw `quad`.
    ///
    /// # Safety
    ///
    /// `ctx` is the caller-locked immediate context, inside a view's walk, where a plain viewport bind
    /// is not split between the eyes, with a [`Scope`] held. Every object of `quad` is live.
    pub(super) unsafe fn draw(&self, ctx: &ID3D11DeviceContext, quad: &Quad) {
        debug_assert!(quad.textures.len() <= MAX_TEXTURES);
        // SAFETY: per this function's contract.
        unsafe {
            // The target first: it takes the last one off the output, so it can be read.
            ctx.OMSetRenderTargets(Some(&[Some(quad.target.clone()), quad.also.cloned()]), None);
            ctx.RSSetViewports(Some(&[D3D11_VIEWPORT {
                TopLeftX: 0.0,
                TopLeftY: 0.0,
                Width: quad.size[0] as f32,
                Height: quad.size[1] as f32,
                MinDepth: 0.0,
                MaxDepth: 1.0,
            }]));
            ctx.OMSetBlendState(quad.blend, None, 0xffff_ffff);
            ctx.OMSetDepthStencilState(&self.depth_stencil, 0);
            ctx.RSSetState(&self.rasterizer);
            ctx.IASetInputLayout(None);
            ctx.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            ctx.VSSetShader(&self.vertex_shader, None);
            ctx.PSSetShader(quad.shader, None);
            ctx.PSSetConstantBuffers(0, Some(quad.constants));
            ctx.PSSetShaderResources(0, Some(quad.textures));
            let sampler = match quad.sampling {
                Sampling::Linear => &self.linear,
                Sampling::Point => &self.point,
            };
            ctx.PSSetSamplers(0, Some(&[Some(sampler.clone())]));
            ctx.Draw(3, 0);
            // A texture still bound for reading is refused as the next draw's target.
            ctx.PSSetShaderResources(0, Some(&[const { None }; MAX_TEXTURES]));
        }
    }
}

/// The engine's bindings, put back when dropped.
pub(super) struct Scope<'a> {
    ctx: &'a ID3D11DeviceContext,
    viewports: Vec<D3D11_VIEWPORT>,
    /// What every slot of the pixel shader reads. Drawing to a texture takes it out of the slots, and the
    /// engine, whose record still has it there, would not bind it again.
    textures: Vec<Option<ID3D11ShaderResourceView>>,
    state: Option<DrawStateGuard>,
}

impl<'a> Scope<'a> {
    /// Save what [`Kit::draw`] binds, and take the stages it does not use out of the way.
    ///
    /// # Safety
    ///
    /// `ctx` is the caller-locked immediate context, and stays locked until the scope drops.
    pub(super) unsafe fn enter(ctx: &'a ID3D11DeviceContext) -> Self {
        let mut count = D3D11_VIEWPORT_AND_SCISSORRECT_OBJECT_COUNT_PER_PIPELINE;
        let mut viewports = vec![D3D11_VIEWPORT::default(); count as usize];
        let mut textures = vec![None; D3D11_COMMONSHADER_INPUT_RESOURCE_SLOT_COUNT as usize];
        // SAFETY: per this function's contract, with room for as many viewports as there can be.
        let state = unsafe {
            ctx.RSGetViewports(&mut count, Some(viewports.as_mut_ptr()));
            ctx.PSGetShaderResources(0, Some(&mut textures));
            let state = DrawStateGuard::capture(ctx);
            // The scene's passes come right before, and terrain and water are tessellated.
            ctx.HSSetShader(None, None);
            ctx.DSSetShader(None, None);
            ctx.GSSetShader(None, None);
            state
        };
        viewports.truncate(count as usize);
        Self {
            ctx,
            viewports,
            textures,
            state: Some(state),
        }
    }
}

impl Drop for Scope<'_> {
    fn drop(&mut self) {
        // The targets first: a texture still drawn to is refused in a slot.
        self.state.take();
        // SAFETY: per `enter`'s contract.
        unsafe {
            self.ctx.PSSetShaderResources(0, Some(&self.textures));
            self.ctx.RSSetViewports(Some(&self.viewports));
        }
    }
}

/// What an [`Image`] is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct ImageDesc {
    pub(super) size: [u32; 2],
    pub(super) format: DXGI_FORMAT,
    /// Whether it has smaller levels, for [`ID3D11DeviceContext::GenerateMips`] to fill.
    pub(super) levels: bool,
}

/// A texture a pass draws to and another reads.
#[derive(Clone)]
pub(super) struct Image {
    pub(super) texture: ID3D11Texture2D,
    pub(super) shader_view: ID3D11ShaderResourceView,
    pub(super) target: ID3D11RenderTargetView,
    pub(super) desc: ImageDesc,
}

impl Image {
    pub(super) fn new(device: &ID3D11Device, desc: ImageDesc) -> anyhow::Result<Self> {
        let [width, height] = desc.size;
        let mut texture = None;
        let mut shader_view = None;
        let mut target = None;
        // SAFETY: the live engine device, and a description valid for a sampled render target.
        unsafe {
            device
                .CreateTexture2D(
                    &D3D11_TEXTURE2D_DESC {
                        Width: width,
                        Height: height,
                        MipLevels: if desc.levels { 0 } else { 1 },
                        ArraySize: 1,
                        Format: desc.format,
                        SampleDesc: DXGI_SAMPLE_DESC {
                            Count: 1,
                            Quality: 0,
                        },
                        Usage: D3D11_USAGE_DEFAULT,
                        BindFlags: (D3D11_BIND_SHADER_RESOURCE.0 | D3D11_BIND_RENDER_TARGET.0)
                            as u32,
                        MiscFlags: if desc.levels {
                            D3D11_RESOURCE_MISC_GENERATE_MIPS.0 as u32
                        } else {
                            0
                        },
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
                .context("views: creating an image's shader view")?;
            device
                .CreateRenderTargetView(created, None, Some(&mut target))
                .context("views: creating an image's render-target view")?;
        }
        Ok(Self {
            texture: texture.context("views: no image was created")?,
            shader_view: shader_view.context("views: no shader view was created")?,
            target: target.context("views: no render-target view was created")?,
            desc,
        })
    }

    /// The image in `held`, made anew when it is not as `desc` wants it.
    pub(super) fn fitted<'a>(
        held: &'a mut Option<Self>,
        device: &ID3D11Device,
        desc: ImageDesc,
    ) -> anyhow::Result<&'a Self> {
        if held.as_ref().is_none_or(|image| image.desc != desc) {
            *held = Some(Self::new(device, desc)?);
        }
        held.as_ref().context("views: no image is held")
    }
}

/// A constant buffer that holds a `T`.
pub(super) struct Constants<T> {
    buffer: ID3D11Buffer,
    holds: PhantomData<T>,
}

impl<T: Copy> Constants<T> {
    pub(super) fn new(device: &ID3D11Device) -> anyhow::Result<Self> {
        const { assert!(size_of::<T>().is_multiple_of(16)) };
        let mut buffer = None;
        // SAFETY: the live engine device, and a valid description of a buffer the uploads fill.
        unsafe {
            device.CreateBuffer(
                &D3D11_BUFFER_DESC {
                    ByteWidth: size_of::<T>() as u32,
                    Usage: D3D11_USAGE_DEFAULT,
                    BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
                    ..Default::default()
                },
                None,
                Some(&mut buffer),
            )
        }
        .context("views: creating a constant buffer")?;
        Ok(Self {
            buffer: buffer.context("views: no constant buffer was created")?,
            holds: PhantomData,
        })
    }

    /// Fill the buffer with `value`, and return it for binding.
    ///
    /// # Safety
    ///
    /// `ctx` is the caller-locked immediate context.
    pub(super) unsafe fn upload(
        &self,
        ctx: &ID3D11DeviceContext,
        value: &T,
    ) -> Option<ID3D11Buffer> {
        // SAFETY: per this function's contract; the buffer is exactly a `T` wide.
        unsafe {
            ctx.UpdateSubresource(
                &self.buffer,
                0,
                None,
                std::ptr::from_ref(value).cast(),
                0,
                0,
            );
        }
        Some(self.buffer.clone())
    }
}

fn sampler(device: &ID3D11Device, filter: D3D11_FILTER) -> anyhow::Result<ID3D11SamplerState> {
    let mut sampler = None;
    // SAFETY: the live engine device, and a valid description.
    unsafe {
        device.CreateSamplerState(
            &D3D11_SAMPLER_DESC {
                Filter: filter,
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
    }
    .context("views: creating a sampler")?;
    sampler.context("views: no sampler was created")
}
