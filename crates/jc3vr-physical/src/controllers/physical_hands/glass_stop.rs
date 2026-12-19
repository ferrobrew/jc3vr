//! Intact glass stops a free palm, pure: whether each probe point of a palm has passed into an
//! intact pane since it was last in front of one, and where a hand body's palm is held.
//!
//! Window glass does not collide with the hand bodies (`docs/engine/rendering/window-glass.md`),
//! and the solid probes step past it, so without this a hand goes straight through a window. Each
//! tick the palm's probe points are cast against intact glass as the solid probes are cast against
//! the world ([`PointProbe`]): a point that crossed a pane is held at it. A probed hand is drawn at
//! the pane, and a hand body's goal is kept on the pane's near side ([`GlassBoundary`]), so the
//! hand slides along the glass rather than through it. Only a strike fast enough cracks the pane
//! (`crate::controllers::glass`), and a pane brought down stops nothing, since the casts step past
//! hidden panes.

use glam::Vec3;
use jc3gi::physics::GameMaterialId;

use crate::controllers::physical_hands::{
    contact::{HandContact, PointContact, PointProbe, SurfaceHit},
    palm::PROBE_POINTS,
};

/// A palm's contact with intact glass on a tick.
#[derive(Debug, Copy, Clone, PartialEq, Default)]
pub(crate) struct GlassContact {
    /// The deepest press into a pane, and its depth, metres.
    pub(crate) press: Option<(SurfaceHit, f32)>,
    /// Whether the palm met the glass this tick, having been clear of it on the last.
    pub(crate) began: bool,
}

impl GlassContact {
    /// The offset that carries the palm back out to the pane, world metres.
    pub(crate) fn clamp_offset(&self) -> Vec3 {
        HandContact { press: self.press }.clamp_offset()
    }
}

/// One palm's probes against intact glass, across ticks.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(crate) struct GlassStop {
    probes: [PointProbe; PROBE_POINTS],
    held: bool,
}

impl GlassStop {
    pub(crate) const fn new() -> Self {
        Self {
            probes: [PointProbe::new(); PROBE_POINTS],
            held: false,
        }
    }

    /// Forget where the palm was: after a teleport, or while the palm is not acting.
    pub(crate) fn reset(&mut self) {
        *self = Self::new();
    }

    /// Whether the palm was held at a pane on the last tick.
    pub(crate) fn held(&self) -> bool {
        self.held
    }

    /// Probe the palm's `points` against intact glass. `anchor` is a position the body keeps in
    /// the open (the shoulder). `cast` returns the first hit between two points that is not a pane
    /// brought down; only its glass hits count.
    pub(crate) fn step(
        &mut self,
        points: [Vec3; PROBE_POINTS],
        anchor: Vec3,
        cast: &mut impl FnMut(Vec3, Vec3) -> Option<SurfaceHit>,
    ) -> GlassContact {
        let mut glass = |from: Vec3, to: Vec3| cast(from, to).filter(is_glass);
        let mut contacts = [PointContact::Clear; PROBE_POINTS];
        for (k, point) in points.into_iter().enumerate() {
            contacts[k] = self.probes[k].step(point, anchor, &mut glass);
        }
        let press = HandContact::fold(&contacts).press;
        let began = press.is_some() && !self.held;
        self.held = press.is_some();
        GlassContact { press, began }
    }
}

/// The plane a hand body's palm centre is held in front of, world space: the pane the palm pressed
/// into, through where the palm's centre sits once its deepest point is back on the glass.
#[derive(Debug, Copy, Clone, PartialEq)]
pub struct GlassBoundary {
    /// A point on the plane.
    pub point: Vec3,
    /// The plane's normal, a unit vector toward the side the palm is held on.
    pub normal: Vec3,
}

impl GlassBoundary {
    /// The boundary for a palm whose centre is at `centre` while it presses `contact`'s pane, or
    /// `None` without a press.
    pub(crate) fn of(centre: Vec3, contact: &GlassContact) -> Option<Self> {
        let (hit, _) = contact.press?;
        let normal = hit.normal.try_normalize()?;
        Some(Self {
            point: centre + contact.clamp_offset(),
            normal,
        })
    }

    /// The boundary moved by `by`, world metres: carried with the frame that carries the player.
    pub fn carried(self, by: Vec3) -> Self {
        if by.is_finite() {
            Self {
                point: self.point + by,
                ..self
            }
        } else {
            self
        }
    }

    /// `point`, moved back along the normal onto the plane when it lies behind it.
    pub fn hold(&self, point: Vec3) -> Vec3 {
        let behind = (self.point - point).dot(self.normal);
        if behind.is_finite() && behind > 0.0 {
            point + self.normal * behind
        } else {
            point
        }
    }
}

/// Whether `hit` is glass: a pane the casts did not step past, so one still standing.
fn is_glass(hit: &SurfaceHit) -> bool {
    hit.material == Some(GameMaterialId::EGameMaterialId_Glass as u32)
}

#[cfg(test)]
mod tests {
    use std::num::NonZeroUsize;

    use pretty_assertions::assert_eq;

    use super::*;
    use crate::controllers::physical_hands::contact::Surface;

    const GLASS: u32 = GameMaterialId::EGameMaterialId_Glass as u32;

    fn pane() -> Surface {
        Surface::Solid {
            object: NonZeroUsize::new(0x1000),
            body: 7,
        }
    }

    /// A window at `z = -1` facing +Z, and a metal frame at `z = -3`.
    fn scene(from: Vec3, to: Vec3) -> Option<SurfaceHit> {
        let crossing = |z: f32| {
            ((from.z < z) != (to.z < z))
                .then(|| from + (to - from) * ((z - from.z) / (to.z - from.z)))
        };
        if let Some(position) = crossing(-1.0) {
            return Some(SurfaceHit {
                position,
                normal: if from.z > -1.0 { Vec3::Z } else { Vec3::NEG_Z },
                surface: pane(),
                material: Some(GLASS),
            });
        }
        crossing(-3.0).map(|position| SurfaceHit {
            position,
            normal: Vec3::Z,
            surface: pane(),
            material: None,
        })
    }

    fn palm(z: f32) -> [Vec3; PROBE_POINTS] {
        [Vec3::new(0.0, 0.0, z); PROBE_POINTS]
    }

    #[test]
    fn a_palm_pushed_through_a_window_is_held_at_it_and_the_meeting_is_noted_once() {
        let mut stop = GlassStop::new();
        let anchor = Vec3::ZERO;
        assert_eq!(
            stop.step(palm(-0.8), anchor, &mut scene),
            GlassContact::default()
        );
        let first = stop.step(palm(-1.1), anchor, &mut scene);
        assert!(first.began);
        assert!(stop.held());
        let (_, depth) = first.press.unwrap();
        assert!((depth - 0.1).abs() < 1e-5, "{depth}");
        assert!(
            first
                .clamp_offset()
                .abs_diff_eq(Vec3::new(0.0, 0.0, 0.1), 1e-5)
        );
        let deeper = stop.step(palm(-1.3), anchor, &mut scene);
        assert!(!deeper.began);
        assert!((deeper.press.unwrap().1 - 0.3).abs() < 1e-5);
        assert_eq!(stop.step(palm(-0.9), anchor, &mut scene).press, None);
        assert!(!stop.held());
    }

    #[test]
    fn a_solid_surface_is_left_to_the_solid_probes() {
        let mut stop = GlassStop::new();
        // Start past the window, so the first cast is from the frame's near side.
        let anchor = Vec3::new(0.0, 0.0, -2.0);
        stop.step(palm(-2.5), anchor, &mut scene);
        assert_eq!(stop.step(palm(-3.2), anchor, &mut scene).press, None);
    }

    #[test]
    fn a_boundary_holds_only_what_lies_behind_it_and_rides_with_the_player() {
        let mut stop = GlassStop::new();
        stop.step(palm(-0.8), Vec3::ZERO, &mut scene);
        let centre = Vec3::new(0.2, 0.0, -1.2);
        let contact = stop.step([centre; PROBE_POINTS], Vec3::ZERO, &mut scene);
        let boundary = GlassBoundary::of(centre, &contact).unwrap();
        assert!(boundary.point.abs_diff_eq(Vec3::new(0.2, 0.0, -1.0), 1e-5));
        // Behind the pane: back onto it, keeping the slide along it.
        let held = boundary.hold(Vec3::new(0.5, 0.3, -1.4));
        assert!(held.abs_diff_eq(Vec3::new(0.5, 0.3, -1.0), 1e-5), "{held}");
        // In front: untouched.
        let free = Vec3::new(0.0, 0.0, -0.5);
        assert_eq!(boundary.hold(free), free);
        let moved = boundary.carried(Vec3::new(0.0, 0.0, 2.0));
        assert!(
            moved
                .hold(Vec3::new(0.0, 0.0, 0.5))
                .abs_diff_eq(Vec3::new(0.0, 0.0, 1.0), 1e-5)
        );
        assert_eq!(boundary.carried(Vec3::NAN), boundary);
        assert_eq!(GlassBoundary::of(centre, &GlassContact::default()), None);
    }
}
