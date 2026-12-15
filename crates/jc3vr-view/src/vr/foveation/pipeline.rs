//! The foveation pipeline: its shaders and D3D states, built lazily on first use and torn down with
//! the runtime, and the mask-write and fill-in passes it draws under the engine's immediate context.

use std::ptr::addr_of;

use anyhow::Context as _;
use jc3gi::graphics_engine::device::Device;
use parking_lot::Mutex;
use windows::Win32::{
    Graphics::{
        Direct3D::D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST,
        Direct3D11::{
            D3D11_BIND_CONSTANT_BUFFER, D3D11_BIND_SHADER_RESOURCE, D3D11_BUFFER_DESC,
            D3D11_COMPARISON_ALWAYS, D3D11_COMPARISON_EQUAL, D3D11_CULL_NONE,
            D3D11_DEPTH_STENCIL_DESC, D3D11_DEPTH_STENCILOP_DESC, D3D11_DEPTH_WRITE_MASK_ZERO,
            D3D11_FILL_SOLID, D3D11_RASTERIZER_DESC, D3D11_STENCIL_OP_KEEP,
            D3D11_STENCIL_OP_REPLACE, D3D11_STENCIL_OP_ZERO, D3D11_TEXTURE2D_DESC,
            D3D11_USAGE_DEFAULT, D3D11_VIEWPORT, ID3D11Buffer, ID3D11DepthStencilState,
            ID3D11DepthStencilView, ID3D11Device, ID3D11DeviceContext, ID3D11PixelShader,
            ID3D11RasterizerState, ID3D11RenderTargetView, ID3D11ShaderResourceView,
            ID3D11Texture2D, ID3D11VertexShader,
        },
        Dxgi::Common::{DXGI_FORMAT, DXGI_SAMPLE_DESC},
    },
    System::Threading::{EnterCriticalSection, LeaveCriticalSection},
};

use crate::vr::foveation::{
    FoveationParams, MASK_BIT,
    d3d::{capture_state, resource_as_texture, restore_state, view_ptr},
    pass_constants,
};

/// The committed, precompiled foveation shaders. The vertex shader is the shared fullscreen-triangle from
/// the capture composite; the pixel shaders are foveation-specific.
const VERTEX_DXBC: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/shaders/capture_vs.dxbc"
));
const MASK_DXBC: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/shaders/foveation_mask_ps.dxbc"
));
const FILL_DXBC: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/shaders/foveation_fill_ps.dxbc"
));

/// The foveation pipeline singleton, built lazily on first use and torn down with the runtime. Holds COM
/// objects, which `windows` marks `Send`/`Sync`, so a `Mutex` static is sound.
pub(super) static FOVEATION: Mutex<Option<Foveation>> = Mutex::new(None);

/// Acquire the engine device and immediate context, run `body` under the context mutex, and return its
/// result. Mirrors [`crate::vr::blit`]'s context discipline.
pub(super) fn with_context<T>(
    body: impl FnOnce(&Device, &ID3D11DeviceContext) -> anyhow::Result<T>,
) -> anyhow::Result<T> {
    let ge = unsafe { jc3gi::graphics_engine::graphics_engine::GraphicsEngine::get() }
        .context("foveation: the graphics engine is unavailable")?;
    let device =
        unsafe { ge.m_Device.as_ref() }.context("foveation: the graphics device is unavailable")?;
    let context = unsafe { device.m_Context.as_ref() }
        .context("foveation: the graphics context is unavailable")?;
    unsafe {
        EnterCriticalSection(context.m_Mutex);
        let result = body(device, &context.m_Context);
        LeaveCriticalSection(context.m_Mutex);
        result
    }
}

/// The foveation pipeline: shaders, the two full-screen depth-stencil / rasterizer states, the per-pass
/// constant buffer, the fill-in colour copy target, and caches of the views over the engine's main
/// surfaces (keyed by texture pointer so a resize rebuilds them).
pub(super) struct Foveation {
    vertex_shader: ID3D11VertexShader,
    mask_shader: ID3D11PixelShader,
    fill_shader: ID3D11PixelShader,
    /// Writes the mask bit where the mask shader keeps the fragment (REPLACE on pass, depth off).
    mask_state: ID3D11DepthStencilState,
    /// Passes only the pixels carrying the mask bit, writing nothing (depth off).
    fill_state: ID3D11DepthStencilState,
    /// Clears the mask bit on the pixels the mask shader keeps (the dropped ones), whatever the
    /// stencil held before (depth off).
    clear_state: ID3D11DepthStencilState,
    rasterizer: ID3D11RasterizerState,
    /// The `FoveationParams` constant buffer (`b0`), updated per pass.
    params_cb: ID3D11Buffer,
    /// The mask bit the current `mask_state` was built for; a config change rebuilds it.
    mask_state_bit: u32,
    /// The fill-in colour copy: a scratch texture and its SRV, rebuilt on a size/pointer change.
    copy: Option<FillCopy>,
}

/// The scratch colour copy the fill-in pass reads while writing the main colour buffer.
struct FillCopy {
    texture: ID3D11Texture2D,
    srv: ID3D11ShaderResourceView,
    width: u32,
    height: u32,
    format: i32,
}

impl Foveation {
    pub(super) fn new(device: &Device) -> anyhow::Result<Self> {
        let d3d = &device.m_Device;
        // SAFETY: `d3d` is the live engine device; the descriptors are valid for these calls.
        unsafe {
            let mut vertex_shader = None;
            d3d.CreateVertexShader(VERTEX_DXBC, None, Some(&mut vertex_shader))
                .context("foveation: creating the vertex shader")?;
            let vertex_shader =
                vertex_shader.context("foveation: the vertex shader was not created")?;

            let mut mask_shader = None;
            d3d.CreatePixelShader(MASK_DXBC, None, Some(&mut mask_shader))
                .context("foveation: creating the mask pixel shader")?;
            let mask_shader =
                mask_shader.context("foveation: the mask pixel shader was not created")?;

            let mut fill_shader = None;
            d3d.CreatePixelShader(FILL_DXBC, None, Some(&mut fill_shader))
                .context("foveation: creating the fill pixel shader")?;
            let fill_shader =
                fill_shader.context("foveation: the fill pixel shader was not created")?;

            let mask_state_bit = MASK_BIT;
            let mask_state = create_mask_state(d3d, mask_state_bit)?;
            let fill_state = create_fill_state(d3d, mask_state_bit)?;
            let clear_state = create_clear_state(d3d, mask_state_bit)?;

            let mut rasterizer = None;
            d3d.CreateRasterizerState(
                &D3D11_RASTERIZER_DESC {
                    FillMode: D3D11_FILL_SOLID,
                    CullMode: D3D11_CULL_NONE,
                    ..Default::default()
                },
                Some(&mut rasterizer),
            )
            .context("foveation: creating the rasterizer state")?;
            let rasterizer =
                rasterizer.context("foveation: the rasterizer state was not created")?;

            let params_cb = create_params_cb(d3d)?;

            Ok(Self {
                vertex_shader,
                mask_shader,
                fill_shader,
                mask_state,
                fill_state,
                clear_state,
                rasterizer,
                params_cb,
                mask_state_bit,
                copy: None,
            })
        }
    }

    /// Write the mask bit into the main depth surface's stencil for the dropped peripheral pixels.
    ///
    /// # Safety
    /// `context` must be the live engine immediate context, held under its mutex.
    pub(super) unsafe fn mask_write(
        &mut self,
        device: &Device,
        context: &ID3D11DeviceContext,
        params: FoveationParams,
    ) -> anyhow::Result<()> {
        self.ensure_states(device, params.mask_bit)?;
        let (dsv, width, height) = self.main_depth()?;
        unsafe {
            let backup = capture_state(context);
            self.update_params(context, params, width, height);
            context.OMSetRenderTargets(None, Some(&dsv));
            context.OMSetDepthStencilState(&self.mask_state, params.mask_bit);
            self.bind_fullscreen(context, &self.mask_shader, width, height);
            context.Draw(3, 0);
            restore_state(context, &backup);
        }
        Ok(())
    }

    /// Reconstruct the dropped peripheral pixels in the main colour buffer from their kept neighbours.
    ///
    /// # Safety
    /// `context` must be the live engine immediate context, held under its mutex.
    pub(super) unsafe fn fill_in(
        &mut self,
        device: &Device,
        context: &ID3D11DeviceContext,
        params: FoveationParams,
        stenciled: bool,
    ) -> anyhow::Result<()> {
        self.ensure_states(device, params.mask_bit)?;
        let dsv = self.main_depth()?.0;
        let stenciled_view = stenciled.then_some(dsv.clone());
        let (rtv, color_tex, width, height, format) = self.main_color()?;
        let srv = self.ensure_copy(device, &color_tex, width, height, format)?;
        unsafe {
            // Snapshot the shaded colour so the fill can read neighbours while writing the same buffer.
            let copy_tex = self
                .copy
                .as_ref()
                .expect("the fill copy was just ensured")
                .texture
                .clone();
            context.CopyResource(&copy_tex, &color_tex);
            let backup = capture_state(context);
            self.update_params(context, params, width, height);
            context.OMSetRenderTargets(Some(&[Some(rtv.clone())]), stenciled_view.as_ref());
            if stenciled {
                context.OMSetDepthStencilState(&self.fill_state, params.mask_bit);
            } else {
                context.OMSetDepthStencilState(None, 0);
            }
            self.bind_fullscreen(context, &self.fill_shader, width, height);
            context.PSSetShaderResources(0, Some(&[Some(srv.clone())]));
            context.Draw(3, 0);
            context.PSSetShaderResources(0, Some(&[None]));
            if !stenciled {
                // The mask bit may have been overwritten since the mask-write; clear it on every
                // dropped pixel wherever it still is, so later passes see the stencil as the
                // engine left it.
                context.OMSetRenderTargets(None, Some(&dsv));
                context.OMSetDepthStencilState(&self.clear_state, 0);
                self.bind_fullscreen(context, &self.mask_shader, width, height);
                context.Draw(3, 0);
            }
            restore_state(context, &backup);
        }
        Ok(())
    }

    /// Bind the shared full-screen pipeline state (input assembler, shaders, rasterizer, viewport, params
    /// buffer) for a foveation pass. The output-merger targets and any SRVs are set by the caller.
    ///
    /// # Safety
    /// `context` must be the live engine immediate context, held under its mutex.
    unsafe fn bind_fullscreen(
        &self,
        context: &ID3D11DeviceContext,
        pixel_shader: &ID3D11PixelShader,
        width: u32,
        height: u32,
    ) {
        unsafe {
            context.RSSetViewports(Some(&[D3D11_VIEWPORT {
                TopLeftX: 0.0,
                TopLeftY: 0.0,
                Width: width as f32,
                Height: height as f32,
                MinDepth: 0.0,
                MaxDepth: 1.0,
            }]));
            context.IASetInputLayout(None);
            context.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            context.VSSetShader(&self.vertex_shader, None);
            context.PSSetShader(pixel_shader, None);
            context.PSSetConstantBuffers(0, Some(&[Some(self.params_cb.clone())]));
            context.RSSetState(&self.rasterizer);
            // Opaque blend, explicitly: this raw pass otherwise inherits whatever blend state the
            // engine's last block left on the context. An inherited additive/alpha state makes the
            // fill *add* its full-screen reconstruction on top of the already-shaded scene instead
            // of replacing the dropped pixels -- a whole-frame ~2x brightness step that latches for
            // as long as the scene keeps handing this pass the same leftover state (the
            // pose-latched global brightness flips).
            context.OMSetBlendState(None, None, 0xFFFF_FFFF);
        }
    }

    /// Ensure the mask-write, fill-in, and clear states match `mask_bit`, rebuilding them when it
    /// changed.
    fn ensure_states(&mut self, device: &Device, mask_bit: u32) -> anyhow::Result<()> {
        if mask_bit != self.mask_state_bit {
            let d3d = &device.m_Device;
            self.mask_state = unsafe { create_mask_state(d3d, mask_bit)? };
            self.fill_state = unsafe { create_fill_state(d3d, mask_bit)? };
            self.clear_state = unsafe { create_clear_state(d3d, mask_bit)? };
            self.mask_state_bit = mask_bit;
        }
        Ok(())
    }

    /// Update the params constant buffer for this pass.
    ///
    /// # Safety
    /// `context` must be the live engine immediate context, held under its mutex.
    unsafe fn update_params(
        &self,
        context: &ID3D11DeviceContext,
        params: FoveationParams,
        width: u32,
        height: u32,
    ) {
        let data = pass_constants(&params, width, height);
        unsafe {
            context.UpdateSubresource(&self.params_cb, 0, None, data.as_ptr().cast(), 0, 0);
        }
    }

    /// The depth-stencil view over the engine's main depth surface, with its pixel dimensions.
    fn main_depth(&self) -> anyhow::Result<(ID3D11DepthStencilView, u32, u32)> {
        let ge = unsafe { jc3gi::graphics_engine::graphics_engine::GraphicsEngine::get() }
            .context("foveation: the graphics engine is unavailable")?;
        let tex = unsafe { ge.m_MainDepthTexture.as_ref() }
            .context("foveation: the main depth texture is unavailable")?;
        let dsv = view_ptr::<ID3D11DepthStencilView>(addr_of!(tex.m_DSV))
            .context("foveation: the main depth texture has no depth-stencil view")?;
        Ok((dsv, u32::from(tex.m_Width), u32::from(tex.m_Height)))
    }

    /// The render-target view over the engine's main colour buffer, the colour texture itself, its
    /// dimensions, and its `DXGI_FORMAT`.
    fn main_color(
        &self,
    ) -> anyhow::Result<(ID3D11RenderTargetView, ID3D11Texture2D, u32, u32, i32)> {
        let ge = unsafe { jc3gi::graphics_engine::graphics_engine::GraphicsEngine::get() }
            .context("foveation: the graphics engine is unavailable")?;
        let tex = unsafe { ge.m_MainColorBuffer.as_ref() }
            .context("foveation: the main colour buffer is unavailable")?;
        let rtv = view_ptr::<ID3D11RenderTargetView>(addr_of!(tex.m_RTV))
            .context("foveation: the main colour buffer has no render-target view")?;
        let color_tex = resource_as_texture(addr_of!(tex.m_Texture))
            .context("foveation: the main colour buffer has no backing texture")?;
        Ok((
            rtv,
            color_tex,
            u32::from(tex.m_Width),
            u32::from(tex.m_Height),
            tex.m_Format as i32,
        ))
    }

    /// Ensure the fill-in colour copy matches the main colour buffer's size/format, (re)creating it if
    /// not, and return its SRV.
    fn ensure_copy(
        &mut self,
        device: &Device,
        color_tex: &ID3D11Texture2D,
        width: u32,
        height: u32,
        format: i32,
    ) -> anyhow::Result<ID3D11ShaderResourceView> {
        if let Some(copy) = &self.copy
            && copy.width == width
            && copy.height == height
            && copy.format == format
        {
            return Ok(copy.srv.clone());
        }
        let _ = color_tex;
        let d3d = &device.m_Device;
        let desc = D3D11_TEXTURE2D_DESC {
            Width: width,
            Height: height,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT(format),
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
            CPUAccessFlags: 0,
            MiscFlags: 0,
        };
        let mut texture = None;
        unsafe { d3d.CreateTexture2D(&desc, None, Some(&mut texture)) }
            .context("foveation: creating the fill-in colour copy texture")?;
        let texture =
            texture.context("foveation: the fill-in colour copy texture was not created")?;
        let mut srv = None;
        unsafe { d3d.CreateShaderResourceView(&texture, None, Some(&mut srv)) }
            .context("foveation: creating the fill-in colour copy view")?;
        let srv = srv.context("foveation: the fill-in colour copy view was not created")?;
        self.copy = Some(FillCopy {
            texture,
            srv: srv.clone(),
            width,
            height,
            format,
        });
        Ok(srv)
    }
}

/// Build the mask-write depth-stencil state: depth off, stencil enabled, `ALWAYS` pass, `REPLACE` on pass
/// through `mask_bit`, so the fragments the mask shader keeps receive the mask bit and the rest (which it
/// `discard`s) keep their cleared stencil.
///
/// # Safety
/// `d3d` must be the live engine device.
unsafe fn create_mask_state(
    d3d: &ID3D11Device,
    mask_bit: u32,
) -> anyhow::Result<ID3D11DepthStencilState> {
    let op = D3D11_DEPTH_STENCILOP_DESC {
        StencilFailOp: D3D11_STENCIL_OP_KEEP,
        StencilDepthFailOp: D3D11_STENCIL_OP_KEEP,
        StencilPassOp: D3D11_STENCIL_OP_REPLACE,
        StencilFunc: D3D11_COMPARISON_ALWAYS,
    };
    let desc = D3D11_DEPTH_STENCIL_DESC {
        DepthEnable: false.into(),
        DepthWriteMask: D3D11_DEPTH_WRITE_MASK_ZERO,
        DepthFunc: D3D11_COMPARISON_ALWAYS,
        StencilEnable: true.into(),
        StencilReadMask: 0,
        StencilWriteMask: (mask_bit & 0xFF) as u8,
        FrontFace: op,
        BackFace: op,
    };
    let mut state = None;
    unsafe { d3d.CreateDepthStencilState(&desc, Some(&mut state)) }
        .context("foveation: creating the mask-write depth-stencil state")?;
    state.context("foveation: the mask-write depth-stencil state was not created")
}

/// Create the fill-in's depth-stencil state: the stencil test passes only where the mask bit is set
/// (`EQUAL` against a reference of the mask bit through the mask bit), and the pass operation zeroes
/// the masked bits, so every pixel the fill-in reconstructs leaves with the mask bit clear.
///
/// # Safety
/// `d3d` must be the live engine device.
unsafe fn create_fill_state(
    d3d: &ID3D11Device,
    mask_bit: u32,
) -> anyhow::Result<ID3D11DepthStencilState> {
    let op = D3D11_DEPTH_STENCILOP_DESC {
        StencilFailOp: D3D11_STENCIL_OP_KEEP,
        StencilDepthFailOp: D3D11_STENCIL_OP_KEEP,
        StencilPassOp: D3D11_STENCIL_OP_ZERO,
        StencilFunc: D3D11_COMPARISON_EQUAL,
    };
    let desc = D3D11_DEPTH_STENCIL_DESC {
        DepthEnable: false.into(),
        DepthWriteMask: D3D11_DEPTH_WRITE_MASK_ZERO,
        DepthFunc: D3D11_COMPARISON_ALWAYS,
        StencilEnable: true.into(),
        StencilReadMask: (mask_bit & 0xFF) as u8,
        StencilWriteMask: (mask_bit & 0xFF) as u8,
        FrontFace: op,
        BackFace: op,
    };
    let mut state = None;
    unsafe { d3d.CreateDepthStencilState(&desc, Some(&mut state)) }
        .context("foveation: creating the fill-in depth-stencil state")?;
    state.context("foveation: the fill-in depth-stencil state was not created")
}

/// Create the clear state for the unstenciled fill-in: draws every fragment the mask shader keeps
/// (the dropped ones) and zeroes the masked bits through the mask bit, whatever the stencil held.
///
/// # Safety
/// `d3d` must be the live engine device.
unsafe fn create_clear_state(
    d3d: &ID3D11Device,
    mask_bit: u32,
) -> anyhow::Result<ID3D11DepthStencilState> {
    let op = D3D11_DEPTH_STENCILOP_DESC {
        StencilFailOp: D3D11_STENCIL_OP_KEEP,
        StencilDepthFailOp: D3D11_STENCIL_OP_KEEP,
        StencilPassOp: D3D11_STENCIL_OP_ZERO,
        StencilFunc: D3D11_COMPARISON_ALWAYS,
    };
    let desc = D3D11_DEPTH_STENCIL_DESC {
        DepthEnable: false.into(),
        DepthWriteMask: D3D11_DEPTH_WRITE_MASK_ZERO,
        DepthFunc: D3D11_COMPARISON_ALWAYS,
        StencilEnable: true.into(),
        StencilReadMask: 0,
        StencilWriteMask: (mask_bit & 0xFF) as u8,
        FrontFace: op,
        BackFace: op,
    };
    let mut state = None;
    unsafe { d3d.CreateDepthStencilState(&desc, Some(&mut state)) }
        .context("foveation: creating the mask-bit clear depth-stencil state")?;
    state.context("foveation: the mask-bit clear depth-stencil state was not created")
}

/// Create the 32-byte `FoveationParams` constant buffer (`b0`).
///
/// # Safety
/// `d3d` must be the live engine device.
unsafe fn create_params_cb(d3d: &ID3D11Device) -> anyhow::Result<ID3D11Buffer> {
    let mut buffer = None;
    unsafe {
        d3d.CreateBuffer(
            &D3D11_BUFFER_DESC {
                ByteWidth: std::mem::size_of::<[f32; 16]>() as u32,
                Usage: D3D11_USAGE_DEFAULT,
                BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
                CPUAccessFlags: 0,
                MiscFlags: 0,
                StructureByteStride: 0,
            },
            None,
            Some(&mut buffer),
        )
    }
    .context("foveation: creating the params constant buffer")?;
    buffer.context("foveation: the params constant buffer was not created")
}
