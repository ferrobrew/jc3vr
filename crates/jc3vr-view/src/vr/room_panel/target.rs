//! The room panel's quad swapchain image for the frame in flight: acquired when the frame is armed
//! on the game thread, drawn into by the HUD's post-draw, and released by the frame submit.
//!
//! The route is the direct eye blit's ([`crate::vr::arm_direct`]): the image is published for the
//! draw task, whose blit copies the HUD's texture into it on the engine's immediate context under
//! the context mutex, and the submit takes the target out before it releases the image.

use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::Context as _;
use jc3gi::graphics_engine::device::Device;
use parking_lot::Mutex;
use windows::Win32::Graphics::Direct3D11::{ID3D11DeviceContext, ID3D11ShaderResourceView};

use crate::vr::{
    EyeImage, FrameContext,
    blit::{VR_BLIT, VrBlit, fade_level},
    blit_region::SourceRegion,
    foveation::{capture_state, restore_state},
    room_panel,
};

/// Show the room panel for the frame being armed when the frame holds one: acquire its quad
/// swapchain image and publish it for the draw task. Returns whether the frame shows the panel; on
/// `false` the frame goes the world route.
pub(crate) fn arm(frame: &mut FrameContext) -> bool {
    let Some(room) = room_panel::frame() else {
        *ROOM.lock() = None;
        return false;
    };
    match frame.acquire_room(room) {
        Ok(image) => {
            *ROOM.lock() = Some(RoomTarget {
                image,
                drawn: false,
            });
            true
        }
        Err(e) => {
            *ROOM.lock() = None;
            if !ACQUIRE_FAILED_LOGGED.swap(true, Ordering::Relaxed) {
                tracing::warn!(
                    target: "vr",
                    "room panel: acquiring the quad swapchain image failed; the frame goes \
                     the world route: {e:#}"
                );
            }
            false
        }
    }
}

/// Drop the frame's target: the frame does not show the room panel.
pub(crate) fn disarm() {
    *ROOM.lock() = None;
}

/// Take the frame's target out at the submit, and whether the HUD's texture was drawn into it.
pub(crate) fn take_drawn() -> bool {
    ROOM.lock().take().is_some_and(|target| target.drawn)
}

/// Copy the HUD's texture `hud` into the room panel's quad swapchain image, scaled by `opacity`
/// (`0` dark to `1` clear) and by the comfort fade. Returns whether the frame shows the panel and
/// the copy was made. Call from the post-draw hook with the engine context mutex held.
///
/// # Safety
/// `device` and `context` must be the live engine device and immediate context.
pub unsafe fn blit_room(
    device: &Device,
    context: &ID3D11DeviceContext,
    hud: &ID3D11ShaderResourceView,
    opacity: f32,
) -> bool {
    let mut room = ROOM.lock();
    let Some(target) = room.as_mut() else {
        return false;
    };
    let mut guard = VR_BLIT.lock();
    if guard.is_none() {
        match VrBlit::new(device).context("building the blit pipeline") {
            Ok(blit) => *guard = Some(blit),
            Err(e) => {
                if !BLIT_FAILED_LOGGED.swap(true, Ordering::Relaxed) {
                    tracing::warn!(target: "vr", "room panel: {e:#}");
                }
                return false;
            }
        }
    }
    let blit = guard.as_mut().expect("the blit pipeline was just ensured");
    let brightness = opacity.clamp(0.0, 1.0) * (1.0 - fade_level());
    // SAFETY: the caller holds the context mutex; the image stays acquired until the submit
    // releases it, which takes the target out of `ROOM` first.
    let result = unsafe {
        let targets = capture_state(context);
        blit.set_params(context, true, brightness, SourceRegion::WHOLE);
        let result = blit.draw_eye(device, context, &target.image, hud.clone());
        restore_state(context, &targets);
        result
    };
    match result {
        Ok(()) => {
            target.drawn = true;
            true
        }
        Err(e) => {
            if !BLIT_FAILED_LOGGED.swap(true, Ordering::Relaxed) {
                tracing::warn!(target: "vr", "room panel: the copy into the quad failed: {e:#}");
            }
            false
        }
    }
}

/// The room panel's image for the frame in flight, and whether the HUD's texture has reached it.
struct RoomTarget {
    image: EyeImage,
    drawn: bool,
}

// SAFETY: the raw pointer is the runtime-owned swapchain texture, valid from the acquire in
// `arm` until the release in the submit, which takes the target out of `ROOM` first; every use of
// it is on the engine's immediate context under its mutex.
unsafe impl Send for RoomTarget {}

/// The room panel's target for the frame in flight, or `None` while the frame shows no panel.
static ROOM: Mutex<Option<RoomTarget>> = Mutex::new(None);

static ACQUIRE_FAILED_LOGGED: AtomicBool = AtomicBool::new(false);

static BLIT_FAILED_LOGGED: AtomicBool = AtomicBool::new(false);
