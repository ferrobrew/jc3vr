//! The darkening the pause movie lays over the scene, drawn across the whole of each eye.
//!
//! The pause menu's movie darkens the scene behind its lists with a full-stage scrim, and darkens
//! it further behind a message box. A movie authored for a flat screen paints them over the whole
//! screen, but the movie is rendered into the HUD texture, so on the floating panel they cover only
//! the panel's rectangle: a dark window in a world that is otherwise lit. The pause menu's runtime
//! holds the clips off the panel and publishes what they asked for ([`publish`]); the post-draw
//! draws it ([`draw`]) over each eye's scene before the panel, so the world is darkened as the flat
//! game darkens its screen and the panel stays at full brightness above it.

use std::time::{Duration, Instant};

use jc3gi::graphics_engine::{device::Device, texture::Texture};
use parking_lot::Mutex;
use windows::Win32::Graphics::{
    Direct3D11::{
        D3D11_BIND_SHADER_RESOURCE, D3D11_SUBRESOURCE_DATA, D3D11_TEXTURE2D_DESC,
        D3D11_USAGE_IMMUTABLE, ID3D11DeviceContext, ID3D11ShaderResourceView, ID3D11Texture2D,
    },
    Dxgi::Common::{DXGI_FORMAT_R8G8B8A8_UNORM, DXGI_SAMPLE_DESC},
};

use crate::hud::{quad::HudQuad, tuning::HUD};

/// How many dims the pause movie can ask for at once: the lists' scrim and the message box's.
pub const MAX_LAYERS: usize = 2;

/// One darkening over the scene: a colour, and how much of the scene it covers.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct DimLayer {
    /// The colour, each channel from 0 to 1, as the display shows it.
    pub rgb: [f32; 3],
    /// The opacity, from 0 (nothing) to 1 (the colour alone).
    pub alpha: f32,
}

/// What the pause movie asks to darken the scene by, drawn in order, the first underneath.
pub type Dim = [Option<DimLayer>; MAX_LAYERS];

/// Publish the darkening the pause movie asks for now, replacing the last. Call each frame the
/// movie is up: a dim not renewed within `screen_dim.stale_ms` is dropped, so a menu that stops
/// updating cannot leave the world dark.
pub fn publish(dim: Dim) {
    *PUBLISHED.lock() = Some((Instant::now(), dim));
}

/// Stop darkening the scene.
pub fn clear() {
    *PUBLISHED.lock() = None;
}

/// The darkening to draw now: what was last published, while it is fresh.
pub fn current() -> Dim {
    let stale = Duration::from_millis(HUD.get().screen_dim.stale_ms);
    fresh(*PUBLISHED.lock(), Instant::now(), stale)
}

/// The published darkening `published` at `now`, or none once it is older than `stale`.
fn fresh(published: Option<(Instant, Dim)>, now: Instant, stale: Duration) -> Dim {
    match published {
        Some((at, dim)) if now.saturating_duration_since(at) < stale => dim,
        _ => [None; MAX_LAYERS],
    }
}

/// Draw `dim` over `target`, one full-eye blend per layer. The caller holds the engine context
/// mutex.
pub(super) fn draw(
    textures: &mut DimTextures,
    quad: &HudQuad,
    context: &ID3D11DeviceContext,
    device: &Device,
    target: &Texture,
    dim: &Dim,
) {
    for layer in dim.iter().flatten().filter(|layer| layer.alpha > 0.0) {
        if let Some(srv) = textures.srv(device, layer.rgb) {
            quad.draw_screen(context, device, target, &srv, layer.alpha);
        }
    }
}

/// The one-texel textures the dims sample for their colour, built on first use.
#[derive(Default)]
pub(super) struct DimTextures {
    entries: Vec<([u8; 3], ID3D11ShaderResourceView)>,
}

impl DimTextures {
    pub(super) const fn new() -> Self {
        Self {
            entries: Vec::new(),
        }
    }

    /// The view over a texel of `rgb`, or `None` when the texture could not be built (logged
    /// once).
    fn srv(&mut self, device: &Device, rgb: [f32; 3]) -> Option<ID3D11ShaderResourceView> {
        let bytes = rgb.map(to_byte);
        if let Some((_, srv)) = self.entries.iter().find(|(known, _)| *known == bytes) {
            return Some(srv.clone());
        }
        match solid_texel(device, bytes) {
            Ok(srv) => {
                self.entries.push((bytes, srv.clone()));
                Some(srv)
            }
            Err(error) => {
                if !TEXTURE_FAILED_LOGGED.swap(true, std::sync::atomic::Ordering::Relaxed) {
                    tracing::warn!("hud: the pause menu's dim has no texture: {error:#}");
                }
                None
            }
        }
    }
}

/// A channel from 0 to 1 as a byte.
fn to_byte(channel: f32) -> u8 {
    (channel.clamp(0.0, 1.0) * 255.0).round() as u8
}

/// A one-texel opaque texture of `rgb` and a view over it.
fn solid_texel(device: &Device, rgb: [u8; 3]) -> anyhow::Result<ID3D11ShaderResourceView> {
    use anyhow::Context as _;

    let texel = [rgb[0], rgb[1], rgb[2], u8::MAX];
    let mut texture: Option<ID3D11Texture2D> = None;
    // SAFETY: `device.m_Device` is the live engine device; the descriptor and the texel outlive the
    // call, which copies the texel.
    unsafe {
        device
            .m_Device
            .CreateTexture2D(
                &D3D11_TEXTURE2D_DESC {
                    Width: 1,
                    Height: 1,
                    MipLevels: 1,
                    ArraySize: 1,
                    Format: DXGI_FORMAT_R8G8B8A8_UNORM,
                    SampleDesc: DXGI_SAMPLE_DESC {
                        Count: 1,
                        Quality: 0,
                    },
                    Usage: D3D11_USAGE_IMMUTABLE,
                    BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
                    CPUAccessFlags: 0,
                    MiscFlags: 0,
                },
                Some(&D3D11_SUBRESOURCE_DATA {
                    pSysMem: texel.as_ptr().cast(),
                    SysMemPitch: 4,
                    SysMemSlicePitch: 0,
                }),
                Some(&mut texture),
            )
            .context("creating the dim's texel")?;
    }
    let texture = texture.context("the dim's texel was not created")?;
    let mut srv: Option<ID3D11ShaderResourceView> = None;
    // SAFETY: as above; the texture is live.
    unsafe {
        device
            .m_Device
            .CreateShaderResourceView(&texture, None, Some(&mut srv))
            .context("creating the dim's texel view")?;
    }
    srv.context("the dim's texel view was not created")
}

/// What the pause menu last published and when.
static PUBLISHED: Mutex<Option<(Instant, Dim)>> = Mutex::new(None);

static TEXTURE_FAILED_LOGGED: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

#[cfg(test)]
mod tests {
    use super::*;

    const LAYER: DimLayer = DimLayer {
        rgb: [0.0; 3],
        alpha: 0.4,
    };

    #[test]
    fn a_fresh_dim_is_drawn_and_a_stale_one_is_dropped() {
        let at = Instant::now();
        let dim = [Some(LAYER), None];
        let stale = Duration::from_millis(500);
        assert_eq!(fresh(Some((at, dim)), at, stale), dim);
        assert_eq!(
            fresh(Some((at, dim)), at + Duration::from_millis(499), stale),
            dim
        );
        assert_eq!(
            fresh(Some((at, dim)), at + stale, stale),
            [None; MAX_LAYERS]
        );
    }

    #[test]
    fn nothing_published_is_no_dim() {
        assert_eq!(
            fresh(None, Instant::now(), Duration::from_secs(1)),
            [None; MAX_LAYERS]
        );
    }

    #[test]
    fn channels_round_to_bytes() {
        assert_eq!(to_byte(0.0), 0);
        assert_eq!(to_byte(1.0), 255);
        assert_eq!(to_byte(16.0 / 255.0), 16);
        assert_eq!(to_byte(-1.0), 0);
        assert_eq!(to_byte(2.0), 255);
    }
}
