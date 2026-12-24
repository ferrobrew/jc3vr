//! The frame's scope lens as the scopes plan it and the lens pass reads it: the lens's geometry,
//! the constants of the lens shaders derived from it, and the pass's readout.
//!
//! The scopes, in the weapons layer, hand the frame's [`LensFrame`] over once per frame with
//! [`set_frame`]; the lens pass reads it with [`frame`] on every dispatch and records what it drew
//! here.

use glam::{Mat4, Vec3};
use jc3vr_input::frame::Hand;
use parking_lot::Mutex;

use crate::views::ViewId;

/// The [extra view](crate::views) that is the scope's picture: the scopes ask for it, and the lens pass
/// shows it.
pub const VIEW: ViewId = ViewId::new("scope");

/// The lens of the frame, as its draw needs it.
#[derive(Debug, Copy, Clone, PartialEq)]
pub struct LensDraw {
    /// The eyepiece's centre.
    pub eyepiece: Vec3,
    /// The sight line's direction, a unit vector.
    pub direction: Vec3,
    /// The distance along the sight line to the aim point, metres.
    pub focus_m: f32,
    /// The lens's radius, metres.
    pub radius_m: f32,
    /// The lens's magnification.
    pub zoom: f32,
    /// Where the dark rim starts, as a fraction of the lens radius.
    pub vignette_start: f32,
    pub eye_box: EyeBox,
}

/// How far off the scope's axis an eye sees its picture, metres.
#[derive(Debug, Copy, Clone, PartialEq)]
pub struct EyeBox {
    /// The whole picture shows up to here.
    pub clear_m: f32,
    /// None of it does from here on.
    pub dark_m: f32,
}

impl EyeBox {
    /// The light a scope with a lens of `radius` sends the eye: the radius of the beam, and how far
    /// from the lens it is that wide, as a share of the way to the eye.
    ///
    /// A telescope's light leaves the eyepiece through a small disc in the air behind it, the exit
    /// pupil, and a point of the lens is lit for an eye whose line to it passes through that disc.
    /// The disc is placed a share of the way to the eye, so that the picture is whole on the axis at
    /// any distance, and sized so that the far edge of the lens goes dark first at `clear_m` off the
    /// axis and the near edge last at `dark_m`, which draws the crescent between them.
    pub fn pupil(self, radius: f32) -> Pupil {
        let clear = self.clear_m.max(0.0);
        let spread = (self.dark_m - clear).max(1e-4) / (2.0 * radius.max(1e-4));
        let share = 1.0 / (1.0 + spread);
        Pupil {
            share,
            radius: clear * share + radius * (1.0 - share),
        }
    }
}

/// A scope's exit pupil, as the lens shader takes it.
#[derive(Debug, Copy, Clone, PartialEq)]
pub struct Pupil {
    /// How far along the way from the lens to the eye it is.
    pub share: f32,
    /// Metres.
    pub radius: f32,
}

impl LensDraw {
    /// The lens draw's constants for the sighting eye `eye`, reading the image of `source`.
    pub fn constants(&self, eye: &EyeCamera, source: &EyeCamera) -> LensConstants {
        let (right, up) = lens_basis(self.direction);
        let pupil = self.eye_box.pupil(self.radius_m);
        LensConstants {
            view_projection: eye.offset_view_projection.to_cols_array(),
            source_view_projection: source.offset_view_projection.to_cols_array(),
            eyepiece_from_eye: (self.eyepiece - eye.position).to_array(),
            radius: self.radius_m,
            right: right.to_array(),
            zoom: self.zoom.max(1.0),
            up: up.to_array(),
            focus: self.focus_m,
            direction: self.direction.to_array(),
            vignette_start: self.vignette_start.clamp(0.0, 0.99),
            eyepiece_from_source: (self.eyepiece - source.position).to_array(),
            reticle: 1.0,
            pupil_radius: pupil.radius,
            pupil_share: pupil.share,
            padding: [0.0; 2],
        }
    }
}

/// The constants of the lens shaders' `cbuffer Lens`.
#[repr(C)]
#[derive(Debug, Copy, Clone, PartialEq)]
pub struct LensConstants {
    /// The sighting eye's view-projection of a position relative to it.
    pub view_projection: [f32; 16],
    /// The source eye's view-projection of a position relative to it.
    pub(crate) source_view_projection: [f32; 16],
    pub eyepiece_from_eye: [f32; 3],
    pub radius: f32,
    pub right: [f32; 3],
    pub zoom: f32,
    pub up: [f32; 3],
    pub focus: f32,
    pub direction: [f32; 3],
    pub vignette_start: f32,
    pub eyepiece_from_source: [f32; 3],
    /// 1 to draw the reticle, 0 not to.
    pub reticle: f32,
    /// The exit pupil's radius, and how far along the way from the lens to the eye it is ([`Pupil`]).
    pub pupil_radius: f32,
    pub pupil_share: f32,
    pub(crate) padding: [f32; 2],
}

/// An eye's camera as the lens needs it: its position and the view-projection of a position
/// relative to it.
#[derive(Debug, Copy, Clone, PartialEq)]
pub struct EyeCamera {
    pub position: Vec3,
    pub offset_view_projection: Mat4,
}

/// Two unit vectors that span the lens's plane with `direction`, right and up as seen looking along
/// it. The lens is round and its image is mapped through the same vectors, so their roll about the
/// sight line does not change what the lens shows.
pub fn lens_basis(direction: Vec3) -> (Vec3, Vec3) {
    let right = direction
        .cross(Vec3::Y)
        .try_normalize()
        .unwrap_or_else(|| direction.cross(Vec3::Z).normalize());
    let up = right.cross(direction);
    (right, up)
}

/// The frame's lens, as the scopes planned it.
#[derive(Debug, Copy, Clone, PartialEq, Default)]
pub struct LensFrame {
    /// Whether a scoped weapon is held and aimed, so the eyes' images are copied.
    pub armed: bool,
    /// The eye at the eyepiece.
    pub sighting: Option<usize>,
    /// The hand that holds the scoped weapon the lens is on, while one is aimed.
    pub hand: Option<Hand>,
    /// The lens, while armed.
    pub lens: Option<LensDraw>,
    /// How far off the sight line the picture reaches for the eye at the eyepiece, as a tangent, while
    /// that eye sees any of it.
    pub reach: Option<f32>,
}

/// Where the lens's picture comes from.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum LensSource {
    /// The scope's own [`VIEW`].
    View,
    /// An enlarged piece of an eye's image, while there is no view.
    Eye(usize),
}

/// The draw's readout: what the lens drew and its last failure.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct LensDrawStatus {
    /// The eye that sights through the lens, and what it sees there.
    pub drawn: Option<(usize, LensSource)>,
    /// Frames the lens was drawn in, since the payload loaded.
    pub frames: u64,
    /// The last failure to build the pipeline, copy an eye, or draw.
    pub error: Option<String>,
}

/// Hand the pass the frame's lens. Called once per frame, before the frame's first capture; a
/// frame without a sighting eye clears the readout.
pub fn set_frame(frame: LensFrame) {
    *FRAME.lock() = frame;
    if frame.sighting.is_none() {
        STATUS.lock().drawn = None;
    }
}

pub fn draw_status() -> LensDrawStatus {
    STATUS.lock().clone()
}

/// Whether an eye is at the scope of the weapon in `hand`.
pub fn sighted(hand: Hand) -> bool {
    let frame = frame();
    frame.sighting.is_some() && frame.hand == Some(hand)
}

/// The frame's lens, as last handed to the pass.
pub fn frame() -> LensFrame {
    *FRAME.lock()
}

/// Record a draw of the lens on `eye`, showing `source`.
pub fn record_drawn(eye: usize, source: LensSource) {
    let mut status = STATUS.lock();
    status.drawn = Some((eye, source));
    status.frames += 1;
}

/// Record a failure of the pass, logging it when it differs from the last one.
pub fn report_error(message: String) {
    let mut status = STATUS.lock();
    if status.error.as_deref() != Some(message.as_str()) {
        tracing::error!("{message}");
    }
    status.error = Some(message);
}

static FRAME: Mutex<LensFrame> = Mutex::new(LensFrame {
    armed: false,
    sighting: None,
    hand: None,
    lens: None,
    reach: None,
});

static STATUS: Mutex<LensDrawStatus> = Mutex::new(LensDrawStatus {
    drawn: None,
    frames: 0,
    error: None,
});

#[cfg(test)]
mod tests {
    use super::*;

    /// How much of the way from the pupil's centre to its edge the line from an eye `off` the axis
    /// to the lens point `q` radii off it passes.
    fn at_pupil(pupil: Pupil, radius: f32, off: f32, q: f32) -> f32 {
        (off * pupil.share + q * radius * (1.0 - pupil.share)).abs() / pupil.radius
    }

    #[test]
    fn the_picture_is_whole_near_the_axis_and_gone_far_off_it() {
        let radius = 0.02;
        let pupil = EyeBox {
            clear_m: 0.01,
            dark_m: 0.03,
        }
        .pupil(radius);
        for q in [-1.0, 0.0, 1.0] {
            assert!(at_pupil(pupil, radius, 0.0, q) < 1.0);
            assert!(at_pupil(pupil, radius, 0.0099, q) < 1.0);
            assert!(at_pupil(pupil, radius, 0.0301, q) > 1.0);
        }
        // Between the two, the shadow comes in from the side the eye moved to.
        assert!(at_pupil(pupil, radius, 0.02, 1.0) > 1.0);
        assert!(at_pupil(pupil, radius, 0.02, -1.0) < 1.0);
    }

    #[test]
    fn the_basis_is_orthonormal_even_looking_straight_up() {
        for direction in [Vec3::NEG_Z, Vec3::Y, Vec3::new(0.3, -0.2, -0.9).normalize()] {
            let (right, up) = lens_basis(direction);
            assert!((right.length() - 1.0).abs() < 1e-5);
            assert!((up.length() - 1.0).abs() < 1e-5);
            assert!(right.dot(up).abs() < 1e-5);
            assert!(right.dot(direction).abs() < 1e-5);
            assert!(up.dot(direction).abs() < 1e-5);
        }
        let (right, up) = lens_basis(Vec3::NEG_Z);
        assert!(right.distance(Vec3::X) < 1e-5);
        assert!(up.distance(Vec3::Y) < 1e-5);
    }
}
