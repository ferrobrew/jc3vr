//! A watch on the view's frame rolling beyond the player's own head.
//!
//! Where the view hangs from Rico's animated head, its frame is the root's, roll included: the
//! wingsuit's bank, a vehicle's lean. The tracked head's own roll comes on top, so the frame's roll
//! is how far the view rolls beyond the headset. [`RollWatch`] marks a spell of that roll past a
//! limit, once at its start and once at its end with the largest roll, rather than on every tick,
//! and [`note`] logs it.

use std::{sync::LazyLock, time::Instant};

use glam::{Quat, Vec3};
use parking_lot::Mutex;

use crate::tuning::VIEW;

/// Log a spell of the view's frame `frame` (the view less the head's own turn) rolled past the
/// view tuning's `follow.roll_log_deg`, at its start and at its end, with `context` naming what the
/// view's follow was doing.
pub(crate) fn note(frame: Quat, context: impl FnOnce() -> String) {
    let tuning = &VIEW.get().follow;
    let now = EPOCH.elapsed().as_secs_f64();
    let Some(spell) = WATCH.lock().sample(
        now,
        frame_roll(frame),
        tuning.roll_log_deg.to_radians(),
        tuning.roll_log_release_deg.to_radians(),
    ) else {
        return;
    };
    match spell {
        RollSpell::Began { roll } => tracing::info!(
            target: "headpose",
            roll_deg = roll.to_degrees(),
            context = context(),
            "headpose: the view rolls beyond the headset"
        ),
        RollSpell::Ended { seconds, peak } => tracing::info!(
            target: "headpose",
            seconds,
            peak_roll_deg = peak.to_degrees(),
            context = context(),
            "headpose: the view's roll beyond the headset ends"
        ),
    }
}

static WATCH: Mutex<RollWatch> = Mutex::new(RollWatch::new());
static EPOCH: LazyLock<Instant> = LazyLock::new(Instant::now);

/// A spell of the view's frame rolled past a limit.
#[derive(Debug, Copy, Clone, PartialEq, Default)]
pub(crate) struct RollWatch {
    /// The spell under way: when it began, seconds, and its largest roll so far, radians.
    spell: Option<(f64, f32)>,
}

/// What a sample of the frame's roll began or ended.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(crate) enum RollSpell {
    /// The roll passed the limit, radians.
    Began { roll: f32 },
    /// The roll came back within the release after `seconds`, its largest `peak`, radians.
    Ended { seconds: f64, peak: f32 },
}

impl RollWatch {
    pub const fn new() -> Self {
        Self { spell: None }
    }

    /// Fold in the frame's roll `roll`, radians, at `now` seconds: a spell begins when its size
    /// passes `limit` and ends when it comes back within `release`.
    pub fn sample(&mut self, now: f64, roll: f32, limit: f32, release: f32) -> Option<RollSpell> {
        if !roll.is_finite() || !now.is_finite() {
            return None;
        }
        match self.spell.as_mut() {
            None if roll.abs() > limit => {
                self.spell = Some((now, roll));
                Some(RollSpell::Began { roll })
            }
            None => None,
            Some((since, peak)) => {
                if roll.abs() > peak.abs() {
                    *peak = roll;
                }
                if roll.abs() >= release {
                    return None;
                }
                let ended = RollSpell::Ended {
                    seconds: now - *since,
                    peak: *peak,
                };
                self.spell = None;
                Some(ended)
            }
        }
    }
}

/// The roll of the frame `frame`: how far its right axis tips from the horizontal, radians,
/// positive as the right side rises.
pub(crate) fn frame_roll(frame: Quat) -> f32 {
    let roll = (frame * Vec3::X).y.clamp(-1.0, 1.0).asin();
    if roll.is_finite() { roll } else { 0.0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f64 = 1.0 / 75.0;

    #[test]
    fn a_bank_past_the_limit_is_a_spell_with_its_peak() {
        let (limit, release) = (30f32.to_radians(), 20f32.to_radians());
        let mut watch = RollWatch::new();
        let mut events = vec![];
        for (tick, degrees) in [10.0f32, 35.0, 50.0, 90.0, 40.0, 25.0, 15.0, 5.0]
            .iter()
            .enumerate()
        {
            if let Some(event) =
                watch.sample(tick as f64 * DT, degrees.to_radians(), limit, release)
            {
                events.push(event);
            }
        }
        assert_eq!(events.len(), 2, "{events:?}");
        assert!(
            matches!(events[0], RollSpell::Began { roll } if (roll.to_degrees() - 35.0).abs() < 1e-3)
        );
        match events[1] {
            RollSpell::Ended { seconds, peak } => {
                assert!((peak.to_degrees() - 90.0).abs() < 1e-3);
                assert!((seconds - 5.0 * DT).abs() < 1e-9);
            }
            RollSpell::Began { .. } => panic!("{events:?}"),
        }
    }

    #[test]
    fn a_roll_between_the_release_and_the_limit_does_not_begin_or_end_a_spell() {
        let (limit, release) = (30f32.to_radians(), 20f32.to_radians());
        let mut watch = RollWatch::new();
        assert_eq!(watch.sample(0.0, 25f32.to_radians(), limit, release), None);
        assert!(
            watch
                .sample(DT, -31f32.to_radians(), limit, release)
                .is_some()
        );
        assert_eq!(
            watch.sample(2.0 * DT, -25f32.to_radians(), limit, release),
            None
        );
    }

    #[test]
    fn the_roll_is_the_right_axis_tip_and_a_pitch_has_none() {
        assert!((frame_roll(Quat::from_rotation_z(0.4)) - 0.4).abs() < 1e-5);
        assert!(frame_roll(Quat::from_rotation_y(1.0) * Quat::from_rotation_x(0.9)).abs() < 1e-5);
    }
}
