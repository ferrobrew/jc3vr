//! Where the room-locked panel stands, and when it moves.
//!
//! The panel is placed once, level and upright in front of the head's heading, and then held in
//! the tracking space. It moves only after the head has looked away from it by more than an angle
//! for a time, and then behind a fade ([`FadeSwap`]): out, the move while it is dark, and back in.
//! A panel that has just appeared fades in from dark. The state is pure, so the timing is
//! unit-tested without a headset.

use body_rig::math::angle::heading;
use glam::{Quat, Vec3};

use crate::hud::fade::FadeSwap;

/// The head in the tracking space the panel is held in.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Head {
    pub position: Vec3,
    pub orientation: Quat,
}

/// What the panel is laid out and moved by, from the HUD's tuning.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Layout {
    /// How far in front of the head the panel is placed, metres.
    pub distance_m: f32,
    pub replace: ReplacePolicy,
}

/// When and how the panel moves to a new place.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct ReplacePolicy {
    /// How far the head's gaze must be from the panel's centre for the panel to count as looked
    /// away from, degrees.
    pub look_away_deg: f32,
    /// How long the gaze must stay that far away before the panel moves, seconds.
    pub look_away_s: f32,
    /// How long each leg of the fade takes, seconds.
    pub fade_s: f32,
}

/// The panel for one frame.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Placed {
    /// The panel's centre in the tracking space.
    pub center: Vec3,
    /// The panel's orientation: upright, facing back toward where the head was placed from.
    pub rotation: Quat,
    /// The fade's opacity, `0` (dark) to `1` (clear).
    pub opacity: f32,
    /// What changed this frame, for the log.
    pub event: Option<Event>,
}

/// A change of the panel's place.
#[derive(Copy, Clone, Debug, PartialEq)]
pub enum Event {
    /// The panel appeared.
    First,
    /// The panel moved in front of the head after a look away, `away_deg` from it when it began to
    /// fade.
    Replaced { away_deg: f32 },
}

/// The room-locked panel's state.
#[derive(Debug, Default)]
pub struct Placement {
    place: Option<Place>,
    /// How long the gaze has been beyond the look-away angle, seconds.
    away_s: f32,
    /// The gaze's angle from the panel's centre at the last update, degrees.
    away_deg: f32,
    fade: FadeSwap,
}

#[derive(Copy, Clone, Debug)]
struct Place {
    center: Vec3,
    rotation: Quat,
}

impl Placement {
    pub const fn new() -> Self {
        Self {
            place: None,
            away_s: 0.0,
            away_deg: 0.0,
            fade: FadeSwap::new(),
        }
    }

    /// Forget the place, so the panel appears afresh the next time it is wanted.
    pub fn reset(&mut self) {
        *self = Self::new();
    }

    /// Whether a place is held.
    pub fn is_placed(&self) -> bool {
        self.place.is_some()
    }

    /// Advance by `dt` seconds with the head at `head`, and return the panel for the frame.
    pub fn update(&mut self, head: Head, dt: f32, layout: &Layout) -> Placed {
        let mut event = None;
        let place = match self.place {
            Some(place) => place,
            None => {
                self.fade = FadeSwap::dark();
                self.away_s = 0.0;
                event = Some(Event::First);
                *self.place.insert(place_in_front(head, layout.distance_m))
            }
        };

        self.away_deg = gaze_away_deg(head, place.center);
        if self.away_deg > layout.replace.look_away_deg {
            self.away_s += dt.max(0.0);
        } else {
            self.away_s = 0.0;
        }
        if self.fade.is_steady() && self.away_s >= layout.replace.look_away_s {
            self.fade.begin();
        }

        let place = if self.fade.advance(dt, layout.replace.fade_s) {
            self.away_s = 0.0;
            event = Some(Event::Replaced {
                away_deg: self.away_deg,
            });
            *self.place.insert(place_in_front(head, layout.distance_m))
        } else {
            place
        };

        Placed {
            center: place.center,
            rotation: place.rotation,
            opacity: self.fade.opacity(),
            event,
        }
    }
}

/// The place level with the head and `distance` in front of its heading, upright and facing it.
fn place_in_front(head: Head, distance: f32) -> Place {
    let rotation = Quat::from_rotation_y(heading(head.orientation));
    Place {
        center: head.position + rotation * Vec3::NEG_Z * distance,
        rotation,
    }
}

/// The angle between the head's gaze and the direction of `target` from it, degrees.
fn gaze_away_deg(head: Head, target: Vec3) -> f32 {
    let gaze = head.orientation * Vec3::NEG_Z;
    let toward = (target - head.position).normalize_or_zero();
    if toward == Vec3::ZERO {
        return 0.0;
    }
    gaze.dot(toward).clamp(-1.0, 1.0).acos().to_degrees()
}

#[cfg(test)]
mod tests {
    use std::f32::consts::FRAC_PI_2;

    use super::*;

    const POLICY: ReplacePolicy = ReplacePolicy {
        look_away_deg: 60.0,
        look_away_s: 2.0,
        fade_s: 0.5,
    };
    const LAYOUT: Layout = Layout {
        distance_m: 6.0,
        replace: POLICY,
    };

    fn head(yaw: f32, pitch: f32) -> Head {
        Head {
            position: Vec3::new(0.2, 1.6, -0.3),
            orientation: Quat::from_rotation_y(yaw) * Quat::from_rotation_x(pitch),
        }
    }

    /// Run `seconds` of frames at a fixed step with the head held, returning the last frame.
    fn hold(placement: &mut Placement, head: Head, seconds: f32) -> Placed {
        let steps = (seconds / 0.01).round() as usize;
        let mut last = placement.update(head, 0.01, &LAYOUT);
        for _ in 1..steps {
            last = placement.update(head, 0.01, &LAYOUT);
        }
        last
    }

    #[test]
    fn the_panel_appears_level_in_front_of_the_heading_and_fades_in() {
        let mut placement = Placement::new();
        let first = placement.update(head(0.0, 0.5), 0.0, &LAYOUT);
        assert_eq!(first.event, Some(Event::First));
        assert_eq!(first.opacity, 0.0);
        let h = head(0.0, 0.5);
        assert!((first.center.y - h.position.y).abs() < 1e-5);
        assert!(((first.center - h.position).length() - 6.0).abs() < 1e-4);
        // Level: the pitch of the gaze does not tilt the panel, which faces the head.
        assert!(((first.rotation * Vec3::Y) - Vec3::Y).length() < 1e-5);
        let settled = hold(&mut placement, h, 1.0);
        assert_eq!(settled.opacity, 1.0);
        assert_eq!(settled.event, None);
    }

    #[test]
    fn the_panel_is_placed_along_the_heading() {
        let mut placement = Placement::new();
        let h = head(FRAC_PI_2, 0.0);
        let placed = placement.update(h, 0.0, &LAYOUT);
        let toward = (placed.center - h.position).normalize();
        assert!((toward - (h.orientation * Vec3::NEG_Z)).length() < 1e-4);
    }

    #[test]
    fn the_panel_holds_still_while_the_head_turns_within_the_angle() {
        let mut placement = Placement::new();
        let first = hold(&mut placement, head(0.0, 0.0), 1.0);
        let turned = hold(&mut placement, head(40f32.to_radians(), 0.0), 5.0);
        assert_eq!(turned.center, first.center);
        assert_eq!(turned.event, None);
        assert_eq!(turned.opacity, 1.0);
    }

    #[test]
    fn a_long_look_away_moves_the_panel_behind_a_fade() {
        let mut placement = Placement::new();
        let first = hold(&mut placement, head(0.0, 0.0), 1.0);
        let away = head(120f32.to_radians(), 0.0);
        // Within the look-away time the panel stays.
        let early = hold(&mut placement, away, 1.9);
        assert_eq!(early.center, first.center);
        assert_eq!(early.opacity, 1.0);
        // Then it fades out, moves while dark, and fades back in.
        let mut replaced = None;
        let mut darkest = 1.0f32;
        for _ in 0..200 {
            let placed = placement.update(away, 0.01, &LAYOUT);
            darkest = darkest.min(placed.opacity);
            if let Some(Event::Replaced { away_deg }) = placed.event {
                assert!(away_deg > 100.0);
                assert_eq!(placed.opacity, 0.0, "the move is made while dark");
                replaced = Some(placed);
            }
        }
        let replaced = replaced.expect("the panel moved");
        assert_eq!(darkest, 0.0);
        assert!((replaced.center - first.center).length() > 1.0);
        let toward = (replaced.center - away.position).normalize();
        assert!((toward - (away.orientation * Vec3::NEG_Z)).length() < 1e-4);
        assert_eq!(placement.update(away, 0.01, &LAYOUT).opacity, 1.0);
    }

    #[test]
    fn looking_back_before_the_time_is_up_keeps_the_panel() {
        let mut placement = Placement::new();
        let first = hold(&mut placement, head(0.0, 0.0), 1.0);
        for _ in 0..5 {
            hold(&mut placement, head(150f32.to_radians(), 0.0), 1.5);
            hold(&mut placement, head(0.0, 0.0), 0.5);
        }
        let last = placement.update(head(0.0, 0.0), 0.01, &LAYOUT);
        assert_eq!(last.center, first.center);
        assert_eq!(last.opacity, 1.0);
    }

    #[test]
    fn a_reset_places_the_panel_afresh() {
        let mut placement = Placement::new();
        hold(&mut placement, head(0.0, 0.0), 1.0);
        placement.reset();
        assert!(!placement.is_placed());
        let again = placement.update(head(1.0, 0.0), 0.0, &LAYOUT);
        assert_eq!(again.event, Some(Event::First));
        assert_eq!(again.opacity, 0.0);
    }
}
