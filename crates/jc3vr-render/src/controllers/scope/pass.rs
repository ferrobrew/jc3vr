//! The scope lens's draw, with the constants of the lens shaders: the lens drawn on the sighting eye,
//! showing the scope's own [view](crate::views), or a piece of an eye's image while there is none, for
//! which the dispatch's eye images are copied.
//!
//! The lens's plan is the scopes': once per frame they hand over the frame's [`LensFrame`]
//! ([`jc3vr_view::controllers::lens_frame`]), which the capture and the draw of every
//! dispatch read.

use std::time::Duration;

use jc3gi::graphics_engine::{
    device::Device, graphics_engine::get_render_frame_counters, texture::Texture,
};
use jc3vr_view::{
    controllers::{
        lens_frame,
        lens_frame::{EyeCamera, LensFrame, LensSource, VIEW},
    },
    stereo::{collapse_eye, layout::collapse_active},
    views::{ViewImage, image},
};
use parking_lot::Mutex;
use windows::Win32::Graphics::Direct3D11::{D3D11_VIEWPORT, ID3D11DeviceContext};

use crate::{
    controllers::{
        overlay::{view, view::EyeView},
        scope::renderer::{EyeRegion, Renderer},
    },
    tuning::RENDER,
};

/// The eye whose image the lens reads: the other eye when its image is available, since the scope
/// does not block it (in two-pass stereo the second eye's image is the previous frame's when the
/// first eye sights, reprojected by its own camera), and the sighting eye's own otherwise, whose
/// magnified region shows the scope's own model.
pub fn source_eye(sighting: usize, other_available: bool) -> usize {
    if other_available {
        1 - sighting.min(1)
    } else {
        sighting
    }
}

/// Release the lens pipeline, for eject: it holds each eye's image copy and a render-target view
/// over the engine's back buffer, which keeps that texture alive after the engine resizes off it.
pub fn release_on_eject() {
    STATE.lock().renderer = None;
}

/// Copy the dispatch's eye images for the lens while a scoped weapon is held and the lens has no view of
/// its own to show. Called under the engine's context lock, before the world-space overlay draws, with
/// `target` the dispatch's final back buffer.
pub fn capture(context: &ID3D11DeviceContext, device: &Device, target: &Texture, eye: usize) {
    // The frame's view, if it gets one, is drawn after this, so the last frame's stands for it: by the
    // time that is too old to show, the copies have begun again.
    if !lens_frame::frame().armed || own_view().is_some() {
        return;
    }
    let mut state = STATE.lock();
    let Some(renderer) = state.renderer(device) else {
        return;
    };
    let width = u32::from(target.m_Width);
    let result = if collapse_active() {
        let half = width / 2;
        (0..2).try_for_each(|e| {
            let Some(camera) = collapse_camera(e) else {
                return Ok(());
            };
            let region = EyeRegion {
                left: e as u32 * half,
                width: half,
            };
            renderer.capture(&device.m_Device, context, target, region, e, camera)
        })
    } else {
        match view::current(eye) {
            Some((v, _)) => renderer.capture(
                &device.m_Device,
                context,
                target,
                EyeRegion { left: 0, width },
                eye,
                camera_of(&v),
            ),
            None => Ok(()),
        }
    };
    if let Err(error) = result {
        report(error);
    }
}

/// Draw the lens onto `target` for `eye`, when `eye` sights through it. Called under the engine's
/// context lock after the frame's view is drawn; under the collapse, the caller has selected the eye
/// with `set_collapse_ui_eye`.
pub fn draw(context: &ID3D11DeviceContext, device: &Device, target: &Texture, eye: usize) {
    if jc3vr_core::clean_view::hides_everything() {
        return;
    }
    let LensFrame {
        lens: Some(lens),
        sighting: Some(sighting),
        ..
    } = lens_frame::frame()
    else {
        return;
    };
    if sighting != eye {
        return;
    }
    let mut state = STATE.lock();
    let view = own_view();
    let Some((v, viewport)) = view::current(eye) else {
        return;
    };
    let Some(renderer) = state.renderer(device) else {
        return;
    };
    let (source, picture, camera) = if let Some(view) = view {
        let camera = EyeCamera {
            position: view.camera.pose.position,
            offset_view_projection: view.camera.offset_view_projection(),
        };
        (LensSource::View, view.shader_view, camera)
    } else {
        let max_copy_age = Duration::from_millis(RENDER.get().scope_lens.max_copy_age_ms);
        let fresh = |e: usize| {
            renderer
                .copy(e)
                .filter(|c| c.taken.elapsed() < max_copy_age)
        };
        let source = source_eye(eye, fresh(1 - eye.min(1)).is_some());
        let Some(copy) = fresh(source) else {
            return;
        };
        // The own image is this dispatch's copy, taken with this eye's camera.
        let camera = if source == eye {
            camera_of(&v)
        } else {
            copy.camera
        };
        (LensSource::Eye(source), copy.view.clone(), camera)
    };
    let constants = lens.constants(&camera_of(&v), &camera);
    let viewport = viewport.unwrap_or(D3D11_VIEWPORT {
        TopLeftX: 0.0,
        TopLeftY: 0.0,
        Width: f32::from(target.m_Width),
        Height: f32::from(target.m_Height),
        MinDepth: 0.0,
        MaxDepth: 1.0,
    });
    let drawn = renderer.draw(
        &device.m_Device,
        context,
        target,
        viewport,
        &constants,
        picture,
    );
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

/// The scope's view, when it is this frame's or the last one's: in two-pass stereo it is drawn after
/// the second eye, so the first shows the frame before's, placed by the camera it was drawn with.
fn own_view() -> Option<ViewImage> {
    // SAFETY: the counters live for the process, and stand still while a dispatch draws.
    let frame = unsafe { get_render_frame_counters() }.m_FrameIndex;
    image(VIEW).filter(|image| frame.wrapping_sub(image.frame) <= 1)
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
    fn the_source_is_the_other_eye_only_when_available() {
        assert_eq!(source_eye(0, true), 1);
        assert_eq!(source_eye(1, true), 0);
        assert_eq!(source_eye(1, false), 1);
    }
}
