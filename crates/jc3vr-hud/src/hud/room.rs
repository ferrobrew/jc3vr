//! The HUD's side of the room-locked panel: when full-screen UI with no world behind it is held in
//! the room as a quad layer, and what the post-draw does for it.
//!
//! The boot, the legal screen, and the loads are shown by the VR runtime's quad layer
//! ([`jc3vr_view::vr::room_panel`]), which the runtime composites at the display's rate through
//! the stalls of a load. The view crate asks [`request`] each rendered frame whether the panel is
//! wanted and how it is laid out. While it is, the post-draw copies the HUD's texture into the
//! quad's image and draws the panel into the eye images through each eye's located view, so the
//! recording and the desktop mirror show what the headset shows.

use jc3gi::graphics_engine::{device::Device, texture::Texture};
use jc3vr_core::clean_view;
use jc3vr_view::{
    hooks::camera::world_ticks,
    hud::panel::{note_panel, publish_panel},
    stereo::{dispatch::first_ui_eye, layout::collapse_active},
    vr::room_panel::{Layout, ReplacePolicy, RoomFrame, RoomRequest, RoomSource, blit_room},
};
use windows::Win32::Graphics::Direct3D11::ID3D11DeviceContext;

use crate::hud::{
    atlas,
    config::HUD_CONFIG,
    panel_height, reticle,
    state::{self, HudState, PanelPlacement},
    tuning::HUD,
    world_markers,
};

/// The room panel's source, which the HUD registers with the view crate.
pub(crate) static SOURCE: RoomSource = RoomSource { request };

/// The panel to hold in the room this frame, or `None` while the world is behind the UI, the HUD is
/// not redirected into its texture, or the clean view hides the panel.
fn request() -> Option<RoomRequest> {
    let cfg = *HUD_CONFIG.lock();
    if !cfg.redirect || !cfg.room_panel || clean_view::hides_everything() || world_ticks() {
        return None;
    }
    let (texture_width, texture_height) = state::applied_redirect()?.texture;
    let aspect = texture_width as f32 / texture_height.max(1) as f32;
    let tuning = &HUD.get().room_panel;
    let width = texture_width.min(tuning.texture_width_px).max(1);
    let height = ((width as f32 / aspect).round() as u32).max(1);
    Some(RoomRequest {
        height_m: panel_height(cfg.panel_scale, cfg.distance, aspect),
        aspect,
        texture_px: (width, height),
        layout: Layout {
            distance_m: cfg.distance,
            replace: ReplacePolicy {
                look_away_deg: tuning.replace_angle_deg,
                look_away_s: tuning.replace_after_s,
                fade_s: tuning.fade_s,
            },
        },
    })
}

/// The post-draw for a frame that holds the panel in the room: on the first UI eye, copy the HUD's
/// texture into the quad's image; on every eye, draw the panel into the eye image through that
/// eye's located view. The caller holds the engine context mutex.
pub(super) fn draw(
    hud: &mut HudState,
    context: &ID3D11DeviceContext,
    device: &Device,
    target: &Texture,
    eye: usize,
    room: &RoomFrame,
) {
    if first_ui_eye(eye) {
        // The world-space pieces of the panel have nothing to draw against, and the pointer has no
        // panel to hit.
        hud.hold_in_room();
        hud.clear_panel_corners();
        hud.set_cursor_corners(None);
        publish_panel(None);
        world_markers::clear_frame();
        atlas::clear_frame();
        reticle::clear_frame();
        log_placement(hud);
        if let Some(srv) = hud.redirected_color_srv() {
            // SAFETY: the post-draw hook holds the engine context mutex, and `device` and
            // `context` are the live engine device and immediate context.
            unsafe { blit_room(device, context, &srv, room.opacity) };
        }
    }
    hud.draw_room_panel(context, device, target, room, eye);
    if !collapse_active() || eye == 1 {
        hud.clear(context);
    }
}

/// Log the panel's move into the room.
fn log_placement(hud: &mut HudState) {
    if let Some(previous) = hud.set_placement(PanelPlacement::Room) {
        tracing::info!(
            target: "hud",
            from = ?previous,
            "hud: the panel is held in the room as a quad layer"
        );
        note_panel("placement", || {
            format!("{previous:?} -> {:?}", PanelPlacement::Room)
        });
    }
}
