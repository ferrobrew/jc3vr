//! Intact glass stops a free palm, pure: whether each probe point of a palm has passed into an
//! intact pane since it was last in front of one, and where a hand body's palm is held.
//!
//! Window glass does not collide with the hand bodies (`docs/engine/rendering/window-glass.md`),
//! and the solid probes step past it, so without this a hand goes straight through a window. Each
//! tick the palm's probe points are cast against intact glass as the solid probes are cast against
//! the world: a point that crossed a pane is held at it. A probed hand is drawn at the pane, and a
//! hand body's goal is kept on the pane's near side ([`GlassBoundary`]), so the hand slides along
//! the glass rather than through it. Only a strike fast enough cracks the pane
//! (`crate::controllers::glass`), and a pane brought down stops nothing, since the casts step past
//! hidden panes.
//!
//! A solid surface is left to the solid probes and the hand bodies, but it opens no way round the
//! glass beside it ([`GlassProbe`]): a point pressed through a door's panel is remembered on the
//! panel's near side, so raised from there behind the window it is still held by the glass.
//!
//! A hand in a vehicle's seat is probed in the cockpit frame instead
//! ([`GlassStop::step_in_cockpit`]), which the vehicle carries, so where each point was last in
//! front of a pane stays where it was in the vehicle while the vehicle moves under it.

use body_rig::math::geometry::cast_segment;
use glam::Vec3;
use jc3gi::physics::GameMaterialId;
use jc3vr_view::controllers::cockpit::CockpitTransform;

use crate::controllers::physical_hands::{
    contact::{HandContact, PointContact, Surface, SurfaceHit, depth_behind},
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

/// The pane that holds a palm, as a plane.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(crate) struct GlassPane {
    /// A point of the pane.
    pub(crate) point: Vec3,
    /// The pane's normal, toward the side the palm came from.
    pub(crate) normal: Vec3,
}

impl GlassPane {
    /// Whether `point` is still on the side of the pane the palm came from.
    pub(crate) fn in_front(&self, point: Vec3) -> bool {
        (point - self.point).dot(self.normal) > 0.0
    }
}

/// One palm's probes against intact glass, across ticks.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(crate) struct GlassStop {
    probes: [GlassProbe; PROBE_POINTS],
    /// The pane the palm pressed into on the last tick, in the frame the probes step in.
    pane: Option<GlassPane>,
    /// Whether the probes step in the cockpit frame rather than the world.
    in_cockpit: bool,
}

impl GlassStop {
    pub(crate) const fn new() -> Self {
        Self {
            probes: [GlassProbe::new(); PROBE_POINTS],
            pane: None,
            in_cockpit: false,
        }
    }

    /// Forget where the palm was: after a teleport, or while the palm is not acting.
    pub(crate) fn reset(&mut self) {
        *self = Self::new();
    }

    /// The pane that held the palm on the last tick, if one did, in the cockpit frame `frame`.
    pub(crate) fn pane(&self, frame: &CockpitTransform) -> Option<GlassPane> {
        let pane = self.pane?;
        if self.in_cockpit {
            return Some(pane);
        }
        frame.is_usable().then(|| GlassPane {
            point: frame.point_to_cockpit(pane.point),
            normal: frame.direction_to_cockpit(pane.normal),
        })
    }

    /// Probe the palm's `points` against intact glass, in the world. `anchor` is a position the
    /// body keeps in the open (the shoulder). `cast` returns the first hit between two points that
    /// is not a pane brought down.
    pub(crate) fn step(
        &mut self,
        points: [Vec3; PROBE_POINTS],
        anchor: Vec3,
        cast: &mut impl FnMut(Vec3, Vec3) -> Option<SurfaceHit>,
    ) -> GlassContact {
        self.in_cockpit = false;
        self.probe(points, anchor, cast)
    }

    fn probe(
        &mut self,
        points: [Vec3; PROBE_POINTS],
        anchor: Vec3,
        cast: &mut impl FnMut(Vec3, Vec3) -> Option<SurfaceHit>,
    ) -> GlassContact {
        let mut contacts = [PointContact::Clear; PROBE_POINTS];
        for (k, point) in points.into_iter().enumerate() {
            contacts[k] = self.probes[k].step(point, anchor, cast);
        }
        let press = HandContact::fold(&contacts).press;
        let began = press.is_some() && self.pane.is_none();
        self.pane = press.map(|(hit, _)| GlassPane {
            point: hit.position,
            normal: hit.normal,
        });
        GlassContact { press, began }
    }

    /// Probe as [`Self::step`] a palm that rides in a vehicle's seat, in the cockpit frame `frame`:
    /// the frame the vehicle carries, so that where each point was last in front of a pane stays
    /// where it was in the vehicle as the vehicle moves under it. Remembered in the world, a point
    /// in a moving vehicle would be cast from where the road was, through the vehicle's own glass.
    ///
    /// `points` and `anchor` are world space, and `cast` casts between world points; the contact,
    /// its depth, and its [`GlassContact::clamp_offset`] are in the cockpit frame. Every call for a
    /// palm must use this or [`Self::step`] alone, since the memory is in the frame it was taken
    /// in. A frame that cannot carry a point both ways probes nothing.
    pub(crate) fn step_in_cockpit(
        &mut self,
        frame: &CockpitTransform,
        points: [Vec3; PROBE_POINTS],
        anchor: Vec3,
        cast: &mut impl FnMut(Vec3, Vec3) -> Option<SurfaceHit>,
    ) -> GlassContact {
        if !frame.is_usable() {
            self.reset();
            return GlassContact::default();
        }
        let mut cockpit_cast = |from: Vec3, to: Vec3| {
            cast(frame.point_to_world(from), frame.point_to_world(to)).map(|hit| SurfaceHit {
                position: frame.point_to_cockpit(hit.position),
                normal: frame.direction_to_cockpit(hit.normal),
                ..hit
            })
        };
        self.in_cockpit = true;
        self.probe(
            points.map(|point| frame.point_to_cockpit(point)),
            frame.point_to_cockpit(anchor),
            &mut cockpit_cast,
        )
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

/// One probe point's memory across ticks: the last place it was in the open, on the near side of
/// everything it has since been pressed into.
///
/// It is the solid probes' [`PointProbe`](crate::controllers::physical_hands::contact::PointProbe)
/// but for a solid surface, which presses nothing here. Taking a point behind one as in the open
/// would move its memory to the far side of the glass beside it, so its memory slides along the
/// solid surface's near side instead, as far as the way there is clear.
#[derive(Debug, Copy, Clone, PartialEq)]
struct GlassProbe {
    open: Option<Vec3>,
}

impl GlassProbe {
    const fn new() -> Self {
        Self { open: None }
    }

    fn step(
        &mut self,
        point: Vec3,
        anchor: Vec3,
        cast: &mut impl FnMut(Vec3, Vec3) -> Option<SurfaceHit>,
    ) -> PointContact {
        let mut blocked = |from: Vec3, to: Vec3| {
            // A character is neither glass nor a way round it.
            cast_segment(from, to, cast)
                .filter(|hit| !matches!(hit.surface, Surface::Character { .. }))
        };
        let from = self.open.unwrap_or(anchor);
        let Some(hit) = blocked(from, point) else {
            self.open = Some(point);
            return PointContact::Clear;
        };
        // The shoulder's own clear line to the point forgives a stale start. A line that only a
        // solid surface breaks says nothing of the glass, so it forgives nothing.
        if from != anchor && blocked(anchor, point).is_none() {
            self.open = Some(point);
            return PointContact::Clear;
        }
        let depth = depth_behind(hit, point);
        if is_glass(&hit) {
            return PointContact::Pressed { hit, depth };
        }
        let near = point + hit.normal.normalize_or_zero() * (depth + CLEAR_OF_SURFACE_M);
        if blocked(from, near).is_some() {
            return PointContact::Clear;
        }
        self.open = Some(near);
        // Slid along to the glass, the point may be behind it already.
        match blocked(near, point) {
            Some(hit) if is_glass(&hit) => PointContact::Pressed {
                hit,
                depth: depth_behind(hit, point),
            },
            _ => PointContact::Clear,
        }
    }
}

/// How far off a solid surface a point's memory is kept, metres, so that the next cast from it does
/// not start on the surface. A numerical margin, not a feel.
const CLEAR_OF_SURFACE_M: f32 = 0.002;

/// Whether `hit` is glass: a pane the casts did not step past, so one still standing.
fn is_glass(hit: &SurfaceHit) -> bool {
    hit.material == Some(GameMaterialId::EGameMaterialId_Glass as u32)
}

#[cfg(test)]
mod tests {
    use jc3vr_core::game_ptr::GamePtr;
    use pretty_assertions::assert_eq;

    use super::*;
    use crate::controllers::physical_hands::contact::Surface;

    const GLASS: u32 = GameMaterialId::EGameMaterialId_Glass as u32;

    fn pane() -> Surface {
        Surface::Solid {
            object: GamePtr::new(0x1000 as *const _),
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
        assert!(stop.pane.is_some());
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
        assert!(stop.pane.is_none());
    }

    #[test]
    fn a_solid_surface_is_left_to_the_solid_probes() {
        let mut stop = GlassStop::new();
        // Start past the window, so the first cast is from the frame's near side.
        let anchor = Vec3::new(0.0, 0.0, -2.0);
        stop.step(palm(-2.5), anchor, &mut scene);
        assert_eq!(stop.step(palm(-3.2), anchor, &mut scene).press, None);
    }

    /// A car's door seen from the side the player stands on: a panel below `y = 0` and a window
    /// above it, both at `z = -1` facing +Z.
    fn door(from: Vec3, to: Vec3) -> Option<SurfaceHit> {
        if (from.z < -1.0) == (to.z < -1.0) {
            return None;
        }
        let position = from + (to - from) * ((-1.0 - from.z) / (to.z - from.z));
        Some(SurfaceHit {
            position,
            normal: if from.z > -1.0 { Vec3::Z } else { Vec3::NEG_Z },
            surface: pane(),
            material: (position.y >= 0.0).then_some(GLASS),
        })
    }

    #[test]
    fn a_palm_pressed_through_the_door_panel_is_held_by_the_window_above_it() {
        for anchor in [Vec3::new(0.0, 0.4, 0.0), Vec3::new(0.0, -0.4, 0.0)] {
            let mut stop = GlassStop::new();
            let at = |y: f32, z: f32| [Vec3::new(0.0, y, z); PROBE_POINTS];
            assert_eq!(stop.step(at(-0.3, -0.9), anchor, &mut door).press, None);
            // Into the panel, which is the solid probes' and the hand body's to stop.
            for depth in [0.05, 0.1, 0.15] {
                let contact = stop.step(at(-0.3, -1.0 - depth), anchor, &mut door);
                assert_eq!(contact.press, None);
            }
            // Raised from behind the panel to behind the window.
            stop.step(at(-0.1, -1.15), anchor, &mut door);
            let raised = stop.step(at(0.1, -1.15), anchor, &mut door);
            let (_, depth) = raised.press.expect("the window holds the palm");
            assert!((depth - 0.15).abs() < 1e-4, "{depth}");
            // Lowered and raised again, and still held.
            stop.step(at(-0.2, -1.15), anchor, &mut door);
            assert!(stop.step(at(0.2, -1.15), anchor, &mut door).press.is_some());
            // Drawn back out in front of the window, it is free.
            assert_eq!(stop.step(at(0.2, -0.9), anchor, &mut door).press, None);
        }
    }

    #[test]
    fn a_held_palm_knows_its_pane_in_the_cockpit() {
        let mut stop = GlassStop::new();
        let frame = driving(0.0);
        stop.step(palm(-0.8), Vec3::ZERO, &mut scene);
        assert_eq!(stop.pane(&frame), None);
        stop.step(palm(-1.1), Vec3::ZERO, &mut scene);
        let pane = stop.pane(&frame).unwrap();
        assert!(pane.in_front(frame.point_to_cockpit(Vec3::new(0.3, 0.2, -0.9))));
        assert!(!pane.in_front(frame.point_to_cockpit(Vec3::new(0.3, 0.2, -1.1))));
        // A seated palm's pane is in the cockpit already.
        let mut stop = GlassStop::new();
        seated(&mut stop, frame, Vec3::new(0.0, 0.0, -0.8));
        seated(&mut stop, frame, Vec3::new(0.0, 0.0, -1.1));
        let pane = stop.pane(&driving(3.0)).unwrap();
        assert!(pane.in_front(Vec3::new(0.0, 0.0, -0.9)));
        assert!(!pane.in_front(Vec3::new(0.0, 0.0, -1.05)));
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

    /// A car in its own frame `car`: an intact windshield at cockpit `z = -1` across `|x| <= 0.7`,
    /// and no glass in its side windows. The cast takes and gives world points.
    fn car(car: CockpitTransform) -> impl FnMut(Vec3, Vec3) -> Option<SurfaceHit> {
        move |from: Vec3, to: Vec3| {
            let (a, b) = (car.point_to_cockpit(from), car.point_to_cockpit(to));
            if (a.z < -1.0) == (b.z < -1.0) {
                return None;
            }
            let at = a + (b - a) * ((-1.0 - a.z) / (b.z - a.z));
            (at.x.abs() <= 0.7).then(|| SurfaceHit {
                position: car.point_to_world(at),
                normal: car.direction_to_world(if a.z > -1.0 { Vec3::Z } else { Vec3::NEG_Z }),
                surface: pane(),
                material: Some(GLASS),
            })
        }
    }

    /// The car's cockpit frame once it has driven `driven` world metres ahead, turned a little and
    /// at a world scale of its own, so that the stop's lengths are the cockpit's.
    fn driving(driven: f32) -> CockpitTransform {
        let body = glam::Quat::from_rotation_y(0.4);
        CockpitTransform::from_origin(body * Vec3::new(0.0, 0.0, -driven), body, 1.5)
    }

    const SHOULDER: Vec3 = Vec3::new(0.0, 0.3, 0.0);

    /// Step `stop` with a palm whose probe points are all at `palm` in the cockpit of `frame`.
    fn seated(stop: &mut GlassStop, frame: CockpitTransform, palm: Vec3) -> GlassContact {
        stop.step_in_cockpit(
            &frame,
            [frame.point_to_world(palm); PROBE_POINTS],
            frame.point_to_world(SHOULDER),
            &mut car(frame),
        )
    }

    #[test]
    fn a_seated_palm_reaching_through_the_windshield_is_held_at_it_as_the_car_drives() {
        let mut stop = GlassStop::new();
        assert_eq!(
            seated(&mut stop, driving(0.0), Vec3::new(0.0, 0.0, -0.8)),
            GlassContact::default()
        );
        let first = seated(&mut stop, driving(2.0), Vec3::new(0.0, 0.0, -1.1));
        assert!(first.began);
        assert!(stop.pane.is_some());
        // Cockpit metres, not the world's: the palm is a tenth of a metre past the glass.
        let (hit, depth) = first.press.unwrap();
        assert!((depth - 0.1).abs() < 1e-4, "{depth}");
        assert!(hit.normal.abs_diff_eq(Vec3::Z, 1e-5));
        assert!(
            first
                .clamp_offset()
                .abs_diff_eq(Vec3::new(0.0, 0.0, 0.1), 1e-4)
        );
        let deeper = seated(&mut stop, driving(4.0), Vec3::new(0.2, 0.0, -1.2));
        assert!(!deeper.began);
        assert!((deeper.press.unwrap().1 - 0.2).abs() < 1e-4);
        assert_eq!(
            seated(&mut stop, driving(6.0), Vec3::new(0.0, 0.0, -0.9)).press,
            None
        );
        assert!(stop.pane.is_none());
    }

    #[test]
    fn a_seated_palm_out_of_an_open_window_is_never_pulled_in_through_the_glass() {
        // The palm leaves through the open side window, then reaches along the outside to in front
        // of the windshield, where the line from the shoulder crosses the glass.
        let path = [
            Vec3::new(-0.5, 0.0, -0.5),
            Vec3::new(-1.0, 0.0, -0.5),
            Vec3::new(-1.0, 0.0, -1.2),
            Vec3::new(0.0, 0.0, -1.2),
        ];
        let mut stop = GlassStop::new();
        let mut remembered_in_world = GlassStop::new();
        let mut last = GlassContact::default();
        let mut last_in_world = GlassContact::default();
        for (tick, palm) in path.into_iter().enumerate() {
            let frame = driving(tick as f32);
            last = seated(&mut stop, frame, palm);
            assert_eq!(last.press, None, "tick {tick}");
            last_in_world = remembered_in_world.step(
                [frame.point_to_world(palm); PROBE_POINTS],
                frame.point_to_world(SHOULDER),
                &mut car(frame),
            );
        }
        assert!(!last.began);
        // Remembered in the world, the last reach would be cast from where the car was a tick ago,
        // through its own windshield, and pulled back inside it.
        assert!(last_in_world.press.is_some());
        // Back in through the windshield from outside: the shoulder sees the palm, so it is not
        // held outside the glass.
        assert_eq!(
            seated(&mut stop, driving(4.0), Vec3::new(0.0, 0.0, -0.8)).press,
            None
        );
    }

    #[test]
    fn a_frame_that_cannot_carry_a_point_probes_nothing_and_forgets() {
        let mut stop = GlassStop::new();
        seated(&mut stop, driving(0.0), Vec3::new(0.0, 0.0, -0.8));
        assert!(
            seated(&mut stop, driving(0.0), Vec3::new(0.0, 0.0, -1.1))
                .press
                .is_some()
        );
        let broken = CockpitTransform::from_origin(Vec3::NAN, glam::Quat::IDENTITY, 1.0);
        let contact = stop.step_in_cockpit(
            &broken,
            [Vec3::ZERO; PROBE_POINTS],
            Vec3::ZERO,
            &mut |_, _| panic!("an unusable frame casts nothing"),
        );
        assert_eq!(contact, GlassContact::default());
        assert!(stop.pane.is_none());
    }
}
