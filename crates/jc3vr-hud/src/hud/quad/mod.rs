//! Draw the redirected HUD texture as a lazy-follow in-scene quad, per eye, over the final image.
//!
//! The redirect ([`crate::hud`]) moves the HUD into the mod's texture and drops it from the scene
//! composite; this draws it back in as a head-relative panel that lazily follows the head's orientation with critically-damped
//! quaternion slerp. The panel sits at its own world-space orientation (the damped follow rotation),
//! positioned at the camera position + panel_forward * distance. Corners are uploaded alongside the
//! camera's per-eye view-projection matrix; the vertex shader projects each corner
//! ([`hud_quad_vs`](../shaders/hud_quad_vs.hlsl) / `hud_quad_ps`). The panel is a premultiplied-alpha
//! overlay with the depth test disabled, drawn onto the linear back buffer at the end of the eye's
//! draw.
//!
//! World-space corners are computed once per frame (eye 0) via [`compute_world_corners`] and cached
//! by [`crate::hud::state::HudState`]; both eyes then project the same world-space quad through
//! their own per-eye VP. Geometry comes from [`crate::hud::config::HudConfig`]; the panel pose
//! (head-following, or latched while an in-game modal menu is up) is chosen by
//! [`crate::hud::state::HudState::update_pose`].

use anyhow::Context as _;
use glam::{Quat, Vec3, Vec4};
use jc3gi::{
    graphics_engine::{device::Device, texture::Texture},
    types::math::Matrix4,
};
use windows::Win32::Graphics::{
    Direct3D::D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP,
    Direct3D11::{
        D3D11_BIND_CONSTANT_BUFFER, D3D11_BLEND_DESC, D3D11_BLEND_INV_SRC_ALPHA, D3D11_BLEND_ONE,
        D3D11_BLEND_OP_ADD, D3D11_BUFFER_DESC, D3D11_COLOR_WRITE_ENABLE_ALL,
        D3D11_CPU_ACCESS_WRITE, D3D11_CULL_NONE, D3D11_DEPTH_STENCIL_DESC, D3D11_FILL_SOLID,
        D3D11_FILTER_MIN_MAG_MIP_LINEAR, D3D11_MAP_WRITE_DISCARD, D3D11_MAPPED_SUBRESOURCE,
        D3D11_RASTERIZER_DESC, D3D11_RENDER_TARGET_BLEND_DESC, D3D11_SAMPLER_DESC,
        D3D11_TEXTURE_ADDRESS_CLAMP, D3D11_USAGE_DYNAMIC, D3D11_VIEWPORT, ID3D11BlendState,
        ID3D11Buffer, ID3D11DepthStencilState, ID3D11DeviceContext, ID3D11PixelShader,
        ID3D11RasterizerState, ID3D11RenderTargetView, ID3D11SamplerState,
        ID3D11ShaderResourceView, ID3D11VertexShader,
    },
};

use crate::hud::{cursor::CursorFrame, tuning::HUD};

/// The committed, precompiled quad shaders (entry point `main`).
const VERTEX_DXBC: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/shaders/hud_quad_vs.dxbc"
));
const PIXEL_DXBC: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/shaders/hud_quad_ps.dxbc"
));
/// The cursor-dot pixel shader (an analytic circle with a stroke; shares the quad vertex shader).
const CURSOR_PIXEL_DXBC: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/shaders/cursor_ps.dxbc"
));
/// The textured pixel shader with an opacity, for quads that fade (shares the quad vertex shader).
const FADE_PIXEL_DXBC: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/shaders/hud_quad_fade_ps.dxbc"
));

/// Constant buffer uploaded per draw: view-projection matrix, four world-space corners, and the
/// tint. Matches the HLSL `cbuffer Quad` layout: `row_major float4x4 ViewProjection` (64 bytes) +
/// `float4 Corners[4]` (64 bytes) + `float4 Tint` (16 bytes, read only by the fading pixel shader).
#[repr(C)]
struct QuadConstants {
    view_projection: [f32; 16],
    corners: [[f32; 4]; 4], // .xyz = world-space position, .w = unused
    tint: [f32; 4],         // .a = opacity
}

/// The quad pass: the textured-quad pipeline and a constant buffer for the per-eye draw data.
pub(crate) struct HudQuad {
    vertex_shader: ID3D11VertexShader,
    pixel_shader: ID3D11PixelShader,
    /// The cursor-dot pixel shader; the cursor draw shares every other pipeline object.
    cursor_pixel_shader: ID3D11PixelShader,
    /// The textured pixel shader with an opacity ([`HudQuad::draw_faded`]).
    fade_pixel_shader: ID3D11PixelShader,
    sampler: ID3D11SamplerState,
    blend: ID3D11BlendState,
    rasterizer: ID3D11RasterizerState,
    depth_stencil: ID3D11DepthStencilState,
    constants: ID3D11Buffer,
}

impl HudQuad {
    /// Build the quad pipeline and its constant buffer.
    pub fn new(device: &Device) -> anyhow::Result<Self> {
        let d3d = &device.m_Device;
        // SAFETY: `d3d` is the live engine device; the descriptors below are valid for these calls.
        unsafe {
            let mut vertex_shader: Option<ID3D11VertexShader> = None;
            d3d.CreateVertexShader(VERTEX_DXBC, None, Some(&mut vertex_shader))
                .context("creating the HUD quad vertex shader")?;
            let vertex_shader =
                vertex_shader.context("the HUD quad vertex shader was not created")?;

            let mut pixel_shader: Option<ID3D11PixelShader> = None;
            d3d.CreatePixelShader(PIXEL_DXBC, None, Some(&mut pixel_shader))
                .context("creating the HUD quad pixel shader")?;
            let pixel_shader = pixel_shader.context("the HUD quad pixel shader was not created")?;

            let mut cursor_pixel_shader: Option<ID3D11PixelShader> = None;
            d3d.CreatePixelShader(CURSOR_PIXEL_DXBC, None, Some(&mut cursor_pixel_shader))
                .context("creating the cursor pixel shader")?;
            let cursor_pixel_shader =
                cursor_pixel_shader.context("the cursor pixel shader was not created")?;

            let mut fade_pixel_shader: Option<ID3D11PixelShader> = None;
            d3d.CreatePixelShader(FADE_PIXEL_DXBC, None, Some(&mut fade_pixel_shader))
                .context("creating the fading HUD quad pixel shader")?;
            let fade_pixel_shader =
                fade_pixel_shader.context("the fading HUD quad pixel shader was not created")?;

            let mut sampler: Option<ID3D11SamplerState> = None;
            d3d.CreateSamplerState(
                &D3D11_SAMPLER_DESC {
                    Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR,
                    AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
                    AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
                    AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
                    MaxLOD: f32::MAX,
                    ..Default::default()
                },
                Some(&mut sampler),
            )
            .context("creating the HUD quad sampler")?;
            let sampler = sampler.context("the HUD quad sampler was not created")?;

            // Premultiplied alpha: every texture this pass draws holds premultiplied colour. The
            // Scaleform HAL's normal blend writes `rgb * a` with coverage alpha into the HUD
            // target's transparent-black clear, and egui renders premultiplied. Blending the
            // colour by its alpha again would darken every partially covered pixel (antialiased
            // text, glows, shadows, and fades). Shaders that compute their own colour (the
            // cursor) premultiply it.
            let mut blend: Option<ID3D11BlendState> = None;
            let mut blend_desc = D3D11_BLEND_DESC::default();
            blend_desc.RenderTarget[0] = D3D11_RENDER_TARGET_BLEND_DESC {
                BlendEnable: true.into(),
                SrcBlend: D3D11_BLEND_ONE,
                DestBlend: D3D11_BLEND_INV_SRC_ALPHA,
                BlendOp: D3D11_BLEND_OP_ADD,
                SrcBlendAlpha: D3D11_BLEND_ONE,
                DestBlendAlpha: D3D11_BLEND_INV_SRC_ALPHA,
                BlendOpAlpha: D3D11_BLEND_OP_ADD,
                RenderTargetWriteMask: D3D11_COLOR_WRITE_ENABLE_ALL.0 as u8,
            };
            d3d.CreateBlendState(&blend_desc, Some(&mut blend))
                .context("creating the HUD quad blend state")?;
            let blend = blend.context("the HUD quad blend state was not created")?;

            let mut rasterizer: Option<ID3D11RasterizerState> = None;
            d3d.CreateRasterizerState(
                &D3D11_RASTERIZER_DESC {
                    FillMode: D3D11_FILL_SOLID,
                    CullMode: D3D11_CULL_NONE,
                    ..Default::default()
                },
                Some(&mut rasterizer),
            )
            .context("creating the HUD quad rasterizer state")?;
            let rasterizer = rasterizer.context("the HUD quad rasterizer state was not created")?;

            // Overlay: no depth test, no depth write.
            let mut depth_stencil: Option<ID3D11DepthStencilState> = None;
            d3d.CreateDepthStencilState(
                &D3D11_DEPTH_STENCIL_DESC::default(),
                Some(&mut depth_stencil),
            )
            .context("creating the HUD quad depth-stencil state")?;
            let depth_stencil =
                depth_stencil.context("the HUD quad depth-stencil state was not created")?;

            let mut constants: Option<ID3D11Buffer> = None;
            d3d.CreateBuffer(
                &D3D11_BUFFER_DESC {
                    ByteWidth: size_of::<QuadConstants>() as u32,
                    Usage: D3D11_USAGE_DYNAMIC,
                    BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
                    CPUAccessFlags: D3D11_CPU_ACCESS_WRITE.0 as u32,
                    MiscFlags: 0,
                    StructureByteStride: 0,
                },
                None,
                Some(&mut constants),
            )
            .context("creating the HUD quad constant buffer")?;
            let constants = constants.context("the HUD quad constant buffer was not created")?;

            Ok(Self {
                vertex_shader,
                pixel_shader,
                cursor_pixel_shader,
                fade_pixel_shader,
                sampler,
                blend,
                rasterizer,
                depth_stencil,
                constants,
            })
        }
    }

    /// Draw the HUD panel over `target` (the eye's linear back buffer), sampling `hud_srv` (the
    /// redirected HUD texture). `corners` are the pre-computed world-space quad corners (computed
    /// once per frame by [`compute_world_corners`]). The per-eye view-projection is read from the
    /// render camera at draw time. The caller must hold the engine context mutex. Returns `false`
    /// on failure.
    pub fn draw(
        &self,
        context: &ID3D11DeviceContext,
        device: &Device,
        target: &Texture,
        hud_srv: &ID3D11ShaderResourceView,
        corners: &[Vec4; 4],
    ) -> bool {
        self.draw_internal(
            context,
            device,
            target,
            Shading {
                srv: Some(hud_srv),
                pixel_shader: &self.pixel_shader,
                opacity: 1.0,
                view_projection: None,
            },
            corners,
        )
    }

    /// Draw a premultiplied texture like [`draw`](Self::draw), with every channel scaled by
    /// `opacity` (0 to 1), so the quad fades while staying premultiplied.
    pub(crate) fn draw_faded(
        &self,
        context: &ID3D11DeviceContext,
        device: &Device,
        target: &Texture,
        srv: &ID3D11ShaderResourceView,
        corners: &[Vec4; 4],
        opacity: f32,
    ) -> bool {
        self.draw_internal(
            context,
            device,
            target,
            Shading {
                srv: Some(srv),
                pixel_shader: &self.fade_pixel_shader,
                opacity: opacity.clamp(0.0, 1.0),
                view_projection: None,
            },
            corners,
        )
    }

    /// Draw a panel held in the tracking space over `target`, through `view_projection` (an eye's
    /// located view) in place of the render camera's, with every channel scaled by `opacity`. The
    /// recording and the desktop mirror take the eye images, so the panel the headset shows as a
    /// quad layer is drawn into them this way. The caller must hold the engine context mutex.
    pub(crate) fn draw_room(
        &self,
        context: &ID3D11DeviceContext,
        device: &Device,
        target: &Texture,
        srv: &ID3D11ShaderResourceView,
        corners: &[Vec4; 4],
        room: RoomShading,
    ) -> bool {
        self.draw_internal(
            context,
            device,
            target,
            Shading {
                srv: Some(srv),
                pixel_shader: &self.fade_pixel_shader,
                opacity: room.opacity.clamp(0.0, 1.0),
                view_projection: Some(room.view_projection),
            },
            corners,
        )
    }

    /// Blend the one-texel texture `srv` over the whole of `target` (each eye's half under the
    /// single-pass collapse) at `opacity`, premultiplied: a darkening that covers the view whatever
    /// the camera does. The corners are in clip space under an identity view-projection. The
    /// caller must hold the engine context mutex.
    pub(crate) fn draw_screen(
        &self,
        context: &ID3D11DeviceContext,
        device: &Device,
        target: &Texture,
        srv: &ID3D11ShaderResourceView,
        opacity: f32,
    ) -> bool {
        const CLIP_CORNERS: [Vec4; 4] = [
            Vec4::new(-1.0, 1.0, 0.5, 1.0),
            Vec4::new(1.0, 1.0, 0.5, 1.0),
            Vec4::new(-1.0, -1.0, 0.5, 1.0),
            Vec4::new(1.0, -1.0, 0.5, 1.0),
        ];
        self.draw_internal(
            context,
            device,
            target,
            Shading {
                srv: Some(srv),
                pixel_shader: &self.fade_pixel_shader,
                opacity: opacity.clamp(0.0, 1.0),
                view_projection: Some(Matrix4::from(glam::Mat4::IDENTITY)),
            },
            &CLIP_CORNERS,
        )
    }

    /// Draw the virtual mouse cursor as a small quad over `target`, with the analytic circle-dot
    /// pixel shader (no texture). `corners` are the cursor's world-space corners (computed once
    /// per frame by [`compute_cursor_corners`]). The caller must hold the engine context mutex.
    pub(crate) fn draw_cursor(
        &self,
        context: &ID3D11DeviceContext,
        device: &Device,
        target: &Texture,
        corners: &[Vec4; 4],
    ) -> bool {
        self.draw_internal(
            context,
            device,
            target,
            Shading {
                srv: None,
                pixel_shader: &self.cursor_pixel_shader,
                opacity: 1.0,
                view_projection: None,
            },
            corners,
        )
    }

    /// The shared quad draw: project four world-space corners through the eye's view-projection
    /// and shade them as `shading` says.
    fn draw_internal(
        &self,
        context: &ID3D11DeviceContext,
        device: &Device,
        target: &Texture,
        shading: Shading<'_>,
        corners: &[Vec4; 4],
    ) -> bool {
        let Shading {
            srv,
            pixel_shader,
            opacity,
            view_projection,
        } = shading;
        let width = u32::from(target.m_Width);
        let height = u32::from(target.m_Height);
        if width == 0 || height == 0 {
            return false;
        }

        // In the collapsed single walk the render camera is centered and the target is double-wide, so
        // draw this overlay into the current eye's half with that eye's own VP -- otherwise a
        // head/world-locked quad projects at the centre and stretches across both halves. Outside
        // collapse: the render camera's VP and the full target viewport, unchanged.
        let ui_override = jc3vr_render::stereo::single_pass::collapse_ui_eye_override();
        let view_proj = match (view_projection, &ui_override) {
            (Some(vp), _) => vp,
            (None, Some((_, vp))) => *vp,
            (None, None) => match fetch_view_projection() {
                Some(vp) => vp,
                None => return false,
            },
        };

        // SAFETY: `device.m_Device` is live; `target.m_Texture` is the engine's render-target-capable
        // back buffer; we record onto the caller-locked immediate context.
        unsafe {
            let mut rtv: Option<ID3D11RenderTargetView> = None;
            if device
                .m_Device
                .CreateRenderTargetView(&target.m_Texture, None, Some(&mut rtv))
                .is_err()
            {
                return false;
            }
            let Some(rtv) = rtv else {
                return false;
            };

            let constants = QuadConstants {
                view_projection: view_proj.data,
                corners: corners.map(|c| c.to_array()),
                tint: [1.0, 1.0, 1.0, opacity],
            };

            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            if context
                .Map(
                    &self.constants,
                    0,
                    D3D11_MAP_WRITE_DISCARD,
                    0,
                    Some(&mut mapped),
                )
                .is_err()
            {
                return false;
            }
            std::ptr::copy_nonoverlapping(
                &constants as *const QuadConstants as *const u8,
                mapped.pData as *mut u8,
                size_of::<QuadConstants>(),
            );
            context.Unmap(&self.constants, 0);

            match &ui_override {
                // Collapse: bind this eye's half via the un-detoured RSSetViewports (so the collapse
                // detour does not dup it back to full width).
                Some((viewport, _)) => {
                    jc3vr_render::stereo::single_pass::set_ui_viewport_raw(context, viewport);
                }
                None => {
                    context.RSSetViewports(Some(&[D3D11_VIEWPORT {
                        TopLeftX: 0.0,
                        TopLeftY: 0.0,
                        Width: width as f32,
                        Height: height as f32,
                        MinDepth: 0.0,
                        MaxDepth: 1.0,
                    }]));
                }
            }
            context.RSSetState(&self.rasterizer);
            context.OMSetRenderTargets(Some(&[Some(rtv)]), None);
            context.OMSetBlendState(&self.blend, None, 0xffff_ffff);
            context.OMSetDepthStencilState(&self.depth_stencil, 0);
            context.IASetInputLayout(None);
            context.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP);
            context.VSSetShader(&self.vertex_shader, None);
            context
                .VSSetConstantBuffers(0, Some(std::slice::from_ref(&Some(self.constants.clone()))));
            context.PSSetShader(pixel_shader, None);
            context
                .PSSetConstantBuffers(0, Some(std::slice::from_ref(&Some(self.constants.clone()))));
            if let Some(srv) = srv {
                context.PSSetShaderResources(0, Some(std::slice::from_ref(&Some(srv.clone()))));
                context.PSSetSamplers(0, Some(std::slice::from_ref(&Some(self.sampler.clone()))));
            }
            context.Draw(4, 0);

            // Unbind our SRV and RTV so the engine's own passes don't see them still bound.
            context.PSSetShaderResources(0, Some(&[None]));
            context.OMSetRenderTargets(Some(&[None]), None);
            true
        }
    }
}

/// Geometry parameters for computing the panel's world-space corners.
pub(crate) struct PanelParams {
    /// The panel's anchor position (the eye/head position the panel is placed in front of). It
    /// tracks the head, except while an in-game modal menu is up, when it is the latched
    /// world-static position.
    pub pos: Vec3,
    /// The panel's world orientation: the damped follow rotation, or the latched
    /// rotation while an in-game modal menu is up.
    pub(crate) rot: Quat,
    /// Panel aspect ratio (width / height) -- the effective aspect for the current mode, shared with
    /// the render target and marker projection so the panel always matches the texture.
    pub aspect: f32,
    pub distance: f32,
    pub(crate) panel_height: f32,
}

/// Compute the panel's world-space corners from the supplied pose. Call once per frame (eye 0) and
/// cache the result so both eyes project the same world-space quad through their own per-eye VP.
/// Returns `None` only for a degenerate aspect.
///
/// The panel sits at its own world-space orientation (`rot`), positioned at `pos + forward *
/// distance`. It is NOT rotated through the camera's transform — that would stack the rotation on
/// top of the head rotation, swinging the panel offscreen on large turns.
pub(crate) fn compute_world_corners(params: &PanelParams) -> Option<[Vec4; 4]> {
    if !valid_panel(params) {
        return None;
    }
    let aspect = params.aspect;

    // Panel basis vectors from the pose quaternion. The quaternion represents the same rotation as a
    // camera world transform, so forward = quat * -Z matches the head's forward direction.
    let forward = params.rot * Vec3::NEG_Z;
    let right = params.rot * Vec3::X;
    let up = params.rot * Vec3::Y;

    let center = params.pos + forward * params.distance;
    let half_h = params.panel_height * 0.5;
    let half_w = params.panel_height * aspect * 0.5;

    let layout = [
        (-half_w, half_h),
        (half_w, half_h),
        (-half_w, -half_h),
        (half_w, -half_h),
    ];

    let corners = layout.map(|(dx, dy)| (center + right * dx + up * dy).extend(1.0));
    corners
        .iter()
        .all(|corner| corner.is_finite())
        .then_some(corners)
}

/// Compute the virtual mouse cursor's world-space corners: a small square quad centered on the
/// cursor's UV position on the panel, lifted off the panel surface toward the camera (the
/// tuning's `cursor.lift_m`), sized as a fraction of the panel distance (`cursor.size`) so it keeps
/// a constant apparent (angular) size like the panel. Call once per frame
/// (eye 0) with the same [`PanelParams`] the panel's own corners were built from, so the cursor
/// rides exactly the surface the UI is drawn on. Returns `None` for a degenerate panel or position.
pub(crate) fn compute_cursor_corners(
    params: &PanelParams,
    frame: CursorFrame,
) -> Option<[Vec4; 4]> {
    if !valid_panel(params) || !frame.u.is_finite() || !frame.v.is_finite() {
        return None;
    }

    let cursor = &HUD.get().cursor;
    let forward = params.rot * Vec3::NEG_Z;
    let right = params.rot * Vec3::X;
    let up = params.rot * Vec3::Y;

    // The panel point under the cursor: UV (0, 0) is the texture's top-left, which the corner
    // layout places at (-half_w, +half_h).
    let panel_center = params.pos + forward * params.distance;
    let half_w = params.panel_height * params.aspect * 0.5;
    let half_h = params.panel_height * 0.5;
    let point = panel_center
        + right * ((frame.u - 0.5) * 2.0 * half_w)
        + up * ((0.5 - frame.v) * 2.0 * half_h)
        - forward * cursor.lift_m;

    let half = cursor.size * params.distance * 0.5;
    let layout = [(-half, half), (half, half), (-half, -half), (half, -half)];
    let corners = layout.map(|(dx, dy)| (point + right * dx + up * dy).extend(1.0));
    corners
        .iter()
        .all(|corner| corner.is_finite())
        .then_some(corners)
}

fn valid_panel(params: &PanelParams) -> bool {
    params.pos.is_finite()
        && params.rot.is_finite()
        && params.aspect.is_finite()
        && params.aspect > 0.0
        && params.distance.is_finite()
        && params.distance > 0.0
        && params.panel_height.is_finite()
        && params.panel_height > 0.0
}

/// Fetch the render camera's view-projection matrix for the current eye, without FSR's sub-pixel
/// jitter: the HUD draws after FSR has resolved the eye, and must hold still while the scene
/// jitters.
pub(super) fn fetch_view_projection() -> Option<Matrix4> {
    // SAFETY: reads the live camera manager singleton's render camera, which the engine rebuilds for
    // each eye's dispatch before the dispatch's draw.
    let (view, view_projection) = unsafe {
        let cm = jc3gi::camera::camera_manager::CameraManager::get()?;
        let camera = cm.m_RenderCamera.as_ref()?;
        (camera.m_View, camera.m_ViewProjectionF)
    };
    Some(
        match jc3vr_view::vr::render_params(jc3vr_view::stereo::draw_index()) {
            Some(params) if params.jitter.is_some() => view * params.unjittered_camera_projection(),
            _ => view_projection,
        },
    )
}

/// How a panel held in the tracking space is drawn: the eye's view-projection and the fade.
pub(crate) struct RoomShading {
    pub(crate) view_projection: Matrix4,
    pub(crate) opacity: f32,
}

/// How one quad draw is shaded: the pixel shader, the texture it samples (if any), and the opacity
/// the fading shader reads.
struct Shading<'a> {
    srv: Option<&'a ID3D11ShaderResourceView>,
    pixel_shader: &'a ID3D11PixelShader,
    opacity: f32,
    /// The view-projection to draw through in place of the render camera's, for a panel held in
    /// the tracking space.
    view_projection: Option<Matrix4>,
}

#[cfg(test)]
mod geometry_tests;
