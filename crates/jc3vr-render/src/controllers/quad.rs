//! What the passes that draw a flat thing of the mod's own onto an eye's final image share: the fixed
//! pipeline of a quad without a depth target, its constants, and the view of the image.
//!
//! The rasterizer does not clip against the near plane, since such a thing can be nearer the eye than the
//! engine's. What is before it covers it through the scene's depth, which the pass's own shader reads.

use anyhow::Context as _;
use windows::{
    Win32::Graphics::{
        Direct3D::D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP,
        Direct3D11::{
            D3D11_BIND_CONSTANT_BUFFER, D3D11_BLEND_DESC, D3D11_BLEND_INV_SRC_ALPHA,
            D3D11_BLEND_ONE, D3D11_BLEND_OP_ADD, D3D11_BLEND_SRC_ALPHA, D3D11_BUFFER_DESC,
            D3D11_COLOR_WRITE_ENABLE_ALL, D3D11_COMPARISON_NEVER, D3D11_CPU_ACCESS_WRITE,
            D3D11_CULL_NONE, D3D11_DEPTH_STENCIL_DESC, D3D11_FILL_SOLID,
            D3D11_FILTER_MIN_MAG_MIP_LINEAR, D3D11_MAP_WRITE_DISCARD, D3D11_MAPPED_SUBRESOURCE,
            D3D11_RASTERIZER_DESC, D3D11_RENDER_TARGET_BLEND_DESC, D3D11_SAMPLER_DESC,
            D3D11_TEXTURE_ADDRESS_CLAMP, D3D11_USAGE_DYNAMIC, D3D11_VIEWPORT, ID3D11BlendState,
            ID3D11Buffer, ID3D11DepthStencilState, ID3D11Device, ID3D11DeviceContext,
            ID3D11RasterizerState, ID3D11RenderTargetView, ID3D11Resource, ID3D11SamplerState,
        },
    },
    core::Interface as _,
};

use crate::stereo::single_pass::{collapse_ui_eye_override, set_ui_viewport_raw};

/// The fixed pipeline of a quad.
pub(super) struct QuadPipeline {
    /// Straight alpha, for an antialiased edge.
    pub(super) blend: ID3D11BlendState,
    pub(super) sampler: ID3D11SamplerState,
    rasterizer: ID3D11RasterizerState,
    depth_stencil: ID3D11DepthStencilState,
}

impl QuadPipeline {
    pub(super) fn new(d3d: &ID3D11Device) -> anyhow::Result<Self> {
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
        let (mut blend, mut rasterizer) = (None, None);
        let (mut depth_stencil, mut sampler) = (None, None);
        // SAFETY: `d3d` is the live engine device; the descriptors are valid for these calls.
        unsafe {
            d3d.CreateBlendState(&blend_desc, Some(&mut blend))
                .context("quad: creating the blend state")?;
            // The default's `DepthClipEnable` is false.
            d3d.CreateRasterizerState(
                &D3D11_RASTERIZER_DESC {
                    FillMode: D3D11_FILL_SOLID,
                    CullMode: D3D11_CULL_NONE,
                    ..Default::default()
                },
                Some(&mut rasterizer),
            )
            .context("quad: creating the rasterizer state")?;
            d3d.CreateDepthStencilState(
                &D3D11_DEPTH_STENCIL_DESC::default(),
                Some(&mut depth_stencil),
            )
            .context("quad: creating the depth-stencil state")?;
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
            .context("quad: creating the sampler")?;
        }
        Ok(Self {
            blend: blend.context("quad: no blend state was created")?,
            sampler: sampler.context("quad: no sampler was created")?,
            rasterizer: rasterizer.context("quad: no rasterizer state was created")?,
            depth_stencil: depth_stencil.context("quad: no depth-stencil state was created")?,
        })
    }

    /// Bind everything but the shaders, their resources, the target, and the blend for a quad of four
    /// vertices through `viewport`.
    ///
    /// # Safety
    ///
    /// `context` must be the caller-locked immediate context, its state saved.
    pub(super) unsafe fn bind(&self, context: &ID3D11DeviceContext, viewport: &D3D11_VIEWPORT) {
        // SAFETY: every bound object is ours, on the context of this function's contract.
        unsafe {
            match collapse_ui_eye_override() {
                // The collapse detours the plain viewport call; bind this eye's half through the
                // original.
                Some(_) => set_ui_viewport_raw(context, viewport),
                None => context.RSSetViewports(Some(&[*viewport])),
            }
            context.OMSetDepthStencilState(&self.depth_stencil, 0);
            context.RSSetState(&self.rasterizer);
            context.IASetInputLayout(None);
            context.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP);
        }
    }
}

/// A dynamic constant buffer that holds a `T`.
pub(super) fn constant_buffer<T>(d3d: &ID3D11Device) -> anyhow::Result<ID3D11Buffer> {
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
    .context("quad: creating a constant buffer")?;
    buffer.context("quad: no constant buffer was created")
}

/// Write `value` to `buffer`.
///
/// # Safety
///
/// `context` must be the caller-locked immediate context, and `buffer` one [`constant_buffer`] made
/// for a `T` on its device.
pub(super) unsafe fn upload<T: Copy>(
    context: &ID3D11DeviceContext,
    buffer: &ID3D11Buffer,
    value: &T,
) -> anyhow::Result<()> {
    // SAFETY: per this function's contract, the mapped buffer is writable and holds a `T`.
    unsafe {
        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        context
            .Map(buffer, 0, D3D11_MAP_WRITE_DISCARD, 0, Some(&mut mapped))
            .context("quad: mapping a constant buffer")?;
        std::ptr::write(mapped.pData.cast::<T>(), *value);
        context.Unmap(buffer, 0);
    }
    Ok(())
}

/// The render-target view of the last target, kept with the resource it views.
pub(super) struct TargetView(Option<(ID3D11Resource, ID3D11RenderTargetView)>);

impl TargetView {
    pub(super) const fn new() -> Self {
        Self(None)
    }

    /// The view of `target`, created when the target changes.
    pub(super) fn of(
        &mut self,
        d3d: &ID3D11Device,
        target: &ID3D11Resource,
    ) -> anyhow::Result<ID3D11RenderTargetView> {
        if let Some((resource, view)) = &self.0
            && resource.as_raw() == target.as_raw()
        {
            return Ok(view.clone());
        }
        let mut view = None;
        // SAFETY: `target` is the engine's render-target-capable back buffer.
        unsafe { d3d.CreateRenderTargetView(target, None, Some(&mut view)) }
            .context("quad: creating the back buffer's render-target view")?;
        let view = view.context("quad: no render-target view was created")?;
        self.0 = Some((target.clone(), view.clone()));
        Ok(view)
    }
}
