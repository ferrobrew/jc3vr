//! The scope lens's draw, with the constants of the lens shaders: the lens drawn for each eye that is
//! behind it, through that eye's own camera, showing the scope's own [view](crate::views), or a piece
//! of an eye's image while there is none ([`source_eye`]), for which the dispatch's eye images are
//! copied.
//!
//! The lens's plan is the scopes': once per frame they hand over the frame's
//! [`LensFrame`](lens_frame::LensFrame), which every dispatch's capture, mask, and draw read. The mask
//! and the draw take one eye at a time, so a dispatch that draws both eyes side by side runs them
//! twice, with the eye's half of the target selected.

use std::time::{Duration, Instant};

use jc3gi::graphics_engine::{
    device::Device,
    graphics_engine::{GraphicsEngine, get_render_frame_counters},
    texture::Texture,
};
use jc3vr_view::{
    controllers::{
        lens_frame,
        lens_frame::{EyeCamera, LensDraw, LensFrame, LensSource, LensView, VIEW},
    },
    stereo::{collapse_eye, layout::collapse_active},
    views::{ViewImage, image},
};
use parking_lot::Mutex;
use windows::{
    Win32::Graphics::Direct3D11::{D3D11_VIEWPORT, ID3D11DeviceContext},
    core::Interface as _,
};

use crate::{
    controllers::{
        overlay::{view, view::EyeView},
        scope::{
            mask::{MaskConstants, region},
            renderer::{EyeImage, EyeRegion, LensPass, MaskPass, Renderer},
        },
    },
    tuning::RENDER,
};

/// The eye whose image the lens shows `eye` while the scope has no view of its own.
///
/// The eye at the scope has the scope's housing over the magnified region of its own image, so it gets
/// the other eye's, which the scope does not block, when there is one. In two-pass stereo the second
/// eye's is the previous frame's when the first eye is at the scope, reprojected by its own camera. An
/// eye that sees the lens from farther away sees the region beside the scope, and keeps its own image.
pub fn source_eye(eye: usize, at_scope: bool, other_available: bool) -> usize {
    if at_scope && other_available {
        1 - eye.min(1)
    } else {
        eye
    }
}

/// Release the lens pipeline, for eject: it holds each eye's image copy and a render-target view
/// over the engine's back buffer, which keeps that texture alive after the engine resizes off it.
pub fn release_on_eject() {
    STATE.lock().renderer = None;
}

/// Copy the images of the dispatch's eyes while either eye sees some of the lens's picture and the lens
/// has no view of its own to show: one eye's lens can show the other's image. Called under the engine's
/// context lock, before the world-space overlay draws, with `target` the dispatch's final back buffer.
pub fn capture(context: &ID3D11DeviceContext, device: &Device, target: &Texture, eye: usize) {
    // The frame's view, if it gets one, is drawn after this, so the last frame's stands for it: by the
    // time that is too old to show, the copies have begun again.
    let lit = lens_frame::frame().eyes.iter().flatten().any(LensView::lit);
    if !lit || own_view().is_some() {
        return;
    }
    let mut state = STATE.lock();
    let Some(renderer) = state.renderer(device) else {
        return;
    };
    let width = u32::from(target.m_Width);
    let mut copy = |eye: usize, region: EyeRegion, camera: Option<EyeCamera>| {
        let Some(camera) = camera else {
            return Ok(());
        };
        let image = EyeImage {
            region,
            camera,
            taken: Instant::now(),
        };
        renderer.capture(&device.m_Device, context, target, eye, image)
    };
    let result = if collapse_active() {
        let half = width / 2;
        (0..2).try_for_each(|eye| {
            let left = eye as u32 * half;
            copy(eye, EyeRegion { left, width: half }, collapse_camera(eye))
        })
    } else {
        let camera = view::current(eye).map(|(view, _)| camera_of(&view));
        copy(eye, EyeRegion { left: 0, width }, camera)
    };
    if let Err(error) = result {
        report(error);
    }
}

/// Mask what the scene has before the lens for `eye`, for its [`draw`] in the same dispatch. Called
/// under the engine's context lock while the depth is still the eyes' scene's, with `target` the
/// dispatch's final back buffer; under the collapse, the caller has selected the eye with
/// `set_collapse_ui_eye`.
///
/// Without a mask the lens is drawn over everything.
pub fn mask(context: &ID3D11DeviceContext, device: &Device, target: &Texture, eye: usize) {
    let Some((lens, _)) = drawn_for(&lens_frame::frame(), eye) else {
        return;
    };
    // SAFETY: the engine singleton and its main depth texture are live while the engine renders.
    let depth = unsafe { GraphicsEngine::get().and_then(|g| g.m_MainDepthTexture.as_ref()) };
    let Some(depth) = depth.filter(|depth| !depth.m_SRV.as_raw().is_null()) else {
        return;
    };
    let [target_size, depth_size] = [target, depth]
        .map(|texture| [texture.m_Width, texture.m_Height].map(|side| f32::from(side.max(1))));
    let Some((view, viewport)) = view::current(eye) else {
        return;
    };
    let viewport = viewport.unwrap_or(whole(target));
    let camera = camera_of(&view);
    let lens = lens.constants(&camera, &camera);
    let Some(region) = region(&lens, &viewport) else {
        return;
    };
    let mut state = STATE.lock();
    let Some(renderer) = state.renderer(device) else {
        return;
    };
    let pass = MaskPass {
        eye,
        scene_depth: &depth.m_SRV,
        viewport,
        region,
        lens,
        mask: MaskConstants {
            depth_scale: [
                depth_size[0] / target_size[0],
                depth_size[1] / target_size[1],
            ],
            depth_z_row: view.z_row().into(),
            depth_max: depth_size.map(|side| side - 1.0),
            depth_tolerance: RENDER.get().scope_lens.depth_tolerance_m,
            ..MaskConstants::UNMASKED
        },
    };
    if let Err(error) = renderer.mask(&device.m_Device, context, &pass) {
        report(error);
    }
}

/// Draw the lens onto `target` for `eye`, when the eye is behind it and within its reach. Called under
/// the engine's context lock after the frame's view is drawn; under the collapse, the caller has
/// selected the eye with `set_collapse_ui_eye`.
pub fn draw(context: &ID3D11DeviceContext, device: &Device, target: &Texture, eye: usize) {
    if jc3vr_core::clean_view::hides_everything() {
        return;
    }
    let frame = lens_frame::frame();
    let Some((lens, seen)) = drawn_for(&frame, eye) else {
        return;
    };
    let mut state = STATE.lock();
    let Some((view, viewport)) = view::current(eye) else {
        return;
    };
    let Some(renderer) = state.renderer(device) else {
        return;
    };
    let camera = camera_of(&view);
    let max_copy_age = Duration::from_millis(RENDER.get().scope_lens.max_copy_age_ms);
    let fresh = |eye: usize| {
        renderer
            .copy(eye)
            .filter(|copy| copy.image.taken.elapsed() < max_copy_age)
    };
    let at_scope = frame.sighting == Some(eye);
    let image_of = source_eye(eye, at_scope, fresh(1 - eye.min(1)).is_some());
    let (source, picture, source_camera) = if !seen.lit() {
        (LensSource::Black, None, camera)
    } else if let Some(view) = own_view() {
        let camera = EyeCamera {
            position: view.camera.pose.position,
            offset_view_projection: view.camera.offset_view_projection(),
        };
        (LensSource::View, Some(view.shader_view), camera)
    } else if let Some(copy) = fresh(image_of) {
        let picture = Some(copy.view.clone());
        (LensSource::Eye(image_of), picture, copy.image.camera)
    } else {
        (LensSource::Black, None, camera)
    };
    let pass = LensPass {
        eye,
        target: &target.m_Texture,
        viewport: viewport.unwrap_or(whole(target)),
        lens: lens.constants(&camera, &source_camera),
        picture,
    };
    let drawn = renderer.draw(&device.m_Device, context, &pass);
    drop(state);
    match drawn {
        Ok(()) => lens_frame::record_drawn(eye, source),
        Err(error) => report(error),
    }
}

struct State {
    renderer: Option<Renderer>,
    /// Set when the pipeline could not be built, so that it is not retried every frame.
    failed: bool,
}

impl State {
    /// The pipeline, built on first use.
    fn renderer(&mut self, device: &Device) -> Option<&mut Renderer> {
        if self.failed {
            return None;
        }
        if self.renderer.is_none() {
            match Renderer::new(&device.m_Device) {
                Ok(renderer) => self.renderer = Some(renderer),
                Err(error) => {
                    self.failed = true;
                    report(error);
                    return None;
                }
            }
        }
        self.renderer.as_mut()
    }
}

static STATE: Mutex<State> = Mutex::new(State {
    renderer: None,
    failed: false,
});

/// The lens of `frame` and what `eye` sees of it, when the lens is drawn for that eye.
fn drawn_for(frame: &LensFrame, eye: usize) -> Option<(LensDraw, LensView)> {
    frame.lens.zip(frame.eyes.get(eye).copied().flatten())
}

/// The scope's view, when it is this frame's or the last one's: in two-pass stereo it is drawn after
/// the second eye, so the first shows the frame before's, placed by the camera it was drawn with.
fn own_view() -> Option<ViewImage> {
    // SAFETY: the counters live for the process, and stand still while a dispatch draws.
    let frame = unsafe { get_render_frame_counters() }.m_FrameIndex;
    image(VIEW).filter(|image| frame.wrapping_sub(image.frame) <= 1)
}

/// The viewport that covers all of `target`.
fn whole(target: &Texture) -> D3D11_VIEWPORT {
    D3D11_VIEWPORT {
        TopLeftX: 0.0,
        TopLeftY: 0.0,
        Width: f32::from(target.m_Width),
        Height: f32::from(target.m_Height),
        MinDepth: 0.0,
        MaxDepth: 1.0,
    }
}

/// An eye's camera under the collapse, which keeps the render camera centred.
fn collapse_camera(eye: usize) -> Option<EyeCamera> {
    let eye = collapse_eye(eye)?;
    // The lens is drawn after FSR has resolved the eye, so it takes the projection without FSR's
    // jitter, as `view::current` does.
    Some(camera_of(&EyeView::from_eye_world(
        eye.world(),
        eye.params.unjittered_projection_reverse_z(),
    )))
}

fn camera_of(view: &EyeView) -> EyeCamera {
    EyeCamera {
        position: view.position,
        offset_view_projection: view.offset_view_projection,
    }
}

fn report(error: anyhow::Error) {
    lens_frame::report_error(format!("{error:#}"));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_eye_at_the_scope_takes_the_other_eyes_image_when_available() {
        assert_eq!(source_eye(0, true, true), 1);
        assert_eq!(source_eye(1, true, true), 0);
        assert_eq!(source_eye(1, true, false), 1);
        assert_eq!(source_eye(0, false, true), 0);
        assert_eq!(source_eye(1, false, true), 1);
    }
}
