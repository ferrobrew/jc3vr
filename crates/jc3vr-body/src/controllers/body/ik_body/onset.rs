//! When motion on foot hands the standing body to the game's walk (`docs/mod/body/ik-body.md`,
//! "Per state"). Pure.
//!
//! The player's stick and the body rig's committed step walk Rico at once. The movement task's own
//! motion with the stick at rest is, from a standing body, mostly the root motion a stop's or a
//! turn's clip carries as it ends, a tenth to a fifth of a metre a second for about a sixth of a
//! second, so there it counts only once it has lasted: without the wait, a stop's tail handed the
//! legs to the walk and back every few ticks, and the standing body never settled.

/// What moves Rico on foot this tick, as the gate reads it.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum Motion {
    /// The player's own move stick.
    Stick,
    /// The body rig's committed step, walking the game's animation after the player's neck.
    RigStep,
    /// The movement task's velocity with the stick at rest: a stop's or a turn's root motion, a
    /// push, or the stick's velocity coasting down.
    Task,
}

impl Motion {
    /// The label the stand-down and the log carry.
    pub fn label(self) -> &'static str {
        match self {
            Motion::Stick => "walking: the stick",
            Motion::RigStep => "walking: the body rig's step",
            Motion::Task => "walking: the movement task",
        }
    }
}

/// How long the movement task has moved Rico without the stick.
#[derive(Debug, Copy, Clone, PartialEq, Default)]
pub(crate) struct WalkOnset {
    moving_s: f32,
}

impl WalkOnset {
    pub(crate) const fn new() -> Self {
        Self { moving_s: 0.0 }
    }

    /// Whether this tick's `motion` (`None` standing still) hands the body to the walk. `standing`
    /// is whether the IK held the standing body or a settle on the last tick, `dt` the tick's
    /// seconds, and `after_s` how long the movement task's motion must last to walk a standing
    /// body.
    pub(crate) fn walks(
        &mut self,
        motion: Option<Motion>,
        standing: bool,
        dt: f32,
        after_s: f32,
    ) -> bool {
        match motion {
            Some(Motion::Task) if standing => {
                if dt.is_finite() {
                    self.moving_s += dt.max(0.0);
                }
                self.moving_s >= after_s
            }
            Some(_) => {
                self.moving_s = 0.0;
                true
            }
            None => {
                self.moving_s = 0.0;
                false
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f32 = 1.0 / 30.0;
    const AFTER_S: f32 = 0.3;

    /// Runs `ticks` ticks of `motion` from a standing body, carrying `standing` forward as the gate
    /// does, and returns the tick the body first walked on.
    fn first_walk(onset: &mut WalkOnset, motion: Option<Motion>, ticks: usize) -> Option<usize> {
        let mut standing = true;
        let mut first = None;
        for tick in 0..ticks {
            let walks = onset.walks(motion, standing, DT, AFTER_S);
            if walks && first.is_none() {
                first = Some(tick);
            }
            standing = !walks;
        }
        first
    }

    #[test]
    fn the_stick_and_the_rigs_step_walk_a_standing_body_at_once() {
        for motion in [Motion::Stick, Motion::RigStep] {
            let mut onset = WalkOnset::default();
            assert_eq!(
                first_walk(&mut onset, Some(motion), 3),
                Some(0),
                "{motion:?}"
            );
        }
    }

    /// The 18 December take's stops: the movement task's tail lasted 0.16 to 0.17 seconds, five
    /// ticks, and handed the legs to the walk on every one.
    #[test]
    fn a_stops_tail_does_not_walk_a_standing_body() {
        let mut onset = WalkOnset::default();
        assert_eq!(first_walk(&mut onset, Some(Motion::Task), 5), None);
        assert!(!onset.walks(None, true, DT, AFTER_S));
        assert_eq!(first_walk(&mut onset, Some(Motion::Task), 5), None);
    }

    #[test]
    fn the_movement_tasks_motion_walks_a_standing_body_once_it_lasts() {
        let mut onset = WalkOnset::default();
        let first = first_walk(&mut onset, Some(Motion::Task), 30).unwrap();
        let waited = (first + 1) as f32 * DT;
        assert!((AFTER_S..AFTER_S + DT * 1.5).contains(&waited), "{waited}");
    }

    #[test]
    fn a_body_already_walking_keeps_walking_on_the_movement_tasks_motion() {
        let mut onset = WalkOnset::default();
        assert!(onset.walks(Some(Motion::Task), false, DT, AFTER_S));
    }

    #[test]
    fn a_walk_then_a_stops_tail_starts_the_wait_again() {
        let mut onset = WalkOnset::default();
        for _ in 0..20 {
            assert!(onset.walks(Some(Motion::Task), false, DT, AFTER_S));
        }
        assert!(onset.walks(Some(Motion::Stick), true, DT, AFTER_S));
        assert_eq!(first_walk(&mut onset, Some(Motion::Task), 5), None);
    }

    #[test]
    fn standing_still_starts_the_wait_again() {
        let mut onset = WalkOnset::default();
        for _ in 0..8 {
            assert!(!onset.walks(Some(Motion::Task), true, DT, AFTER_S));
            assert!(!onset.walks(None, true, DT, AFTER_S));
        }
    }

    #[test]
    fn a_bad_tick_length_adds_nothing() {
        let mut onset = WalkOnset::default();
        for dt in [f32::NAN, f32::INFINITY, -1.0] {
            assert!(!onset.walks(Some(Motion::Task), true, dt, AFTER_S));
        }
    }
}
