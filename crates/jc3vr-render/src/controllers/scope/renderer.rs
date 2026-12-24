//! The lens's D3D11 pipeline: each eye's image copied before the overlay draws, and the lens disc
//! drawn over each eye's final back buffer by `shaders/scope_lens_vs.hlsl` and
//! `shaders/scope_lens_ps.hlsl`, sampling one of the copies or the scope's own view.
//!
//! No depth target is bound, and the rasterizer does not clip against the near plane: a lens at the
//! eye is nearer than the engine's near plane. What is before the lens covers it through a mask
//! ([`mask`](crate::controllers::scope::mask)), drawn by the same vertex shader and
//! `shaders/scope_lens_mask_ps.hlsl`.
//!
//! The draws save the pipeline state they change and restore it afterwards, except the viewport,
//! which every mod draw at this seam sets itself (see the overlay's renderer).

use std::time::Instant;

use anyhow::Context as _;
use jc3gi::graphics_engine::texture::Texture;
use jc3vr_view::controllers::lens_frame::{EyeCamera, LensConstants};
use windows::{
    Win32::Graphics::{
        Direct3D::D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP,
        Direct3D11::{
            D3D11_BIND_CONSTANT_BUFFER, D3D11_BIND_SHADER_RESOURCE, D3D11_BLEND_DESC,
            D3D11_BLEND_INV_SRC_ALPHA, D3D11_BLEND_ONE, D3D11_BLEND_OP_ADD, D3D11_BLEND_SRC_ALPHA,
            D3D11_BOX, D3D11_BUFFER_DESC, D3D11_COLOR_WRITE_ENABLE_ALL, D3D11_COMPARISON_NEVER,
            D3D11_CPU_ACCESS_WRITE, D3D11_CULL_NONE, D3D11_DEPTH_STENCIL_DESC, D3D11_FILL_SOLID,
            D3D11_FILTER_MIN_MAG_MIP_LINEAR, D3D11_MAP_WRITE_DISCARD, D3D11_MAPPED_SUBRESOURCE,
            D3D11_RASTERIZER_DESC, D3D11_RENDER_TARGET_BLEND_DESC, D3D11_SAMPLER_DESC,
            D3D11_TEXTURE_ADDRESS_CLAMP, D3D11_TEXTURE2D_DESC, D3D11_USAGE_DEFAULT,
            D3D11_USAGE_DYNAMIC, D3D11_VIEWPORT, ID3D11BlendState, ID3D11Buffer,
            ID3D11DepthStencilState, ID3D11Device, ID3D11DeviceContext, ID3D11PixelShader,
            ID3D11RasterizerState, ID3D11RenderTargetView, ID3D11Resource, ID3D11SamplerState,
            ID3D11ShaderResourceView, ID3D11Texture2D, ID3D11VertexShader,
        },
        Dxgi::Common::{DXGI_FORMAT, DXGI_SAMPLE_DESC},
    },
    core::Interface as _,
};

use crate::controllers::{
    draw_state::DrawStateGuard,
    scope::mask::{EyeMask, MaskConstants, Region},
};

/// One eye's copied image.
pub struct EyeCopy {
    texture: ID3D11Texture2D,
    pub view: ID3D11ShaderResourceView,
    width: u32,
    height: u32,
    format: DXGI_FORMAT,
    pub image: EyeImage,
}

/// One eye's image on a target.
#[derive(Debug, Copy, Clone, PartialEq)]
pub struct EyeImage {
    pub region: EyeRegion,
    /// The camera it was rendered with.
    pub camera: EyeCamera,
    /// When it was copied.
    pub taken: Instant,
}

/// The part of the target that holds one eye's image: `width` pixels from `left`.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub struct EyeRegion {
    pub left: u32,
    pub width: u32,
}

/// What one eye's draw of the lens needs besides the renderer.
pub(super) struct LensPass<'a> {
    pub eye: usize,
    /// The eye's final back buffer.
    pub target: &'a ID3D11Resource,
    pub viewport: D3D11_VIEWPORT,
    pub lens: LensConstants,
    /// What the lens shows, or `None` for black.
    pub picture: Option<ID3D11ShaderResourceView>,
}

/// What one eye's mask needs besides the renderer.
pub(super) struct MaskPass<'a> {
    pub eye: usize,
    pub scene_depth: &'a ID3D11ShaderResourceView,
    /// The eye's viewport on its final back buffer, which the lens is drawn through.
    pub viewport: D3D11_VIEWPORT,
    /// The part of the back buffer the lens covers.
    pub region: Region,
    pub lens: LensConstants,
    pub mask: MaskConstants,
}

/// The lens pipeline, the eyes' copies, and their masks.
pub struct Renderer {
    vertex_shader: ID3D11VertexShader,
    pixel_shader: ID3D11PixelShader,
    mask_shader: ID3D11PixelShader,
    blend: ID3D11BlendState,
    rasterizer: ID3D11RasterizerState,
    depth_stencil: ID3D11DepthStencilState,
    sampler: ID3D11SamplerState,
    constants: ID3D11Buffer,
    mask_constants: ID3D11Buffer,
    copies: [Option<EyeCopy>; 2],
    masks: [Option<EyeMask>; 2],
    /// The render-target view of the last target, kept with the resource it views.
    target: Option<(ID3D11Resource, ID3D11RenderTargetView)>,
}

impl Renderer {
    pub fn new(d3d: &ID3D11Device) -> anyhow::Result<Self> {
        // SAFETY: `d3d` is the live engine device; the descriptors below are valid for these calls.
        unsafe {
            let mut vertex_shader = None;
            d3d.CreateVertexShader(VERTEX_DXBC, None, Some(&mut vertex_shader))
                .context("scope lens: creating the vertex shader")?;
            let mut pixel_shader = None;
            d3d.CreatePixelShader(PIXEL_DXBC, None, Some(&mut pixel_shader))
                .context("scope lens: creating the pixel shader")?;
            let mut mask_shader = None;
            d3d.CreatePixelShader(MASK_DXBC, None, Some(&mut mask_shader))
                .context("scope lens: creating the mask's pixel shader")?;

            // Straight alpha, for the antialiased rim.
            let mut blend_desc = D3D11_BLEND_DESC::default();
            blend_desc.RenderTarget[0] = D3D11_RENDER_TARGET_BLEND_DESC {
                BlendEnable: true.into(),
                SrcBlend: D3D11_BLEND_SRC_ALPHA,
                DestBlend: D3D11_BLEND_INV_SRC_ALPHA,
                BlendOp: D3D11_BLEND_OP_ADD,
                SrcBlendAlpha: D3D11_BLEND_ONE,
                DestBlendAlpha: D3D11_BLEND_INV_SRC_ALPHA,
                BlendOpAlpha: D3D11_BLEND_OP_ADD,
                RenderTargetWriteMask: D3D11_COLOR_WRITE_ENABLE_ALL.0 as u8,
            };
            let mut blend = None;
            d3d.CreateBlendState(&blend_desc, Some(&mut blend))
                .context("scope lens: creating the blend state")?;

            // Depth clipping off (the default's `DepthClipEnable` is false), so the lens nearer than
            // the near plane still draws.
            let mut rasterizer = None;
            d3d.CreateRasterizerState(
                &D3D11_RASTERIZER_DESC {
                    FillMode: D3D11_FILL_SOLID,
                    CullMode: D3D11_CULL_NONE,
                    ..Default::default()
                },
                Some(&mut rasterizer),
            )
            .context("scope lens: creating the rasterizer state")?;

            let mut depth_stencil = None;
            d3d.CreateDepthStencilState(
                &D3D11_DEPTH_STENCIL_DESC::default(),
                Some(&mut depth_stencil),
            )
            .context("scope lens: creating the depth-stencil state")?;

            let mut sampler = None;
            d3d.CreateSamplerState(
                &D3D11_SAMPLER_DESC {
                    Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR,
                    AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
                    AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
                    AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
                    MipLODBias: 0.0,
                    MaxAnisotropy: 1,
                    ComparisonFunc: D3D11_COMPARISON_NEVER,
                    BorderColor: [0.0; 4],
                    MinLOD: 0.0,
                    MaxLOD: f32::MAX,
                },
                Some(&mut sampler),
            )
            .context("scope lens: creating the sampler")?;

            Ok(Self {
                vertex_shader: vertex_shader.context("scope lens: no vertex shader was created")?,
                pixel_shader: pixel_shader.context("scope lens: no pixel shader was created")?,
                mask_shader: mask_shader.context("scope lens: no mask shader was created")?,
                blend: blend.context("scope lens: no blend state was created")?,
                rasterizer: rasterizer.context("scope lens: no rasterizer state was created")?,
                depth_stencil: depth_stencil
                    .context("scope lens: no depth-stencil state was created")?,
                sampler: sampler.context("scope lens: no sampler was created")?,
                constants: constant_buffer::<LensConstants>(d3d)?,
                mask_constants: constant_buffer::<MaskConstants>(d3d)?,
                copies: [None, None],
                masks: [None, None],
                target: None,
            })
        }
    }

    /// Copy `eye`'s `image` off `target`. The caller must hold the engine context mutex.
    pub fn capture(
        &mut self,
        d3d: &ID3D11Device,
        context: &ID3D11DeviceContext,
        target: &Texture,
        eye: usize,
        image: EyeImage,
    ) -> anyhow::Result<()> {
        let region = image.region;
        let source: ID3D11Texture2D = target
            .m_Texture
            .cast()
            .context("scope lens: the back buffer is not a 2D texture")?;
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        // SAFETY: `source` is the engine's live back buffer.
        unsafe { source.GetDesc(&mut desc) };
        if region.width == 0 || region.left + region.width > desc.Width || desc.Height == 0 {
            anyhow::bail!(
                "scope lens: the eye region {region:?} does not fit a {}x{} back buffer",
                desc.Width,
                desc.Height
            );
        }
        let slot = &mut self.copies[eye.min(1)];
        let reusable = slot.as_ref().is_some_and(|c| {
            c.width == region.width && c.height == desc.Height && c.format == desc.Format
        });
        if !reusable {
            *slot = Some(EyeCopy::new(d3d, desc.Height, desc.Format, image)?);
        }
        let Some(copy) = slot.as_mut() else {
            return Ok(());
        };
        let bounds = D3D11_BOX {
            left: region.left,
            top: 0,
            front: 0,
            right: region.left + region.width,
            bottom: desc.Height,
            back: 1,
        };
        // SAFETY: both textures are live, of one format, and the box lies within the source.
        unsafe {
            context.CopySubresourceRegion(&copy.texture, 0, 0, 0, 0, &source, 0, Some(&bounds));
        }
        copy.image = image;
        Ok(())
    }

    /// `eye`'s latest copy.
    pub fn copy(&self, eye: usize) -> Option<&EyeCopy> {
        self.copies[eye.min(1)].as_ref()
    }

    /// Draw the mask of an eye's lens, which the eye's next [`draw`](Self::draw) takes. The caller must
    /// hold the engine context mutex.
    pub(super) fn mask(
        &mut self,
        d3d: &ID3D11Device,
        context: &ID3D11DeviceContext,
        pass: &MaskPass<'_>,
    ) -> anyhow::Result<()> {
        let slot = &mut self.masks[pass.eye.min(1)];
        if !slot.as_ref().is_some_and(|m| m.holds(pass.region.size)) {
            *slot = Some(EyeMask::new(d3d, pass.region.size)?);
        }
        let Some(mask) = slot.as_mut() else {
            return Ok(());
        };
        mask.drawn = None;
        let constants = MaskConstants {
            origin: [pass.region.left as f32, pass.region.top as f32],
            masked: 1.0,
            ..pass.mask
        };
        let target = mask.target.clone();
        // SAFETY: every bound object is ours or the engine's live resources; the context is the
        // caller-locked immediate context, and the saved state is restored before returning.
        unsafe {
            upload(context, &self.constants, &pass.lens)?;
            upload(context, &self.mask_constants, &constants)?;

            let _state = DrawStateGuard::capture(context);
            // The mask first: it takes the scene's depth off the output, so it can be read.
            context.OMSetRenderTargets(Some(&[Some(target)]), None);
            context.OMSetBlendState(None, None, 0xffff_ffff);
            self.bind_quad(context, &pass.region.viewport(&pass.viewport));
            context.PSSetShader(&self.mask_shader, None);
            context.PSSetShaderResources(1, Some(&[Some(pass.scene_depth.clone())]));

            context.Draw(4, 0);

            context.PSSetShaderResources(1, Some(&[None]));
        }
        if let Some(mask) = &mut self.masks[pass.eye.min(1)] {
            mask.drawn = Some(constants);
        }
        Ok(())
    }

    /// Draw an eye's lens. The caller must hold the engine context mutex.
    pub(super) fn draw(
        &mut self,
        d3d: &ID3D11Device,
        context: &ID3D11DeviceContext,
        pass: &LensPass<'_>,
    ) -> anyhow::Result<()> {
        let rtv = target_view(&mut self.target, d3d, pass.target)?;
        let mask = self.masks[pass.eye.min(1)]
            .as_mut()
            .and_then(|mask| Some((mask.drawn.take()?, mask.view.clone())));
        let (constants, clear) = match mask {
            Some((constants, view)) => (constants, Some(view)),
            None => (MaskConstants::UNMASKED, None),
        };
        // SAFETY: as for the mask.
        unsafe {
            upload(context, &self.constants, &pass.lens)?;
            upload(context, &self.mask_constants, &constants)?;

            let _state = DrawStateGuard::capture(context);
            context.OMSetRenderTargets(Some(&[Some(rtv)]), None);
            context.OMSetBlendState(&self.blend, None, 0xffff_ffff);
            self.bind_quad(context, &pass.viewport);
            context.PSSetShader(&self.pixel_shader, None);
            // No picture reads as black.
            context.PSSetShaderResources(0, Some(&[pass.picture.clone(), clear]));
            context.PSSetSamplers(0, Some(&[Some(self.sampler.clone())]));

            context.Draw(4, 0);

            context.PSSetShaderResources(0, Some(&[None, None]));
        }
        Ok(())
    }

    /// Bind everything but the pixel shader and its resources for a draw of the lens's square through
    /// `viewport`.
    ///
    /// # Safety
    ///
    /// `context` must be the caller-locked immediate context, its state saved.
    unsafe fn bind_quad(&self, context: &ID3D11DeviceContext, viewport: &D3D11_VIEWPORT) {
        // SAFETY: every bound object is ours, on the context of this function's contract.
        unsafe {
            match crate::stereo::single_pass::collapse_ui_eye_override() {
                // The collapse detours the plain viewport call; bind this eye's half through the
                // original.
                Some(_) => crate::stereo::single_pass::set_ui_viewport_raw(context, viewport),
                None => context.RSSetViewports(Some(&[*viewport])),
            }
            context.OMSetDepthStencilState(&self.depth_stencil, 0);
            context.RSSetState(&self.rasterizer);
            context.IASetInputLayout(None);
            context.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP);
            let buffers = [
                Some(self.constants.clone()),
                Some(self.mask_constants.clone()),
            ];
            context.VSSetShader(&self.vertex_shader, None);
            context.VSSetConstantBuffers(0, Some(&buffers[..1]));
            context.PSSetConstantBuffers(0, Some(&buffers));
        }
    }
}

impl EyeCopy {
    fn new(
        d3d: &ID3D11Device,
        height: u32,
        format: DXGI_FORMAT,
        image: EyeImage,
    ) -> anyhow::Result<EyeCopy> {
        let width = image.region.width;
        // SAFETY: `d3d` is the live engine device; the descriptor is valid for a sampled texture.
        unsafe {
            let mut texture = None;
            d3d.CreateTexture2D(
                &D3D11_TEXTURE2D_DESC {
                    Width: width,
                    Height: height,
                    MipLevels: 1,
                    ArraySize: 1,
                    Format: format,
                    SampleDesc: DXGI_SAMPLE_DESC {
                        Count: 1,
                        Quality: 0,
                    },
                    Usage: D3D11_USAGE_DEFAULT,
                    BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
                    CPUAccessFlags: 0,
                    MiscFlags: 0,
                },
                None,
                Some(&mut texture),
            )
            .with_context(|| {
                format!("scope lens: creating a {width}x{height} copy of format {format:?}")
            })?;
            let texture: ID3D11Texture2D = texture.context("scope lens: no copy was created")?;
            let mut view = None;
            d3d.CreateShaderResourceView(&texture, None, Some(&mut view))
                .context("scope lens: creating the copy's view")?;
            Ok(EyeCopy {
                texture,
                view: view.context("scope lens: no copy view was created")?,
                width,
                height,
                format,
                image,
            })
        }
    }
}

/// The committed, precompiled lens shaders (entry point `main`).
const VERTEX_DXBC: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/shaders/scope_lens_vs.dxbc"
));
const PIXEL_DXBC: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/shaders/scope_lens_ps.dxbc"
));
const MASK_DXBC: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/shaders/scope_lens_mask_ps.dxbc"
));

/// A dynamic constant buffer that holds a `T`.
fn constant_buffer<T>(d3d: &ID3D11Device) -> anyhow::Result<ID3D11Buffer> {
    let mut buffer = None;
    // SAFETY: `d3d` is the live engine device, and the descriptor is valid for a constant buffer.
    unsafe {
        d3d.CreateBuffer(
            &D3D11_BUFFER_DESC {
                ByteWidth: size_of::<T>() as u32,
                Usage: D3D11_USAGE_DYNAMIC,
                BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
                CPUAccessFlags: D3D11_CPU_ACCESS_WRITE.0 as u32,
                MiscFlags: 0,
                StructureByteStride: 0,
            },
            None,
            Some(&mut buffer),
        )
    }
    .context("scope lens: creating a constant buffer")?;
    buffer.context("scope lens: no constant buffer was created")
}

/// Write `value` to `buffer`.
///
/// # Safety
///
/// `context` must be the caller-locked immediate context, and `buffer` one [`constant_buffer`] made
/// for a `T` on its device.
unsafe fn upload<T: Copy>(
    context: &ID3D11DeviceContext,
    buffer: &ID3D11Buffer,
    value: &T,
) -> anyhow::Result<()> {
    // SAFETY: per this function's contract, the mapped buffer is writable and holds a `T`.
    unsafe {
        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        context
            .Map(buffer, 0, D3D11_MAP_WRITE_DISCARD, 0, Some(&mut mapped))
            .context("scope lens: mapping a constant buffer")?;
        std::ptr::write(mapped.pData.cast::<T>(), *value);
        context.Unmap(buffer, 0);
    }
    Ok(())
}

/// The render-target view of `target`, created when the target changes.
fn target_view(
    cache: &mut Option<(ID3D11Resource, ID3D11RenderTargetView)>,
    d3d: &ID3D11Device,
    target: &ID3D11Resource,
) -> anyhow::Result<ID3D11RenderTargetView> {
    if let Some((resource, rtv)) = cache
        && resource.as_raw() == target.as_raw()
    {
        return Ok(rtv.clone());
    }
    let mut rtv = None;
    // SAFETY: `target` is the engine's render-target-capable back buffer.
    unsafe { d3d.CreateRenderTargetView(target, None, Some(&mut rtv)) }
        .context("scope lens: creating the back buffer's render-target view")?;
    let rtv = rtv.context("scope lens: no render-target view was created")?;
    *cache = Some((target.clone(), rtv.clone()));
    Ok(rtv)
}
