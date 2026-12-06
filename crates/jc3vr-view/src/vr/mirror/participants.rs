//! What the layers above the runtime contribute to the desktop mirror: the overlay textures it
//! composites over the eye images.
//!
//! The mirror reads them through a registration the HUD installs at startup, so the runtime does
//! not name the HUD. Until one is registered, the mirror composites no overlay.

use std::sync::OnceLock;

use windows::Win32::Graphics::Direct3D11::ID3D11ShaderResourceView;

/// The overlay textures the mirror composites over the eye images.
#[derive(Clone, Copy)]
pub struct MirrorLayers {
    /// The floating panel's texture, while the panel is up and has drawn.
    pub panel_srv: fn() -> Option<ID3D11ShaderResourceView>,
    /// The flat debug overlay's offscreen texture, while it holds a frame.
    pub overlay_srv: fn() -> Option<ID3D11ShaderResourceView>,
}

/// Register the mirror's overlay textures. The first registration stands.
pub fn register_mirror_layers(layers: MirrorLayers) {
    if LAYERS.set(layers).is_err() {
        tracing::warn!("vr: mirror layers are already registered; the new ones are ignored");
    }
}

/// Whether the mirror's overlay textures are registered, for the install's registration check.
pub fn mirror_layers_registered() -> bool {
    LAYERS.get().is_some()
}

pub(super) fn panel_srv() -> Option<ID3D11ShaderResourceView> {
    LAYERS.get().and_then(|layers| (layers.panel_srv)())
}

pub(super) fn overlay_srv() -> Option<ID3D11ShaderResourceView> {
    LAYERS.get().and_then(|layers| (layers.overlay_srv)())
}

static LAYERS: OnceLock<MirrorLayers> = OnceLock::new();
