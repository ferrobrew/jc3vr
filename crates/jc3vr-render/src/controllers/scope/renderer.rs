//! The lens's D3D11 pipeline: each eye's image copied before the overlay draws, and the lens disc
//! drawn over each eye's final back buffer by `shaders/scope_lens_vs.hlsl` and
//! `shaders/scope_lens_ps.hlsl`, sampling one of the copies or the scope's own view.
//!
//! The draws take the pipeline of a flat thing without a depth target ([`crate::controllers::quad`]).
//! What is before the lens covers it through a mask ([`mask`](crate::controllers::scope::mask)), drawn by
//! the same vertex shader and `shaders/scope_lens_mask_ps.hlsl`.
//!
//! The draws save the pipeline state they change and restore it afterwards, except the viewport,
//! which every mod draw at this seam sets itself (see the overlay's renderer).

use std::time::Instant;

use anyhow::Context as _;
use jc3gi::graphics_engine::texture::Texture;
use jc3vr_view::controllers::lens_frame::{EyeCamera, LensConstants};
use windows::{
    Win32::Graphics::{
        Direct3D11::{
            D3D11_BIND_SHADER_RESOURCE, D3D11_BOX, D3D11_TEXTURE2D_DESC, D3D11_USAGE_DEFAULT,
            D3D11_VIEWPORT, ID3D11Buffer, ID3D11Device, ID3D11DeviceContext, ID3D11PixelShader,
            ID3D11Resource, ID3D11ShaderResourceView, ID3D11Texture2D, ID3D11VertexShader,
        },
        Dxgi::Common::{DXGI_FORMAT, DXGI_SAMPLE_DESC},
    },
    core::Interface as _,
};

use crate::{
    controllers::{
        draw_state::DrawStateGuard,
        quad::{QuadPipeline, TargetView, constant_buffer, upload},
        scope::mask::{EyeMask, MaskConstants, Region},
    },
    stereo::single_pass::create_own_shader,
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
    pipeline: QuadPipeline,
    constants: ID3D11Buffer,
    mask_constants: ID3D11Buffer,
    copies: [Option<EyeCopy>; 2],
    masks: [Option<EyeMask>; 2],
    target: TargetView,
}

impl Renderer {
    pub fn new(d3d: &ID3D11Device) -> anyhow::Result<Self> {
        // SAFETY: `d3d` is the live engine device; the descriptors below are valid for these calls.
        unsafe {
            let mut vertex_shader = None;
            create_own_shader(|| {
                d3d.CreateVertexShader(VERTEX_DXBC, None, Some(&mut vertex_shader))
            })
            .context("scope lens: creating the vertex shader")?;
            let mut pixel_shader = None;
            d3d.CreatePixelShader(PIXEL_DXBC, None, Some(&mut pixel_shader))
                .context("scope lens: creating the pixel shader")?;
            let mut mask_shader = None;
            d3d.CreatePixelShader(MASK_DXBC, None, Some(&mut mask_shader))
                .context("scope lens: creating the mask's pixel shader")?;

            Ok(Self {
                vertex_shader: vertex_shader.context("scope lens: no vertex shader was created")?,
                pixel_shader: pixel_shader.context("scope lens: no pixel shader was created")?,
                mask_shader: mask_shader.context("scope lens: no mask shader was created")?,
                pipeline: QuadPipeline::new(d3d)?,
                constants: constant_buffer::<LensConstants>(d3d)?,
                mask_constants: constant_buffer::<MaskConstants>(d3d)?,
                copies: [None, None],
                masks: [None, None],
                target: TargetView::new(),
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
        let rtv = self.target.of(d3d, pass.target)?;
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
            context.OMSetBlendState(&self.pipeline.blend, None, 0xffff_ffff);
            self.bind_quad(context, &pass.viewport);
            context.PSSetShader(&self.pixel_shader, None);
            // No picture reads as black.
            context.PSSetShaderResources(0, Some(&[pass.picture.clone(), clear]));
            context.PSSetSamplers(0, Some(&[Some(self.pipeline.sampler.clone())]));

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
            self.pipeline.bind(context, viewport);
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
