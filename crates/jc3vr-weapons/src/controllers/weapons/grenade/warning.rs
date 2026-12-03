//! The fuse warning: the ring on the hand holding the live grenade nearest to running out, and the
//! pulses that quicken as its fuse burns.

use jc3vr_input::frame::Hand;
use jc3vr_view::controllers::overlay::primitive::{
    Anchor, DepthMode, Facing, HandPose, Primitive, Shape, SpriteSize,
};

use crate::controllers::weapons::grenade::{Fuse, State, hold_local, tuning::GRENADE};

pub(super) fn warning(
    state: &mut State,
    caught: Option<(Hand, Fuse)>,
    dt: f32,
) -> Option<(Vec<Primitive>, Option<Hand>)> {
    let tuning = GRENADE.get();
    let warning = &tuning.warning;
    let Some((hand, fuse)) = caught else {
        state.next_pulse_s = 0.0;
        return None;
    };
    let urgency = fuse_urgency(fuse.remaining_s, fuse.total_s);
    let (calm, urgent) = (warning.calm_rgba, warning.urgent_rgba);
    let primitives = vec![Primitive::Sprite {
        at: Anchor::Hand {
            hand,
            pose: HandPose::Grip,
            offset: hold_local(hand, tuning).position,
        },
        size: SpriteSize::World(warning.ring_size_m + warning.ring_size_growth_m * urgency),
        facing: Facing::Billboard,
        shape: Shape::Ring {
            thickness: warning.ring_thickness + warning.ring_thickness_growth * urgency,
        },
        color: std::array::from_fn(|index| calm[index] + (urgent[index] - calm[index]) * urgency),
        depth: DepthMode::XRay {
            occluded_alpha: warning.occluded_alpha,
        },
    }];
    let mut pulse = None;
    state.next_pulse_s -= dt;
    if state.next_pulse_s <= 0.0 {
        let [slow, fast] = warning.interval_s;
        state.next_pulse_s = slow + (fast - slow) * urgency;
        pulse = Some(hand);
    }
    Some((primitives, pulse))
}

/// The fuse in a hand nearest to running out, of a caught grenade's and the held items' whose pins
/// are out: the one the warning shows.
pub(super) fn most_urgent(fuses: impl Iterator<Item = (Hand, Fuse)>) -> Option<(Hand, Fuse)> {
    fuses
        .filter(|(_, fuse)| fuse.remaining_s.is_finite())
        .min_by(|a, b| a.1.remaining_s.total_cmp(&b.1.remaining_s))
}

/// How near a running fuse is to its end: the share of its `total_s` that has burnt, from zero when
/// it was lit to one when it runs out, so that the warning rises from the pin on whatever the
/// fuse's length.
pub(crate) fn fuse_urgency(remaining_s: f32, total_s: f32) -> f32 {
    if !remaining_s.is_finite() || !total_s.is_finite() || total_s <= 0.0 {
        return 0.0;
    }
    (1.0 - remaining_s / total_s).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_fuse_warning_rises_from_the_pin() {
        assert_eq!(fuse_urgency(8.0, 8.0), 0.0);
        assert!((fuse_urgency(6.0, 8.0) - 0.25).abs() < 1e-6);
        assert!((fuse_urgency(1.0, 8.0) - 0.875).abs() < 1e-6);
        assert_eq!(fuse_urgency(-0.1, 8.0), 1.0);
        assert_eq!(fuse_urgency(9.0, 8.0), 0.0);
    }

    #[test]
    fn a_fuse_without_usable_timings_does_not_warn() {
        assert_eq!(fuse_urgency(f32::NAN, 8.0), 0.0);
        assert_eq!(fuse_urgency(1.0, 0.0), 0.0);
        assert_eq!(fuse_urgency(1.0, f32::NAN), 0.0);
    }

    #[test]
    fn the_warning_shows_the_fuse_nearest_to_running_out() {
        let fuse = |remaining_s| Fuse {
            remaining_s,
            total_s: 4.0,
        };
        assert_eq!(most_urgent(std::iter::empty()), None);
        let fuses = [
            (Hand::Left, fuse(3.0)),
            (Hand::Right, fuse(1.5)),
            (Hand::Left, fuse(f32::NAN)),
        ];
        assert_eq!(
            most_urgent(fuses.into_iter()),
            Some((Hand::Right, fuse(1.5)))
        );
    }
}
