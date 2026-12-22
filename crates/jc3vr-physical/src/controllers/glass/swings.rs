//! The strikers' swings across ticks, pure: where each swing's sweep starts, how fast it struck,
//! and which moves of a palm the glass holds are its swing going in rather than coming back out.
//!
//! The palm's corners lead its centre, so on an angled punch the glass holds the palm
//! ([`glass_stop`](crate::controllers::physical_hands::glass_stop)) before the centre's sweep meets
//! the pane. The hold is a plane, so it does not end the punch: a palm whose centre is still in
//! front of the pane that holds it can strike it, and one whose centre has just crossed is swept
//! from where it was last in front. Only a move that starts behind the pane and is no part of a
//! swing into it is the hand coming back out, and it is reported rather than dropped silently.
//!
//! A swing strikes at the fastest the player's own hand moved along it within
//! [`StrikeTuning::peak_window_s`], since a player's arm slows as it nears the glass it means to
//! punch.

use glam::Vec3;
use jc3vr_input::frame::Hand;

use crate::controllers::{
    glass::{
        strike::{self, STRIKERS, Sample, Striker, StrikerKind},
        tuning::StrikeTuning,
    },
    physical_hands::glass_stop::GlassPane,
};

/// A striker's point on a tick, in the cockpit frame.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(super) struct StrikerPoint {
    pub(super) at: Vec3,
    /// How fast the player's own controller moves the point, world metres per second: `None` when
    /// the runtime reported no velocity, and zero for a pose it only inferred.
    pub(super) own_mps: Option<f32>,
}

/// A swing to sweep for glass.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(super) struct StrikeSwing {
    /// Where the sweep starts, cockpit metres.
    pub(super) from: Vec3,
    /// Where the striker is, cockpit metres.
    pub(super) to: Vec3,
    /// The fastest the drawn striker moved along the swing, world metres per second.
    pub(super) drawn_mps: f32,
    /// The fastest it moved no faster than the player's own controller moved it, world metres per
    /// second ([`strike::strike_speed`]): the speed it strikes with.
    pub(super) strike_mps: f32,
}

/// What a striker's move on a tick is.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(super) enum Move {
    /// A swing fast enough to sweep.
    Swing(StrikeSwing),
    /// A move fast enough to strike that started behind the pane holding the palm: the hand coming
    /// back out, or moving about behind the glass. Reported once per hold.
    BehindPane(StrikeSwing),
}

/// Every striker's swings.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Swings {
    tracks: [Track; STRIKERS],
}

impl Swings {
    pub(super) const fn new() -> Self {
        Self {
            tracks: [const { Track::new() }; STRIKERS],
        }
    }

    pub(super) fn reset(&mut self) {
        *self = Self::new();
    }

    /// Note this tick's striker `points` at `now_s`, with the pane that holds each palm (`panes`, by
    /// hand, cockpit frame), and return what each striker's move is.
    pub(super) fn step(
        &mut self,
        points: [Option<StrikerPoint>; STRIKERS],
        panes: [Option<GlassPane>; 2],
        now_s: f64,
        world_scale: f32,
        tuning: &StrikeTuning,
    ) -> [Option<Move>; STRIKERS] {
        Striker::ALL.map(|striker| {
            let i = striker.index();
            let pane = match striker.kind {
                StrikerKind::Palm => panes[Hand::index(striker.hand)],
                StrikerKind::Weapon => None,
            };
            self.tracks[i].step(points[i], pane, now_s, world_scale, tuning)
        })
    }
}

/// One striker across ticks.
#[derive(Debug, Clone, PartialEq)]
struct Track {
    last: Option<Sample>,
    /// The pane that held the palm at `last`.
    pane: Option<GlassPane>,
    /// The latest sample that was not behind the pane holding the palm.
    front: Option<Sample>,
    /// The swing's recent moves, all one way.
    recent: Vec<Moment>,
    /// Whether this hold's move from behind the pane was reported.
    reported: bool,
}

/// One tick of a swing.
#[derive(Debug, Copy, Clone, PartialEq)]
struct Moment {
    time_s: f64,
    /// The way the striker moved, cockpit frame, a unit vector.
    direction: Vec3,
    drawn_mps: f32,
    strike_mps: f32,
}

impl Track {
    const fn new() -> Self {
        Self {
            last: None,
            pane: None,
            front: None,
            recent: Vec::new(),
            reported: false,
        }
    }

    fn step(
        &mut self,
        point: Option<StrikerPoint>,
        pane: Option<GlassPane>,
        now_s: f64,
        world_scale: f32,
        tuning: &StrikeTuning,
    ) -> Option<Move> {
        let Some(point) = point else {
            *self = Self::new();
            return None;
        };
        let cur = Sample {
            at: point.at,
            time_s: now_s,
        };
        let prev = self.last.replace(cur);
        let held_by = std::mem::replace(&mut self.pane, pane);
        if held_by.is_none() {
            self.reported = false;
        }
        let prev = prev?;
        let in_front = held_by.is_none_or(|pane| pane.in_front(prev.at));
        if in_front {
            self.front = Some(prev);
        }
        let Some(swing) = strike::swing(prev, cur, world_scale, tuning.max_gap_s) else {
            self.recent.clear();
            return None;
        };
        // A tick that brought no new pose neither ends the swing nor adds to it.
        let direction = (swing.to - swing.from).try_normalize()?;
        self.recent.retain(|moment| {
            now_s - moment.time_s <= f64::from(tuning.peak_window_s)
                && moment.direction.dot(direction) > 0.0
        });
        self.recent.push(Moment {
            time_s: now_s,
            direction,
            drawn_mps: swing.speed_mps,
            strike_mps: strike::strike_speed(swing.speed_mps, point.own_mps),
        });
        let peak = |speed: fn(&Moment) -> f32| self.recent.iter().map(speed).fold(0.0, f32::max);
        let drawn_mps = peak(|moment| moment.drawn_mps);
        let strike_mps = peak(|moment| moment.strike_mps);
        strike::hit_damage(drawn_mps, tuning)?;
        let swing = StrikeSwing {
            from: swing.from,
            to: swing.to,
            drawn_mps,
            strike_mps,
        };
        if in_front {
            return Some(Move::Swing(swing));
        }
        // The palm's centre is behind the pane. A swing still going in crossed it a moment ago, too
        // slowly to strike then, so it is swept again from in front of the pane.
        let inward = held_by.is_some_and(|pane| direction.dot(pane.normal) < 0.0);
        let front = self
            .front
            .filter(|front| inward && now_s - front.time_s <= f64::from(tuning.max_gap_s));
        if let Some(front) = front {
            return Some(Move::Swing(StrikeSwing {
                from: front.at,
                ..swing
            }));
        }
        strike::hit_damage(strike_mps, tuning)?;
        (!std::mem::replace(&mut self.reported, true)).then_some(Move::BehindPane(swing))
    }
}

#[cfg(test)]
mod tests {
    use test_case::test_case;

    use super::*;
    use crate::controllers::glass::tuning::GLASS;

    /// The take's display rate.
    const DT: f64 = 1.0 / 75.0;

    /// How far the palm box's leading corners lead its centre on an angled punch, metres.
    const CORNER_LEAD_M: f32 = 0.07;

    /// The controller's speeds, a frame apart, over the 18 December take's punch at a guard at
    /// 747.00: it peaks at 4.79 m/s, 54 ms before the fist met him at 2.15.
    const PUNCH_747: [f32; 15] = [
        1.61, 2.15, 2.50, 2.85, 3.18, 3.60, 3.89, 4.17, 4.53, 4.79, 4.39, 3.70, 2.74, 2.15, 1.72,
    ];
    /// How many of them come before the fist met him.
    const CONTACT_747: usize = 14;

    fn tuning() -> &'static StrikeTuning {
        &GLASS.get().strike
    }

    /// A pane at `z = 0` with the player on its +Z side.
    fn pane() -> GlassPane {
        GlassPane {
            point: Vec3::ZERO,
            normal: Vec3::Z,
        }
    }

    /// Swing the left palm straight at the pane from `start_m` in front of it at `speeds`, held by
    /// the pane once a corner crosses it, and return each move with whether its sweep meets the
    /// pane.
    fn punch(start_m: f32, speeds: &[f32]) -> Vec<(Move, bool)> {
        let mut swings = Swings::new();
        let mut z = start_m;
        let mut moves = Vec::new();
        let mut step = |tick: usize, z: f32, own: f32| {
            let mut points = [None; STRIKERS];
            points[0] = Some(StrikerPoint {
                at: Vec3::new(0.0, 0.0, z),
                own_mps: Some(own),
            });
            let held = (z - CORNER_LEAD_M <= 0.0).then(pane);
            swings.step(points, [held, None], tick as f64 * DT, 1.0, tuning())[0]
        };
        step(0, z, 0.0);
        for (tick, &speed) in speeds.iter().enumerate() {
            z -= speed * DT as f32;
            if let Some(found) = step(tick + 1, z, speed.abs()) {
                let (Move::Swing(swing) | Move::BehindPane(swing)) = found;
                let lead = swing.to.z - tuning().palm_lead_m * (swing.from.z - swing.to.z).signum();
                moves.push((found, (swing.from.z > 0.0) != (lead > 0.0)));
            }
        }
        moves
    }

    /// The first sweep that meets the pane, and the speed it strikes with.
    fn strike(moves: &[(Move, bool)]) -> Option<f32> {
        moves.iter().find_map(|&(found, meets)| match found {
            Move::Swing(swing) if meets => Some(swing.strike_mps),
            _ => None,
        })
    }

    #[test_case(0.10)]
    #[test_case(0.15)]
    #[test_case(0.20)]
    #[test_case(0.25)]
    #[test_case(0.30)]
    #[test_case(0.35)]
    fn a_punch_strikes_the_pane_though_its_corners_meet_the_glass_first(start_m: f32) {
        let struck = strike(&punch(start_m, &[4.5; 12])).expect("the punch strikes");
        assert!((struck - 4.5).abs() < 1e-3, "{struck}");
    }

    #[test]
    fn a_punch_that_slows_before_the_glass_strikes_at_its_peak() {
        // The pane where the guard stood: the centre reaches it on the take's frame of contact.
        let travel: f32 = PUNCH_747[..CONTACT_747].iter().sum::<f32>() * DT as f32;
        let struck = strike(&punch(travel, &PUNCH_747)).expect("the punch strikes");
        assert!(struck > 4.0, "{struck}");
        // Nearer, it meets the glass on the way up to the peak, at the speed it has by then.
        let near = strike(&punch(travel * 0.5, &PUNCH_747)).expect("the punch strikes");
        assert!(near > 3.0, "{near}");
    }

    #[test]
    fn a_punch_that_speeds_up_through_the_glass_still_strikes_it() {
        // The centre crosses at under the slowest strike, and the swing goes on in.
        let slow = tuning().min_speed_mps * 0.9;
        let moves = punch(0.03, &[slow, 4.0, 5.0]);
        let struck = strike(&moves).expect("the punch strikes");
        assert!((struck - 4.0).abs() < 1e-3, "{struck}");
    }

    #[test]
    fn a_hand_pulled_back_out_through_the_glass_strikes_nothing_and_is_reported_once() {
        // Pushed slowly 20 cm past the pane, held there, then snatched back.
        let mut speeds = vec![1.5; 20];
        speeds.extend([0.0; 10]);
        speeds.extend([-5.0; 6]);
        let moves = punch(0.2, &speeds);
        assert_eq!(strike(&moves), None);
        let reported = moves
            .iter()
            .filter(|(found, _)| matches!(found, Move::BehindPane(_)))
            .count();
        assert_eq!(reported, 1);
    }

    #[test]
    fn a_reach_into_the_glass_is_no_swing() {
        assert_eq!(punch(0.2, &[2.0; 20]), Vec::new());
    }

    #[test]
    fn a_drawn_hand_carried_into_the_glass_strikes_with_the_players_own_speed() {
        // The drawn palm jumps 7.5 cm in a tick while the controller creeps, as at the jet's canopy
        // at 300.6.
        let mut swings = Swings::new();
        let mut step = |z: f32, time_s: f64| {
            let mut points = [None; STRIKERS];
            points[0] = Some(StrikerPoint {
                at: Vec3::new(0.0, 0.0, z),
                own_mps: Some(0.3),
            });
            swings.step(points, [None; 2], time_s, 1.0, tuning())[0]
        };
        step(0.05, 0.0);
        let Some(Move::Swing(swing)) = step(-0.025, DT) else {
            panic!("the drawn palm swept");
        };
        assert!(swing.drawn_mps > 5.0, "{}", swing.drawn_mps);
        assert_eq!(swing.strike_mps, 0.3);
    }
}
