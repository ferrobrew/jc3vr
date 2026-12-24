//! The frame's scope lens as the scopes plan it and the lens pass reads it: the lens's geometry,
//! the constants of the lens shaders derived from it, and the pass's readout.
//!
//! The scopes, in the weapons layer, hand the frame's [`LensFrame`] over once per frame with
//! [`set_frame`]; the lens pass reads it with [`frame`] on every dispatch and records what it drew
//! here.

use body_rig::math::smooth::smoothstep_between;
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
    /// The distance along the sight line from the eyepiece to the aim point, metres.
    pub focus_m: f32,
    /// The lens's radius, metres.
    pub radius_m: f32,
    /// The lens's magnification.
    pub zoom: f32,
    /// Where the dark rim starts, as a fraction of the lens radius.
    pub vignette_start: f32,
    pub pupil: ExitPupil,
}

/// A scope's exit pupil: the small disc in the air behind the eyepiece, on the scope's axis, that all
/// of the scope's light leaves through.
///
/// A point of the lens is lit for an eye whose line to it passes through the disc. The disc stays
/// where it is as the eye moves. An eye near it sees the whole lens lit, and one that draws back sees
/// a lit spot that shrinks and slides across the lens as the eye leaves the axis.
///
/// The disc has its own size for an eye that draws back, and is taken to be larger for one at the scope.
/// A real rifle is held to the eye by the stock and the cheek, and hands in the air are not that steady:
/// through a disc of its real size the picture would go dark with every tremor.
#[derive(Debug, Copy, Clone, PartialEq)]
pub struct ExitPupil {
    /// How far behind the lens it is, metres.
    pub back_m: f32,
    /// The disc's own radius, metres.
    pub radius_m: f32,
    /// The radius it is taken to have for an eye at the scope, metres.
    pub near_radius_m: f32,
    /// How far behind the lens an eye is at the scope up to, metres.
    pub near_m: f32,
    /// How far behind the lens an eye sees the disc at its own size from, metres.
    pub far_m: f32,
}

impl ExitPupil {
    /// How far along the way from the lens to an eye `behind_m` behind it the disc is, as a share of
    /// that way, which is past one for an eye nearer the lens than the disc.
    ///
    /// The line from an eye `x` off the axis through the point `q` of the lens crosses the disc's
    /// plane at `q * (1 - share) + x * share`.
    pub fn share(self, behind_m: f32) -> f32 {
        self.back_m / behind_m.max(MIN_BEHIND_M)
    }

    /// The disc's radius for an eye `behind_m` behind the lens, metres.
    pub fn radius(self, behind_m: f32) -> f32 {
        let back = smoothstep_between(self.near_m, self.far_m, behind_m);
        self.near_radius_m + (self.radius_m - self.near_radius_m) * back
    }
}

/// What an eye behind the lens sees of a scope's picture, and from where.
#[derive(Debug, Copy, Clone, PartialEq)]
pub struct LensView {
    /// How far behind the lens the eye is, along the scope's axis, metres.
    pub behind_m: f32,
    /// How far off the scope's axis the eye is, metres.
    pub off_axis_m: f32,
    /// How much of the picture it sees there.
    pub picture: LensPicture,
}

impl LensView {
    /// The eye's distance from the lens's centre, metres.
    pub fn distance_m(&self) -> f32 {
        self.behind_m.hypot(self.off_axis_m)
    }

    /// Whether the eye sees any of the picture.
    pub fn lit(&self) -> bool {
        self.picture != LensPicture::Dark
    }
}

/// How much of a scope's picture an eye sees.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum LensPicture {
    /// All of it.
    Whole,
    /// A part of it, with the rest of the lens black.
    Part,
    /// None of it: the lens is black.
    Dark,
}

impl LensPicture {
    pub fn label(self) -> &'static str {
        match self {
            LensPicture::Whole => "the whole picture",
            LensPicture::Part => "part of the picture",
            LensPicture::Dark => "only black",
        }
    }
}

impl LensDraw {
    /// The lens draw's constants for `eye`, reading the image of `source`.
    pub fn constants(&self, eye: &EyeCamera, source: &EyeCamera) -> LensConstants {
        let (right, up) = lens_basis(self.direction);
        let behind_m = (self.eyepiece - eye.position).dot(self.direction);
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
            pupil_radius: self.pupil.radius(behind_m),
            pupil_share: self.pupil.share(behind_m),
            padding: [0.0; 2],
        }
    }
}

/// The constants of the lens shaders' `cbuffer Lens`.
#[repr(C)]
#[derive(Debug, Copy, Clone, PartialEq, Default)]
pub struct LensConstants {
    /// The eye's view-projection of a position relative to it.
    pub view_projection: [f32; 16],
    /// The source eye's view-projection of a position relative to it.
    pub source_view_projection: [f32; 16],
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
    /// The exit pupil's radius for the eye ([`ExitPupil::radius`]), and how far along the way from the
    /// lens to the eye it is ([`ExitPupil::share`]).
    pub pupil_radius: f32,
    pub pupil_share: f32,
    pub padding: [f32; 2],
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
    /// The hand that holds the scoped weapon the lens is on.
    pub hand: Option<Hand>,
    /// The lens, while a scoped weapon is held.
    pub lens: Option<LensDraw>,
    /// What each eye sees of the lens, or `None` for an eye it is not drawn for, which is one before
    /// the eyepiece or out of reach of it.
    pub eyes: [Option<LensView>; 2],
    /// The eye at the scope: close behind the eyepiece and seeing some of the picture. A scope held
    /// away from the face has none, though the eyes see its lens.
    pub sighting: Option<usize>,
    /// How far off the sight line the picture reaches for the eyes that see any of it, as a tangent.
    pub reach: Option<f32>,
}

/// Where the picture an eye sees in the lens comes from.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum LensSource {
    /// The scope's own [`VIEW`].
    View,
    /// An enlarged piece of an eye's image, while there is no view.
    Eye(usize),
    /// Nothing: the lens is black.
    Black,
}

/// The draw's readout: what the lens drew and its last failure.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct LensDrawStatus {
    /// What the lens last showed each eye, while it is drawn for that eye.
    pub drawn: [Option<LensSource>; 2],
    /// Times the lens was drawn, once for each eye, since the payload loaded.
    pub draws: u64,
    /// The last failure to build the pipeline, copy an eye, or draw.
    pub error: Option<String>,
}

/// Hand the pass the frame's lens. Called once per frame, before the frame's first capture; it clears
/// the readout of an eye the lens is not drawn for.
pub fn set_frame(frame: LensFrame) {
    *FRAME.lock() = frame;
    let mut status = STATUS.lock();
    for (drawn, seen) in status.drawn.iter_mut().zip(frame.eyes) {
        *drawn = drawn.filter(|_| seen.is_some());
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
    status.drawn[eye.min(1)] = Some(source);
    status.draws += 1;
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
    hand: None,
    lens: None,
    eyes: [None; 2],
    sighting: None,
    reach: None,
});

static STATUS: Mutex<LensDrawStatus> = Mutex::new(LensDrawStatus {
    drawn: [None; 2],
    draws: 0,
    error: None,
});

/// The nearest to the lens an eye is taken to be, so that the exit pupil's share stays finite.
const MIN_BEHIND_M: f32 = 1e-3;

#[cfg(test)]
mod tests {
    use super::*;

    const PUPIL: ExitPupil = ExitPupil {
        back_m: 0.12,
        radius_m: 0.005,
        near_radius_m: 0.012,
        near_m: 0.25,
        far_m: 0.45,
    };

    /// The disc is wide for an eye at the scope, has its own size at arm's length, and narrows without a
    /// step in between.
    #[test]
    fn the_exit_pupil_narrows_as_the_eye_draws_back() {
        for (behind_m, radius_m) in [(0.0, 0.012), (0.25, 0.012), (0.45, 0.005), (0.9, 0.005)] {
            assert!((PUPIL.radius(behind_m) - radius_m).abs() < 1e-6);
        }
        let between: Vec<f32> = (0..=20)
            .map(|step| PUPIL.radius(0.25 + 0.01 * step as f32))
            .collect();
        assert!(
            between
                .windows(2)
                .all(|pair| pair[1] <= pair[0] && pair[0] - pair[1] < 0.001)
        );
    }

    /// The exit pupil stays where it is: the share places it at the same distance behind the lens for
    /// an eye at any distance, and past an eye nearer than it.
    #[test]
    fn the_exit_pupil_is_fixed_behind_the_lens() {
        let pupil = PUPIL;
        for behind_m in [0.05, 0.12, 0.17, 0.6] {
            assert!((pupil.share(behind_m) * behind_m - 0.12).abs() < 1e-6);
        }
        assert!(pupil.share(0.05) > 1.0);
        assert!(pupil.share(0.0).is_finite());
    }

    /// Each eye's constants take the share from its own place behind the lens.
    #[test]
    fn each_eye_has_its_own_share_of_the_way_to_the_pupil() {
        let lens = LensDraw {
            eyepiece: Vec3::new(1.0, 2.0, 3.0),
            direction: Vec3::X,
            focus_m: 100.0,
            radius_m: 0.013,
            zoom: 4.0,
            vignette_start: 0.7,
            pupil: PUPIL,
        };
        let share = |offset: Vec3| {
            let eye = EyeCamera {
                position: lens.eyepiece + offset,
                offset_view_projection: Mat4::IDENTITY,
            };
            lens.constants(&eye, &eye).pupil_share
        };
        assert!((share(Vec3::new(-0.24, 0.0, 0.032)) - 0.5).abs() < 1e-5);
        assert!((share(Vec3::new(-0.6, 0.1, -0.032)) - 0.2).abs() < 1e-5);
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
