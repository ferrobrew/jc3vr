//! The held grenade's pin, pulled by the other hand or by the teeth. Pure.
//!
//! A grenade in one hand with its pin in offers the pin to the other hand as a grip target
//! ([`GrabVolume::GrenadePin`]) at the top of the fuse head, marked always so that the player
//! knows that a squeeze there pulls the pin, while a squeeze anywhere else on the grenade takes it
//! into that hand. The pin ranks over the grenade itself ([`Tier::Handle`]), so a hand within the
//! pin's reach takes the pin however near the grenade's body is. The grenade brought up to the
//! mouth and held there for a moment pulls the pin by the teeth ([`TeethPull`]) when the other hand
//! is occupied, and with the other hand free once the grenade is yanked away from the mouth. A
//! trigger press on the holding hand pulls it as well, whatever the other hand does. The design is
//! in `docs/mod/input/grenades.md`.
//!
//! The mouth is the player's own, below the eyes the view puts the character's at, so the teeth
//! measure the pin on the player's own hand too, where the controller holds it
//! ([`pin_from_mouth`]), not where the hands are placed on the character's arm. That placement
//! carries the hand from the player's shoulder to his, which puts a grenade held at the mouth
//! several centimetres lower and further back, under the chin.
//!
//! [`Tier::Handle`]: jc3vr_body::controllers::grab::Tier::Handle

use glam::Vec3;
use jc3vr_body::controllers::grab::{Candidate, GrabVolume};
use jc3vr_input::frame::{Hand, Pose};

use crate::controllers::weapons::grenade::tuning::{GrenadeTuning, PinTuning};

/// How a pin came out, for the log.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub(crate) enum PinSource {
    /// The holding hand's trigger.
    Trigger,
    /// The other hand's squeeze on the pin.
    OtherHand,
    /// The teeth, with the grenade held at the mouth.
    Teeth,
}

impl PinSource {
    pub(crate) const fn label(self) -> &'static str {
        match self {
            PinSource::Trigger => "the trigger",
            PinSource::OtherHand => "the other hand",
            PinSource::Teeth => "the teeth",
        }
    }
}

/// The pin's grab point in the cockpit frame, for a grenade held in `hand` whose grip is `grip`
/// (cockpit frame) at the VR world scale `world_scale`: the top of the fuse head, where the ring
/// is. `None` for a degenerate scale or pose.
pub(crate) fn pin_point(
    grip: Pose,
    hand: Hand,
    world_scale: f32,
    tuning: &GrenadeTuning,
) -> Option<Vec3> {
    if !world_scale.is_finite() || world_scale <= 0.0 {
        return None;
    }
    let hold = tuning.hold.in_hand(hand);
    // The grenade's model is drawn at the game's size, which the cockpit frame divides by the scale.
    let in_grip = (hold.position + hold.orientation * PIN_IN_MODEL_M) / world_scale;
    let point = grip.position + grip.orientation * in_grip;
    point.is_finite().then_some(point)
}

/// The pin target for the hand other than `holder`, the grenade's pin at `pin` (cockpit frame).
pub(crate) fn candidate(holder: Hand, pin: Vec3, tuning: &PinTuning) -> Candidate {
    Candidate {
        volume: GrabVolume::GrenadePin,
        centre: pin,
        radius: tuning.radius_m,
        hand: Some(holder.other()),
    }
}

/// Where the mouth is for the head `head` (the eye midpoint, cockpit frame): below the eyes and a
/// little in front of them.
pub(crate) fn mouth_point(head: Pose, tuning: &PinTuning) -> Vec3 {
    head.position + head.orientation * tuning.mouth_in_head_m
}

/// Whether a pin `from_mouth` from the mouth ([`pin_from_mouth`]) is at the mouth.
pub(crate) fn at_mouth(from_mouth: Vec3, tuning: &PinTuning) -> bool {
    from_mouth.is_finite() && from_mouth.length() <= tuning.mouth_radius_m
}

/// Where the pin of the grenade held in `hand` is from the mouth of the head `head` (the eye
/// midpoint), cockpit metres, at the VR world scale `world_scale`. The pin is measured on the
/// player's own hand: its grip where the controller holds it, `controller`, before the placement
/// on the character's arm, turned as the hand's placed grip `placed` is, since that placement and
/// the reach limit only move a grip. `None` for a degenerate scale or pose.
pub(crate) fn pin_from_mouth(
    head: Pose,
    placed: Pose,
    controller: Vec3,
    hand: Hand,
    world_scale: f32,
    tuning: &GrenadeTuning,
) -> Option<Vec3> {
    let grip = Pose {
        position: controller,
        orientation: placed.orientation,
    };
    let from_mouth = pin_point(grip, hand, world_scale, tuning)? - mouth_point(head, &tuning.pin);
    from_mouth.is_finite().then_some(from_mouth)
}

/// One approach of a grenade's pin to the mouth, for the log: a pin that comes within
/// [`PinTuning::near_miss_m`] of the mouth and leaves without having reached it is a near miss,
/// reported once with the nearest it came. Nothing the teeth do depends on it.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(crate) struct Approach {
    /// The nearest the pin has come to the mouth since it came within the near-miss reach, metres;
    /// `None` while it is further.
    nearest_m: Option<f32>,
    /// Whether the pin reached the mouth on this approach.
    reached: bool,
}

impl Approach {
    /// No pin near the mouth.
    pub(crate) const NEW: Self = Self {
        nearest_m: None,
        reached: false,
    };

    /// Follow the pin for one tick, `from_mouth` where it is from the mouth (`None` while no
    /// grenade with its pin in is held, or the hand has no pose). Returns the nearest the pin came,
    /// metres, on the tick a near miss ends.
    pub(crate) fn step(&mut self, from_mouth: Option<Vec3>, tuning: &PinTuning) -> Option<f32> {
        match from_mouth.map(Vec3::length).filter(|d| d.is_finite()) {
            Some(distance) if distance <= tuning.near_miss_m => {
                self.nearest_m = Some(self.nearest_m.map_or(distance, |n| n.min(distance)));
                self.reached |= distance <= tuning.mouth_radius_m;
                None
            }
            _ => {
                let nearest = self.nearest_m.take();
                let reached = std::mem::take(&mut self.reached);
                nearest.filter(|_| !reached)
            }
        }
    }
}

/// The teeth pull for one hand's grenade, one visit to the mouth at a time.
///
/// The pin held at the mouth for [`PinTuning::teeth_dwell_s`] has the teeth take it. With the other
/// hand occupied there is nothing else to pull it, so the teeth pull it then. With the other hand
/// free, which could pull the pin itself, the teeth only have it, and the grenade yanked away from
/// the mouth at [`PinTuning::yank_mps`] pulls it. A grenade only passing the face never has the
/// teeth take it, and one that leaves too slowly lets them go.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(crate) struct TeethPull {
    /// How long the pin has been at the mouth on this visit, seconds.
    held_s: f32,
    phase: Phase,
    /// Where the pin was from the mouth on the last tick, for its speed.
    last: Option<Vec3>,
    /// How long the pin has been out of the mouth's reach since the teeth had it, seconds.
    away_s: f32,
    /// The fastest the pin has moved away from the mouth since the teeth had it, metres per second.
    peak_mps: f32,
    /// The nearest the pin has come to the mouth on this visit, metres.
    closest_m: f32,
}

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
enum Phase {
    /// The dwell is not met.
    Waiting,
    /// The teeth have the pin, and a yank pulls it.
    Armed,
    /// The visit already pulled the pin.
    Spent,
}

/// One tick of [`TeethPull::step`].
#[derive(Debug, Copy, Clone, PartialEq)]
pub(crate) struct TeethTick {
    /// Whether the hand holds a grenade whose pin is in.
    pub pin_in: bool,
    /// Whether the pin is at the mouth ([`at_mouth`]).
    pub(crate) at_mouth: bool,
    /// Where the pin is from the mouth, cockpit metres, which moves with the head.
    pub(crate) from_mouth: Vec3,
    /// Whether the other hand is occupied: it holds something, its grip is closed on something, or
    /// it is not tracked.
    pub(crate) other_occupied: bool,
    /// The tick's length, seconds.
    pub dt: f32,
}

/// What a tick of the teeth found.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(crate) enum Teeth {
    Idle,
    /// The dwell was met with the other hand free: the teeth have the pin, and a yank pulls it.
    Armed,
    /// The teeth pulled the pin.
    Pulled(Visit, Pulled),
    /// The grenade left the mouth, with the teeth having its pin, without the yank that pulls it.
    Declined(Visit),
    /// The grenade left the mouth before the dwell was met.
    Passed(Visit),
}

/// How the teeth pulled the pin.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub(crate) enum Pulled {
    /// The dwell, with the other hand occupied.
    Dwell,
    /// The yank away from the mouth.
    Yank,
}

impl Pulled {
    pub(crate) const fn label(self) -> &'static str {
        match self {
            Pulled::Dwell => "the dwell at the mouth",
            Pulled::Yank => "the yank away from the mouth",
        }
    }
}

/// One visit to the mouth, for the log.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(crate) struct Visit {
    /// How long the pin was at the mouth, seconds.
    pub held_s: f32,
    /// The fastest the pin moved away from the mouth once the teeth had it, metres per second.
    pub peak_mps: f32,
    /// The nearest the pin came to the mouth on the visit, metres.
    pub closest_m: f32,
}

impl TeethPull {
    /// Nothing at the mouth yet.
    pub(crate) const NEW: Self = Self {
        held_s: 0.0,
        phase: Phase::Waiting,
        last: None,
        away_s: 0.0,
        peak_mps: 0.0,
        closest_m: f32::INFINITY,
    };

    /// Advance one tick.
    pub(crate) fn step(&mut self, tick: TeethTick, tuning: &PinTuning) -> Teeth {
        let dt = if tick.dt.is_finite() && tick.dt > 0.0 {
            tick.dt
        } else {
            0.0
        };
        let speed = match self.last {
            Some(last) if dt > 0.0 && tick.from_mouth.is_finite() => {
                (tick.from_mouth.length() - last.length()) / dt
            }
            _ => 0.0,
        };
        let last = Some(tick.from_mouth).filter(|p| p.is_finite());
        if !tick.pin_in {
            *self = TeethPull::NEW;
            return Teeth::Idle;
        }
        let outcome = if tick.at_mouth {
            if let Some(last) = last {
                self.closest_m = self.closest_m.min(last.length());
            }
            self.at_mouth(tick.other_occupied, dt, speed, tuning)
        } else {
            self.away(dt, speed, tuning)
        };
        self.last = last;
        outcome
    }

    fn at_mouth(&mut self, other_occupied: bool, dt: f32, speed: f32, tuning: &PinTuning) -> Teeth {
        self.away_s = 0.0;
        self.held_s += dt;
        match self.phase {
            Phase::Waiting if self.held_s >= tuning.teeth_dwell_s => {
                self.peak_mps = 0.0;
                if other_occupied {
                    self.phase = Phase::Spent;
                    Teeth::Pulled(self.visit(), Pulled::Dwell)
                } else {
                    self.phase = Phase::Armed;
                    Teeth::Armed
                }
            }
            Phase::Armed => self.armed(speed, tuning),
            Phase::Waiting | Phase::Spent => Teeth::Idle,
        }
    }

    fn away(&mut self, dt: f32, speed: f32, tuning: &PinTuning) -> Teeth {
        match self.phase {
            Phase::Armed => {
                self.away_s += dt;
                if self.away_s >= tuning.yank_window_s {
                    let visit = self.visit();
                    *self = TeethPull::NEW;
                    return Teeth::Declined(visit);
                }
                self.armed(speed, tuning)
            }
            Phase::Waiting if self.held_s > 0.0 => {
                let visit = self.visit();
                *self = TeethPull::NEW;
                Teeth::Passed(visit)
            }
            Phase::Waiting | Phase::Spent => {
                *self = TeethPull::NEW;
                Teeth::Idle
            }
        }
    }

    /// A tick with the teeth holding the pin: a yank pulls it.
    fn armed(&mut self, speed: f32, tuning: &PinTuning) -> Teeth {
        self.peak_mps = self.peak_mps.max(speed);
        if speed >= tuning.yank_mps {
            self.phase = Phase::Spent;
            return Teeth::Pulled(self.visit(), Pulled::Yank);
        }
        Teeth::Idle
    }

    fn visit(&self) -> Visit {
        Visit {
            held_s: self.held_s,
            peak_mps: self.peak_mps,
            closest_m: self.closest_m,
        }
    }
}

/// The pin in the grenade model's frame, metres: on the model's +Y axis, at the top of the fuse
/// head (see [`GrenadeTuning::hold`] for the model's axes).
const PIN_IN_MODEL_M: Vec3 = Vec3::new(0.0, 0.065, 0.0);

#[cfg(test)]
mod tests {
    use glam::Quat;

    use super::*;
    use crate::{
        controllers::weapons::{grenade::tuning::GRENADE, hold::tuning::HOLD},
        test_support::grab_volume,
    };

    fn config() -> &'static PinTuning {
        &GRENADE.get().pin
    }

    fn upright() -> Pose {
        Pose {
            position: Vec3::new(0.2, -0.4, -0.3),
            orientation: Quat::IDENTITY,
        }
    }

    #[test]
    fn the_pin_sits_above_the_fist() {
        for hand in Hand::BOTH {
            let grip = upright();
            let pin = pin_point(grip, hand, 1.0, GRENADE.get()).unwrap();
            // Up the finger tube, the grip's -Z, out of the top of the fist.
            let up = (pin - grip.position).dot(Vec3::NEG_Z);
            assert!(up > 0.05, "{hand:?}: {up}");
            // Within the grenade's own reach, so the pin is on the grenade the hand holds.
            assert!(pin.distance(grip.position) < HOLD.get().hold.handle_radius_m);
        }
    }

    #[test]
    fn the_pin_shrinks_with_the_world_scale() {
        let grip = upright();
        let at_one = pin_point(grip, Hand::Right, 1.0, GRENADE.get()).unwrap();
        let at_two = pin_point(grip, Hand::Right, 2.0, GRENADE.get()).unwrap();
        let offset_one = at_one - grip.position;
        let offset_two = at_two - grip.position;
        assert!((offset_one * 0.5).abs_diff_eq(offset_two, 1e-6));
    }

    #[test]
    fn a_degenerate_scale_places_no_pin() {
        for scale in [0.0, -1.0, f32::NAN, f32::INFINITY] {
            assert_eq!(pin_point(upright(), Hand::Left, scale, GRENADE.get()), None);
        }
    }

    #[test]
    fn the_pin_outranks_the_grenade_it_is_on() {
        let holder = Hand::Right;
        let taker = holder.other();
        let grip = upright();
        let pin = pin_point(grip, holder, 1.0, GRENADE.get()).unwrap();
        let candidates = [
            Candidate {
                volume: GrabVolume::Handle,
                centre: grip.position,
                radius: HOLD.get().hold.handle_radius_m,
                hand: Some(taker),
            },
            candidate(holder, pin, config()),
        ];
        // At the pin, and even nearer the grenade's grip than the pin, within the pin's reach.
        let toward_grip = pin + (grip.position - pin).normalize() * (config().radius_m * 0.9);
        assert!(toward_grip.distance(grip.position) < toward_grip.distance(pin));
        for point in [pin, toward_grip] {
            assert_eq!(
                grab_volume(point, taker, &candidates),
                Some(GrabVolume::GrenadePin)
            );
        }
        // Beside the grenade's body, past the pin's reach: the grenade changes hands.
        let beside = grip.position + Vec3::X * 0.06;
        assert!(beside.distance(pin) > config().radius_m);
        assert_eq!(
            grab_volume(beside, taker, &candidates),
            Some(GrabVolume::Handle)
        );
        // The holding hand never takes its own grenade's pin.
        assert_eq!(grab_volume(pin, holder, &candidates), None);
    }

    #[test]
    fn the_mouth_is_below_and_in_front_of_the_eyes() {
        let head = Pose {
            position: Vec3::new(0.0, 1.7, 0.0),
            orientation: Quat::from_rotation_y(std::f32::consts::FRAC_PI_2),
        };
        let mouth = mouth_point(head, config());
        assert!(mouth.y < head.position.y);
        // Turned to the left, forward is -X.
        assert!(mouth.x < head.position.x);
        assert!(at_mouth(Vec3::ZERO, config()));
        assert!(!at_mouth(Vec3::Y * 0.2, config()));
        assert!(!at_mouth(Vec3::NAN, config()));
    }

    /// A tick with the pin `from_mouth` metres out from the mouth along +Y.
    fn tick(at_mouth: bool, other_occupied: bool, dt: f32, from_mouth: f32) -> TeethTick {
        TeethTick {
            pin_in: true,
            at_mouth,
            from_mouth: Vec3::Y * from_mouth,
            other_occupied,
            dt,
        }
    }

    /// Hold the pin at the mouth for `s` seconds in ticks of 10 ms, returning what the last said.
    fn dwell(teeth: &mut TeethPull, other_occupied: bool, s: f32) -> Teeth {
        let mut last = Teeth::Idle;
        for _ in 0..(s / 0.01).round() as usize {
            let found = teeth.step(tick(true, other_occupied, 0.01, 0.02), config());
            if found != Teeth::Idle {
                last = found;
            }
        }
        last
    }

    /// Move the pin out from the mouth at `mps` for `ticks` ticks of 10 ms from `from`, returning
    /// the first thing the teeth reported.
    fn pull_away(teeth: &mut TeethPull, from: f32, mps: f32, ticks: usize) -> Teeth {
        for n in 1..=ticks {
            let at = from + mps * 0.01 * n as f32;
            let at_mouth = at <= config().mouth_radius_m;
            let found = teeth.step(tick(at_mouth, false, 0.01, at), config());
            if found != Teeth::Idle {
                return found;
            }
        }
        Teeth::Idle
    }

    #[test]
    fn the_teeth_pull_after_a_moment_at_the_mouth_while_the_other_hand_is_occupied() {
        let mut teeth = TeethPull::NEW;
        assert_eq!(
            dwell(&mut teeth, true, config().teeth_dwell_s * 0.5),
            Teeth::Idle
        );
        assert!(matches!(
            dwell(&mut teeth, true, config().teeth_dwell_s * 0.6),
            Teeth::Pulled(_, Pulled::Dwell)
        ));
        // Left there, the pin is not pulled again.
        assert_eq!(dwell(&mut teeth, true, 1.0), Teeth::Idle);
        // Away and back, it can be.
        assert!(matches!(
            teeth.step(tick(false, true, 0.1, 0.3), config()),
            Teeth::Idle
        ));
        assert!(matches!(
            dwell(&mut teeth, true, config().teeth_dwell_s * 1.1),
            Teeth::Pulled(_, Pulled::Dwell)
        ));
    }

    #[test]
    fn a_grenade_passing_the_face_pulls_nothing_and_reports_its_time_there() {
        let mut teeth = TeethPull::NEW;
        assert_eq!(
            dwell(&mut teeth, true, config().teeth_dwell_s * 0.6),
            Teeth::Idle
        );
        let Teeth::Passed(visit) = teeth.step(tick(false, true, 0.01, 0.2), config()) else {
            panic!("the visit was not reported");
        };
        assert!((visit.held_s - config().teeth_dwell_s * 0.6).abs() < 0.02);
        assert!((visit.closest_m - 0.02).abs() < 1e-6, "{}", visit.closest_m);
        assert_eq!(
            dwell(&mut teeth, true, config().teeth_dwell_s * 0.6),
            Teeth::Idle
        );
        // Away without ever being at the mouth, nothing is reported.
        let mut teeth = TeethPull::NEW;
        assert_eq!(
            teeth.step(tick(false, true, 0.01, 0.3), config()),
            Teeth::Idle
        );
    }

    #[test]
    fn with_the_other_hand_free_the_dwell_arms_the_teeth_and_a_yank_pulls() {
        let mut teeth = TeethPull::NEW;
        assert_eq!(
            dwell(&mut teeth, false, config().teeth_dwell_s * 0.5),
            Teeth::Idle
        );
        assert_eq!(
            teeth.step(
                tick(true, false, config().teeth_dwell_s * 0.6, 0.02),
                config()
            ),
            Teeth::Armed
        );
        // Held there, the teeth keep the pin without pulling it, however long.
        assert_eq!(dwell(&mut teeth, false, 2.0), Teeth::Idle);
        // The reviewer's yank, 4.8 m/s from the mouth.
        let Teeth::Pulled(visit, Pulled::Yank) = pull_away(&mut teeth, 0.02, 4.8, 10) else {
            panic!("the yank did not pull");
        };
        assert!(visit.peak_mps >= config().yank_mps);
        assert!(visit.held_s > config().teeth_dwell_s);
    }

    #[test]
    fn the_yank_before_the_dwell_pulls_nothing() {
        let mut teeth = TeethPull::NEW;
        assert_eq!(
            dwell(&mut teeth, false, config().teeth_dwell_s * 0.5),
            Teeth::Idle
        );
        let found = pull_away(&mut teeth, 0.02, 4.8, 10);
        assert!(matches!(found, Teeth::Passed(_)), "{found:?}");
    }

    /// Drift the pin out of the mouth's reach slowly, from the dwell's 2 cm to 12 cm, which is
    /// beyond the mouth radius, and return the distance it ended at.
    fn drift_out(teeth: &mut TeethPull) -> f32 {
        let slow = config().yank_mps * 0.2;
        let ticks = ((0.12 - 0.02) / (slow * 0.01)).round() as usize;
        assert_eq!(pull_away(teeth, 0.02, slow, ticks), Teeth::Idle);
        assert!(0.12 > config().mouth_radius_m);
        0.12
    }

    #[test]
    fn a_yank_that_starts_beyond_the_mouth_within_the_window_still_pulls() {
        let mut teeth = TeethPull::NEW;
        dwell(&mut teeth, false, config().teeth_dwell_s * 1.2);
        let out = drift_out(&mut teeth);
        let found = pull_away(&mut teeth, out, config().yank_mps * 2.0, 3);
        assert!(matches!(found, Teeth::Pulled(_, Pulled::Yank)), "{found:?}");
    }

    #[test]
    fn a_slow_departure_lets_the_teeth_go_and_reports_how_slow() {
        let mut teeth = TeethPull::NEW;
        dwell(&mut teeth, false, config().teeth_dwell_s * 1.2);
        let slow = config().yank_mps * 0.3;
        let ticks = (config().yank_window_s / 0.01).ceil() as usize + 20;
        let found = pull_away(&mut teeth, 0.02, slow, ticks);
        let Teeth::Declined(visit) = found else {
            panic!("the slow departure was not declined: {found:?}");
        };
        assert!(visit.peak_mps < config().yank_mps);
        assert!(visit.peak_mps > 0.0);
        // The next visit starts afresh.
        assert_eq!(
            dwell(&mut teeth, true, config().teeth_dwell_s * 0.5),
            Teeth::Idle
        );
    }

    #[test]
    fn a_yank_after_the_window_is_too_late() {
        let mut teeth = TeethPull::NEW;
        dwell(&mut teeth, false, config().teeth_dwell_s * 1.2);
        let out = drift_out(&mut teeth);
        let mut found = Teeth::Idle;
        let waiting = (config().yank_window_s / 0.01).ceil() as usize + 1;
        for _ in 0..waiting {
            let tick = teeth.step(tick(false, false, 0.01, out), config());
            if tick != Teeth::Idle {
                found = tick;
            }
        }
        assert!(matches!(found, Teeth::Declined(_)), "{found:?}");
        assert_eq!(
            pull_away(&mut teeth, out, config().yank_mps * 3.0, 5),
            Teeth::Idle
        );
    }

    #[test]
    fn a_fast_sample_that_crosses_the_window_does_not_pull() {
        let mut teeth = TeethPull::NEW;
        dwell(&mut teeth, false, config().teeth_dwell_s * 1.2);
        let out = drift_out(&mut teeth);
        // One fast tick long enough to take the departure past the window on its own.
        let dt = config().yank_window_s;
        let fast = out + config().yank_mps * dt * 2.0;
        let found = teeth.step(tick(false, false, dt, fast), config());
        let Teeth::Declined(visit) = found else {
            panic!("the fast tick past the window was not declined: {found:?}");
        };
        assert!(visit.peak_mps < config().yank_mps);
    }

    /// The cockpit grip that puts `hand`'s grenade pin at `at`, turned `orientation`.
    fn grip_with_pin_at(at: Vec3, orientation: Quat, hand: Hand) -> Vec3 {
        let unplaced = Pose {
            position: Vec3::ZERO,
            orientation,
        };
        at - pin_point(unplaced, hand, 1.0, GRENADE.get()).unwrap()
    }

    #[test]
    fn the_teeth_measure_the_players_own_hand_not_its_place_on_the_characters_arm() {
        let head = Pose {
            position: Vec3::new(-1.1, 0.2, -0.1),
            orientation: Quat::from_rotation_y(-0.7) * Quat::from_rotation_x(-0.2),
        };
        let mouth = mouth_point(head, config());
        for hand in Hand::BOTH {
            let orientation = Quat::from_rotation_x(0.6) * Quat::from_rotation_z(0.3);
            let controller = grip_with_pin_at(mouth + Vec3::X * 0.03, orientation, hand);
            // The 18 December take: the hand placed on Rico's arm sat 6 to 8 cm lower and 5 to 7
            // cm further back than the controller while the grenade was at the mouth.
            let placed = Pose {
                position: controller + Vec3::new(0.0, -0.075, 0.065),
                orientation,
            };
            let from_mouth =
                pin_from_mouth(head, placed, controller, hand, 1.0, GRENADE.get()).unwrap();
            assert!(
                (from_mouth.length() - 0.03).abs() < 1e-5,
                "{hand:?}: {from_mouth}"
            );
            assert!(at_mouth(from_mouth, config()));
            // The placed grip alone never brings the pin to the mouth.
            let placed_pin = pin_point(placed, hand, 1.0, GRENADE.get()).unwrap();
            assert!(!at_mouth(placed_pin - mouth, config()), "{hand:?}");
        }
        assert_eq!(
            pin_from_mouth(head, upright(), Vec3::NAN, Hand::Left, 1.0, GRENADE.get()),
            None
        );
        assert_eq!(
            pin_from_mouth(head, upright(), Vec3::ZERO, Hand::Left, 0.0, GRENADE.get()),
            None
        );
    }

    #[test]
    fn a_pin_that_passes_near_the_mouth_without_reaching_it_is_a_near_miss_once() {
        let near = config().near_miss_m;
        let radius = config().mouth_radius_m;
        assert!(near > radius);
        let between = (near + radius) / 2.0;
        let mut approach = Approach::NEW;
        assert_eq!(approach.step(Some(Vec3::Y * (near * 2.0)), config()), None);
        assert_eq!(approach.step(Some(Vec3::Y * between), config()), None);
        assert_eq!(
            approach.step(Some(Vec3::Y * (radius * 1.05)), config()),
            None
        );
        assert_eq!(approach.step(Some(Vec3::Y * between), config()), None);
        let nearest = approach
            .step(Some(Vec3::Y * (near * 2.0)), config())
            .expect("the near miss is reported as the pin leaves");
        assert!((nearest - radius * 1.05).abs() < 1e-6);
        assert_eq!(approach.step(Some(Vec3::Y * (near * 2.0)), config()), None);
        // An approach that reaches the mouth is a visit, not a miss.
        assert_eq!(approach.step(Some(Vec3::Y * between), config()), None);
        assert_eq!(
            approach.step(Some(Vec3::Y * (radius * 0.5)), config()),
            None
        );
        assert_eq!(approach.step(Some(Vec3::Y * (near * 2.0)), config()), None);
        // A pin that stops being read, out or untracked, ends the approach.
        assert_eq!(approach.step(Some(Vec3::Y * between), config()), None);
        assert!(approach.step(None, config()).is_some());
        assert_eq!(approach.step(Some(Vec3::NAN), config()), None);
    }

    #[test]
    fn the_teeth_take_no_pin_that_is_out_or_a_tick_without_time() {
        let mut teeth = TeethPull::NEW;
        let out = TeethTick {
            pin_in: false,
            ..tick(true, true, 1.0, 0.02)
        };
        assert_eq!(teeth.step(out, config()), Teeth::Idle);
        for dt in [f32::NAN, -1.0, 0.0] {
            assert_eq!(
                teeth.step(tick(true, true, dt, 0.02), config()),
                Teeth::Idle
            );
        }
    }
}
