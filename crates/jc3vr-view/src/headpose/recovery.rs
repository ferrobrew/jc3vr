//! The body's turn after a thrown body's hold ends off foot. Pure.
//!
//! Through a ragdoll the view holds its heading ([`crate::headpose::follow`]), and the body's own
//! heading goes wherever the tumble left it. When the hold ends off foot, as when a ragdoll recovers
//! into the wingsuit, the game turns the body to its flight's heading over a fraction of a second,
//! by up to half a turn, and a view riding the body would swing with it. [`RecoveryTurn`] says when
//! that turn is over: while it lasts the view keeps stepping toward the body as through a vehicle's
//! entry, holding its heading between hard steps, rather than riding the swing.

use body_rig::math::angle::wrap;

use crate::tuning::FollowTuning;

/// Whether the body is still turning after a hold ended off foot.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(crate) struct RecoveryTurn {
    /// The body's heading when the current still stretch began.
    still_from: f32,
    /// How long the body has stayed within the still turn of that heading, seconds.
    still_s: f32,
    /// How long since the hold ended, seconds.
    elapsed_s: f32,
}

impl RecoveryTurn {
    /// Start watching a body whose heading is `body` as the hold ends.
    pub fn begin(body: f32) -> Self {
        Self {
            still_from: body,
            still_s: 0.0,
            elapsed_s: 0.0,
        }
    }

    /// Fold in one tick of `dt` seconds with the body's heading `body`, and return whether the
    /// body is still turning. The turn is over once the body has stayed within
    /// [`recovery_turn_deg`](FollowTuning::recovery_turn_deg) of one heading for
    /// [`recovery_still_s`](FollowTuning::recovery_still_s), or after
    /// [`recovery_max_s`](FollowTuning::recovery_max_s) whatever it does. The heading is read
    /// over a stretch rather than per tick because the body turns on the simulation's ticks, which
    /// the input ticks outnumber.
    pub fn step(&mut self, body: f32, dt: f32, tuning: &FollowTuning) -> bool {
        let dt = if dt.is_finite() { dt.max(0.0) } else { 0.0 };
        self.elapsed_s += dt;
        if !body.is_finite() {
            return false;
        }
        if wrap(body - self.still_from).abs() > tuning.recovery_turn_deg.to_radians() {
            self.still_from = body;
            self.still_s = 0.0;
        } else {
            self.still_s += dt;
        }
        self.still_s < tuning.recovery_still_s && self.elapsed_s < tuning.recovery_max_s
    }

    /// How long since the hold ended, seconds.
    pub fn elapsed_s(&self) -> f32 {
        self.elapsed_s
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tuning::VIEW;

    const DT: f32 = 1.0 / 75.0;

    fn deg(d: f32) -> f32 {
        d.to_radians()
    }

    #[test]
    fn the_turn_lasts_while_the_body_swings_and_ends_once_it_holds_a_heading() {
        let tuning = VIEW.get().follow;
        let mut turn = RecoveryTurn::begin(deg(-53.0));
        // The wingsuit's recovery turns the body 160 degrees in under half a second, on the
        // simulation's ticks: a jump on every third input tick and nothing between.
        let mut body = deg(-53.0);
        for tick in 0..36 {
            if tick % 3 == 0 {
                body = wrap(body + deg(13.0));
            }
            assert!(turn.step(body, DT, &tuning), "still turning at tick {tick}");
        }
        // Then the suit flies on, steered gently.
        let mut ended = None;
        for tick in 0..75 {
            body = wrap(body + deg(20.0) * DT);
            if !turn.step(body, DT, &tuning) {
                ended = Some(tick);
                break;
            }
        }
        let ended = ended.expect("the turn ends once the body holds a heading");
        assert!(
            ended as f32 * DT <= tuning.recovery_still_s + 2.0 * DT,
            "{ended}"
        );
    }

    #[test]
    fn a_body_that_never_settles_is_let_go_after_the_longest_turn() {
        let tuning = VIEW.get().follow;
        let mut turn = RecoveryTurn::begin(0.0);
        let mut body = 0.0;
        let mut ticks = 0;
        while turn.step(body, DT, &tuning) {
            body = wrap(body + deg(5.0));
            ticks += 1;
            assert!(ticks < 10_000);
        }
        assert!((turn.elapsed_s() - tuning.recovery_max_s).abs() <= 2.0 * DT);
    }

    #[test]
    fn a_lost_heading_ends_the_turn() {
        let tuning = VIEW.get().follow;
        let mut turn = RecoveryTurn::begin(0.0);
        assert!(!turn.step(f32::NAN, DT, &tuning));
    }
}
