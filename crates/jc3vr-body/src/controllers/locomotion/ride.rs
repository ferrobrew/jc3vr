//! The pitch the held view rides with Rico's body where the game's animation moves the body.
//!
//! The held view keeps an upright frame: over the root, or following the animated head through a
//! ragdoll or a wingsuit's opening. Where the animation or the physics pitches the body under it,
//! the level view sees the body come up in front of the eyes, and the eyes, hung from the head by
//! the neck model of an upright head, sit in the neck or the chest of a body that lies back or
//! turns over. There the view rides the body's pitch instead: the upright frame turns about the
//! view's own level right axis by the body's pitch, eased, so the body stays below the eyes and the
//! eyes stay in front of the face. The view's heading stays its own and its roll stays as it is.
//!
//! - [`body_pitch`] measures the animated body's pitch from its spine and its hips' axis
//!   ([`TorsoJoints`]), read at the anchor capture before the procedural torso poses the body.
//! - [`RideGroup`] names the cases that ride and how much ([`ride_group`]). A thrown body that has
//!   come to rest ([`crate::controllers::locomotion::rest`]) gives the view a smaller share.
//! - [`BodyTurn`] turns the body's pitch into the view's, about the view's right axis.
//! - [`PitchRide`] eases the view's pitch toward it.
//!
//! [`crate::controllers::locomotion::view_ride`] puts them together for the anchor.

use std::{f32::consts::PI, sync::LazyLock};

use body_rig::math::{angle::wrap, smooth::damp_heading};
use glam::Vec3;
use jc3vr_core::hash::StateSet;

use crate::controllers::{
    body::procedural::authority::Case,
    locomotion::{tuning::RideTuning, view::is_wingsuit_opening},
};

/// The animated torso's joints the pitch is measured from, model space: the hips, and the roots of
/// the two upper legs.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(crate) struct TorsoJoints {
    pub(crate) hips: Vec3,
    pub(crate) left_leg: Vec3,
    pub(crate) right_leg: Vec3,
}

/// The animated body's pitch and the axis it pitches about.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(crate) struct BodyPitch {
    /// The way the spine runs, from the hips to the neck's base, world space, unit length.
    pub(crate) spine: Vec3,
    /// The spine's pitch in the body's own sagittal plane, radians: zero upright, positive as the
    /// chest turns to face down (prone at a quarter turn) and negative as it turns to face up, a
    /// half turn upside down.
    pub(crate) pitch: f32,
    /// The body's left-to-right axis, world space, unit length.
    pub(crate) right: Vec3,
}

/// The pitch of a body whose spine (the hips to the neck's base) runs along `spine` with its right
/// side along `right`, both world space: the angle the chest's facing, `spine × right`, has turned
/// down from the horizontal, measured against the spine's tilt, so it runs on continuously past the
/// vertical. `None` without a spine or a right side across it.
pub(crate) fn body_pitch(spine: Vec3, right: Vec3) -> Option<BodyPitch> {
    let spine = spine.try_normalize()?;
    let facing = spine.cross(right).try_normalize()?;
    let right = facing.cross(spine).try_normalize()?;
    let pitch = (-facing.y).atan2(spine.y);
    pitch.is_finite().then_some(BodyPitch {
        spine,
        pitch,
        right,
    })
}

/// Who rides the body's pitch, and how much.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum RideGroup {
    /// The physics throws the body about and can turn it over: a ragdoll, its get-up, and a death.
    /// The view rides the whole turn both ways, and the followed head is followed tightly, so the
    /// throw and the tumble are felt. Once the body has come to rest
    /// ([`crate::controllers::locomotion::rest`]), the share eases to the tuning's lying share.
    Tumble,
    /// The boost wingsuit's recovery from a fall, a clip that throws the body over out of the
    /// tumble: ridden as the tumble is at its start, after which the view settles onto the flight
    /// ([`crate::controllers::locomotion::suit_recovery`]).
    Recovery,
    /// A clip leans the body back from under the view: a grapple reel's fall, and the wingsuit's and
    /// the canopy's openings. The view rides the lean back, which brings the legs and the chest up
    /// in front of a level view; a lean forward moves the body behind the eyes, and its share is
    /// the tuning's.
    Lean,
}

impl RideGroup {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Tumble => "tumble",
            Self::Recovery => "suit recovery",
            Self::Lean => "lean",
        }
    }

    /// Whether the body is thrown about, so the view follows its head tightly.
    pub(crate) const fn thrown(self) -> bool {
        matches!(self, Self::Tumble | Self::Recovery)
    }

    /// The body's turn about the view's level right axis `view_right`, radians, positive turning
    /// the view down: how far a body turned as `body` is leans down along the view.
    ///
    /// A clip turns the body about its own right axis, so there it is the twist of the body's pitch
    /// about the view's: a body facing the view's way gives its pitch, a body turned across the
    /// view gives none, since its pitch would be a roll of the view, and a body facing the other way
    /// gives the opposite.
    ///
    /// The physics rolls a body about its spine as well, and a body on its side has no pitch of its
    /// own: one with its head lower than its hips would read upright and upside down by turns. So a
    /// thrown body gives its spine's lean along the view, the turn from upright that the spine and
    /// the view's forward make. It is the same turn for a body that faces the view's way or away
    /// from it, a roll about the spine does not change it, and only a body standing on its head
    /// leaves it open.
    fn turn(self, body: BodyPitch, view_right: Vec3) -> f32 {
        let turn = match self {
            Self::Tumble => {
                let forward = Vec3::Y.cross(view_right);
                2.0 * body.spine.dot(forward).atan2(1.0 + body.spine.y)
            }
            Self::Recovery | Self::Lean => {
                let alignment = body.right.dot(view_right).clamp(-1.0, 1.0);
                let half = body.pitch * 0.5;
                2.0 * (alignment * half.sin()).atan2(half.cos())
            }
        };
        if turn.is_finite() { turn } else { 0.0 }
    }

    /// The share of the body's turn the view takes, by the sign of the body's own pitch, with
    /// `lying` the weight, from 0 to 1, of the lying share against the tumble's.
    pub(crate) fn share(self, pitch: f32, lying: f32, tuning: &RideTuning) -> f32 {
        match self {
            Self::Tumble => {
                let lying = if lying.is_finite() {
                    lying.clamp(0.0, 1.0)
                } else {
                    0.0
                };
                tuning.tumble_share + (tuning.lying_share - tuning.tumble_share) * lying
            }
            Self::Recovery => tuning.tumble_share,
            Self::Lean if pitch < 0.0 => tuning.lean_back_share,
            Self::Lean => tuning.lean_forward_share,
        }
    }
}

/// The ride group of the hand-over table's `case` with the body in the rule state `state`, or
/// `None` where the view keeps its frame: everywhere the player's own body or the root carries the
/// view, and in the wingsuit's flight, whose view already takes the suit's pitch and bank from the
/// root's frame.
pub(crate) fn ride_group(case: Case, state: Option<u32>) -> Option<RideGroup> {
    let state_is = |set: fn(u32) -> bool| state.is_some_and(set);
    match case {
        Case::Ragdoll | Case::GettingUp | Case::Dead => Some(RideGroup::Tumble),
        Case::Wingsuit if state_is(is_tumbling_recovery) => Some(RideGroup::Recovery),
        Case::Wingsuit if state_is(is_wingsuit_opening) => Some(RideGroup::Lean),
        Case::Parachute if state_is(is_canopy_opening) => Some(RideGroup::Lean),
        Case::Flight if state_is(is_reel_fall) => Some(RideGroup::Lean),
        _ => None,
    }
}

/// The body's turn ([`RideGroup::turn`]) as the view takes a share of it, followed from tick to
/// tick.
///
/// A share of an angle has no single value past upside down: a quarter of 179 degrees and a quarter
/// of -179, two degrees apart for the body, are 90 apart for the view. So the turn is not wrapped
/// there but runs on from the last tick's, and the share of it with it. It comes round to its
/// wrapped value where that does not move the view, at the whole share, and otherwise only once the
/// body has gone [`RideTuning::turn_over_deg`] past upside down: a body that lies on its head and
/// rocks keeps the view on one side, and one that turns right over at a part share brings the view
/// round the other way at the ride's own pace ([`PitchRide`]).
#[derive(Debug, Copy, Clone, PartialEq, Default)]
pub(crate) struct BodyTurn {
    group: Option<RideGroup>,
    /// The body's own pitch, radians, which decides a lean's share.
    pitch: f32,
    /// The body's turn about the view's right axis, radians.
    turn: f32,
}

impl BodyTurn {
    pub(crate) const fn new() -> Self {
        Self {
            group: None,
            pitch: 0.0,
            turn: 0.0,
        }
    }

    /// Follow a body pitched `body` in the `group` for one tick, and return the view's pitch for
    /// it, radians about its level right axis `view_right`, positive turning the view down: the
    /// group's share of the body's turn, with `lying` the weight of the lying share
    /// ([`RideGroup::share`]).
    pub(crate) fn step(
        &mut self,
        group: RideGroup,
        body: BodyPitch,
        view_right: Vec3,
        lying: f32,
        tuning: &RideTuning,
    ) -> f32 {
        if self.group != Some(group) {
            *self = Self {
                group: Some(group),
                ..Self::new()
            };
        }
        let limit = PI + tuning.turn_over_deg.to_radians();
        let run_on = |from: f32, to: f32| from + wrap(to - from);
        self.pitch = run_on(self.pitch, body.pitch);
        if self.pitch.abs() > limit {
            self.pitch = wrap(self.pitch);
        }
        self.turn = run_on(self.turn, group.turn(body, view_right));
        let share = group.share(self.pitch, lying, tuning);
        if share >= 1.0 || self.turn.abs() > limit {
            self.turn = wrap(self.turn);
        }
        share * self.turn
    }

    /// Forget the body: nothing rides it.
    pub(crate) fn clear(&mut self) {
        *self = Self::new();
    }
}

/// The view's ridden pitch, eased toward the body's.
#[derive(Debug, Copy, Clone, PartialEq, Default)]
pub(crate) struct PitchRide {
    /// The view's pitch, radians, positive down.
    angle: f32,
    /// Its rate, radians per second.
    rate: f32,
}

impl PitchRide {
    pub const fn new() -> Self {
        Self {
            angle: 0.0,
            rate: 0.0,
        }
    }

    /// Ease one tick of `dt` seconds toward `target`, the short way round, never turning faster than
    /// the tuning's `max_rate_deg_s`. `None` holds the pitch where it is. Returns the pitch.
    pub fn step(&mut self, target: Option<f32>, dt: f32, tuning: &RideTuning) -> f32 {
        let dt = if dt.is_finite() { dt.max(0.0) } else { 0.0 };
        let Some(target) = target.filter(|target| target.is_finite()) else {
            self.rate = 0.0;
            return self.angle;
        };
        let max_rate = tuning.max_rate_deg_s.to_radians();
        let (eased, rate) = damp_heading(self.angle, target, self.rate, tuning.smoothing_s, dt);
        let step = wrap(eased - self.angle).clamp(-max_rate * dt, max_rate * dt);
        self.angle = wrap(self.angle + step);
        self.rate = if rate.is_finite() {
            rate.clamp(-max_rate, max_rate)
        } else {
            0.0
        };
        self.angle
    }

    /// The view's pitch, radians, positive down.
    pub fn angle(&self) -> f32 {
        self.angle
    }

    /// Put the view's pitch at `angle`, at rest: something else turns it.
    pub fn set(&mut self, angle: f32) {
        self.angle = wrap(angle);
        self.rate = 0.0;
    }
}

/// Whether `state` is the boost wingsuit's recovery from a fall: out of a ragdoll's tumble, the
/// game turns the body over and onto the flight's heading.
pub(crate) fn is_tumbling_recovery(state: u32) -> bool {
    static RECOVERY: LazyLock<StateSet> =
        LazyLock::new(|| StateSet::new(["S_JC_BOOST_WINGSUIT_RECOVER_FROM_FALL"]));
    RECOVERY.contains(state)
}

/// Whether `state` is the canopy's opening out of the wingsuit: its clip swings Rico from the
/// suit's prone pose onto his back and up into the harness, under a root that keeps the suit's
/// bank until the swing settles.
pub(crate) fn is_canopy_opening(state: u32) -> bool {
    static OPENINGS: LazyLock<StateSet> =
        LazyLock::new(|| StateSet::new(["S_JC_PARACHUTE_OPEN_FROM_WINGSUIT"]));
    OPENINGS.contains(state)
}

/// Whether `state` is a grapple reel's fall: the clip that takes Rico from the reel into the fall
/// leans him back, past lying on his back out of a swing.
fn is_reel_fall(state: u32) -> bool {
    static FALLS: LazyLock<StateSet> = LazyLock::new(|| {
        StateSet::new([
            "S_JC_REEL_IN_TO_FALLING_HIGH",
            "S_JC_REEL_IN_TO_FALLING_LOW",
        ])
    });
    FALLS.contains(state)
}

#[cfg(test)]
mod tests {
    use std::f32::consts::FRAC_PI_2;

    use glam::Quat;
    use jc3vr_core::hash::hashlittle;

    use super::*;

    const DT: f32 = 1.0 / 30.0;

    fn tuning() -> RideTuning {
        RideTuning {
            tumble_share: 1.0,
            lean_back_share: 1.0,
            lean_forward_share: 0.0,
            smoothing_s: 0.08,
            max_rate_deg_s: 540.0,
            lying_share: 0.25,
            lying_ease_s: 0.2,
            turn_over_deg: 60.0,
        }
    }

    /// The view's pitch for a body met at once, with nothing followed before it.
    fn ride_angle(body: BodyPitch, right: Vec3, group: RideGroup, lying: f32) -> f32 {
        BodyTurn::new().step(group, body, right, lying, &tuning())
    }

    /// The body turned by `turn` from standing upright and facing -Z.
    fn turned(turn: Quat) -> BodyPitch {
        body_pitch(turn * Vec3::Y, turn * Vec3::X).unwrap()
    }

    fn state(name: &str) -> Option<u32> {
        Some(hashlittle(name.as_bytes()))
    }

    /// A body facing -Z, pitched by `pitch` radians about its right side (+X), positive face down.
    fn pitched(pitch: f32) -> (Vec3, Vec3) {
        let turn = Quat::from_rotation_x(-pitch);
        (turn * Vec3::Y, turn * Vec3::X)
    }

    #[test]
    fn the_pitch_runs_from_upright_through_prone_to_upside_down() {
        for degrees in [-170.0_f32, -90.0, -30.0, 0.0, 30.0, 90.0, 135.0] {
            let (spine, right) = pitched(degrees.to_radians());
            let body = body_pitch(spine, right).unwrap();
            assert!(
                (body.pitch.to_degrees() - degrees).abs() < 1e-3,
                "{degrees}: {}",
                body.pitch.to_degrees()
            );
            assert!((body.right - Vec3::X).length() < 1e-4);
        }
        assert!(body_pitch(Vec3::ZERO, Vec3::X).is_none());
        assert!(body_pitch(Vec3::X, Vec3::X).is_none());
    }

    #[test]
    fn a_body_facing_the_view_gives_its_pitch_and_one_turned_away_the_opposite() {
        for group in [RideGroup::Tumble, RideGroup::Recovery, RideGroup::Lean] {
            let (spine, right) = pitched(-0.5);
            let body = body_pitch(spine, right).unwrap();
            let along = ride_angle(body, Vec3::X, group, 0.0);
            assert!((along - -0.5).abs() < 1e-4, "{group:?}: {along}");
            let across = ride_angle(body, Vec3::Z, group, 0.0);
            assert!(
                across.abs() < 1e-4,
                "{group:?}: a pitch across the view is a roll it does not take"
            );
        }
        for group in [RideGroup::Tumble, RideGroup::Recovery] {
            let (spine, right) = pitched(-0.5);
            let against = ride_angle(body_pitch(spine, right).unwrap(), Vec3::NEG_X, group, 0.0);
            assert!((against - 0.5).abs() < 1e-4, "{group:?}: {against}");
        }
    }

    #[test]
    fn a_share_is_that_share_of_the_angle_however_far_the_body_turns() {
        for degrees in [30.0f32, 90.0, 120.0, 150.0, 179.0, -60.0, -150.0] {
            let body = turned(Quat::from_rotation_x(-degrees.to_radians()));
            let view = ride_angle(body, Vec3::X, RideGroup::Tumble, 1.0).to_degrees();
            assert!(
                (view - 0.25 * degrees).abs() < 1e-2,
                "a quarter of {degrees} degrees is {view}"
            );
        }
    }

    /// The furthest the view turns for a degree of the body's turn, degrees, over `path`, a body
    /// orientation for each degree from 0 to 720, at the lying weight `lying`.
    fn largest_step(path: impl Fn(f32) -> Quat, group: RideGroup, lying: f32) -> f32 {
        let tuning = tuning();
        let mut turn = BodyTurn::new();
        let mut last: Option<f32> = None;
        let mut largest = 0.0f32;
        for degree in 0..=720 {
            let body = turned(path((degree as f32).to_radians()));
            let angle = turn.step(group, body, Vec3::X, lying, &tuning);
            if let Some(last) = last {
                largest = largest.max(wrap(angle - last).abs().to_degrees());
            }
            last = Some(angle);
        }
        largest
    }

    #[test]
    fn a_thrown_body_that_rolls_about_its_spine_does_not_turn_the_view() {
        // Pitched short of prone, past it with the head lower than the hips, and on its head, seen
        // along its heading and from off it.
        for pitch in [60.0f32, 89.0, 91.0, 100.0, 120.0, 150.0, 170.0] {
            for off in [0.0f32, 10.0, 30.0, 90.0] {
                for lying in [0.0, 1.0] {
                    let lie = Quat::from_rotation_y(off.to_radians())
                        * Quat::from_rotation_x(-pitch.to_radians());
                    let step = largest_step(
                        |roll| lie * Quat::from_rotation_y(roll),
                        RideGroup::Tumble,
                        lying,
                    );
                    assert!(step < 0.1, "{pitch} deg, {off} deg off, {lying}: {step}");
                }
            }
        }
    }

    #[test]
    fn a_body_that_turns_under_the_view_turns_it_no_faster_than_the_turn_allows() {
        // A heading's turn of a body pitched 150 degrees swings its lean from along the view to
        // against it, by way of level: 300 degrees of the view in 180 of the body, at the whole
        // share.
        for pitch in [60.0f32, 90.0, 120.0, 150.0] {
            let lie = Quat::from_rotation_x(-pitch.to_radians());
            let path = |yaw: f32| Quat::from_rotation_y(yaw) * lie;
            // Fastest as the lean crosses the view's side, where it gains twice the half pitch's
            // tangent.
            let limit = 2.0 * (pitch * 0.5).to_radians().tan() + 0.1;
            let whole = largest_step(path, RideGroup::Tumble, 0.0);
            assert!(whole <= limit, "{pitch}: {whole} against {limit}");
            let lying = largest_step(path, RideGroup::Tumble, 1.0);
            assert!(lying <= 0.25 * limit + 0.1, "{pitch}: {lying}");
        }
    }

    #[test]
    fn a_body_passing_upside_down_runs_the_view_on_and_back() {
        let tuning = tuning();
        for (lying, share) in [(0.0, 1.0), (1.0, 0.25)] {
            let mut turn = BodyTurn::new();
            let mut last = 0.0;
            // Over to 30 degrees past upside down, rocking there, and back to standing.
            let over = (0..=210).chain((150..210).rev()).chain(150..=210);
            for degree in over.chain((0..210).rev()) {
                let body = turned(Quat::from_rotation_x(-(degree as f32).to_radians()));
                let angle = turn.step(RideGroup::Tumble, body, Vec3::X, lying, &tuning);
                let moved = wrap(angle - last).abs().to_degrees();
                assert!(moved < share + 0.05, "{degree}: {moved}");
                assert!(
                    wrap(angle - share * (degree as f32).to_radians()).abs() < 1e-3,
                    "{degree}: {}",
                    angle.to_degrees()
                );
                last = angle;
            }
        }
    }

    #[test]
    fn a_body_that_turns_right_over_at_a_part_share_brings_the_view_round_at_the_rides_pace() {
        let tuning = tuning();
        let mut turn = BodyTurn::new();
        let mut ride = PitchRide::new();
        let max_step = tuning.max_rate_deg_s.to_radians() * DT + 1e-4;
        let mut last = 0.0;
        for tick in 0..240 {
            let body = turned(Quat::from_rotation_x(-(6.0 * tick as f32).to_radians()));
            let target = turn.step(RideGroup::Tumble, body, Vec3::X, 1.0, &tuning);
            assert!(target.abs() <= 0.25 * (PI + 67f32.to_radians()), "{target}");
            let angle = ride.step(Some(target), DT, &tuning);
            assert!(wrap(angle - last).abs() <= max_step);
            last = angle;
        }
    }

    #[test]
    fn a_lean_rides_the_lean_back_by_its_own_share() {
        let lean = |degrees: f32| {
            let (spine, right) = pitched(degrees.to_radians());
            ride_angle(
                body_pitch(spine, right).unwrap(),
                Vec3::X,
                RideGroup::Lean,
                1.0,
            )
        };
        let back = lean(-40.0);
        assert!((back - (-40.0_f32).to_radians()).abs() < 1e-4, "{back}");
        let forward = lean(60.0);
        assert!(forward.abs() < 1e-6, "{forward}");
    }

    #[test]
    fn a_lean_back_past_upside_down_stays_a_lean_back() {
        let tuning = tuning();
        let mut turn = BodyTurn::new();
        for degree in 0..=200 {
            let body = turned(Quat::from_rotation_x((degree as f32).to_radians()));
            let angle = turn.step(RideGroup::Lean, body, Vec3::X, 0.0, &tuning);
            assert!(
                wrap(angle + (degree as f32).to_radians()).abs() < 1e-3,
                "{degree}: {}",
                angle.to_degrees()
            );
        }
    }

    #[test]
    fn a_lying_body_takes_the_lying_share_eased_in_by_its_weight() {
        let tuning = tuning();
        let (spine, right) = pitched(1.2);
        let body = body_pitch(spine, right).unwrap();
        let at = |lying: f32| ride_angle(body, Vec3::X, RideGroup::Tumble, lying);
        let thrown = at(0.0);
        assert!((thrown - 1.2).abs() < 1e-4, "{thrown}");
        let lying = at(1.0);
        assert!((lying - 0.3).abs() < 1e-4, "{lying}");
        let halfway = at(0.5);
        assert!(lying < halfway && halfway < thrown, "{halfway}");
        assert_eq!(
            at(f32::NAN),
            thrown,
            "a bad weight keeps the tumble's share"
        );
        assert_eq!(at(3.0), lying, "the weight is clamped");
        // The weight is the tumble's alone: a clip keeps its own shares.
        for (group, share) in [
            (RideGroup::Lean, tuning.lean_back_share),
            (RideGroup::Recovery, tuning.tumble_share),
        ] {
            assert_eq!(group.share(-0.4, 1.0, &tuning), share);
        }
    }

    #[test]
    fn the_ride_eases_in_and_never_turns_faster_than_its_cap() {
        let tuning = tuning();
        let max_step = tuning.max_rate_deg_s.to_radians() * DT + 1e-5;
        let mut ride = PitchRide::new();
        let mut last = ride.angle;
        for _ in 0..90 {
            let angle = ride.step(Some(FRAC_PI_2), DT, &tuning);
            assert!(wrap(angle - last).abs() <= max_step);
            last = angle;
        }
        assert!((last - FRAC_PI_2).abs() < 0.01, "{last}");
    }

    #[test]
    fn the_ride_follows_a_turn_over_the_short_way_round() {
        let tuning = tuning();
        let mut ride = PitchRide::new();
        for _ in 0..90 {
            ride.step(Some(PI - 0.1), DT, &tuning);
        }
        let next = ride.step(Some(-PI + 0.1), DT, &tuning);
        assert!(
            wrap(next - (PI - 0.1)).abs() < 0.25,
            "past upside down the view keeps turning the same way: {next}"
        );
    }

    #[test]
    fn no_target_holds_the_pitch_and_it_can_be_put_anywhere() {
        let tuning = tuning();
        let mut ride = PitchRide::new();
        for _ in 0..30 {
            ride.step(Some(0.6), DT, &tuning);
        }
        let held = ride.angle;
        assert_eq!(ride.step(None, DT, &tuning), held);
        ride.set(3.0 * PI);
        assert!((ride.angle().abs() - PI).abs() < 1e-5);
        // Put there at rest: it does not carry the turn it had.
        assert_eq!(ride.step(Some(ride.angle()), DT, &tuning), ride.angle());
    }

    #[test]
    fn the_cases_that_ride() {
        assert_eq!(ride_group(Case::Ragdoll, None), Some(RideGroup::Tumble));
        assert_eq!(ride_group(Case::Dead, None), Some(RideGroup::Tumble));
        assert_eq!(ride_group(Case::GettingUp, None), Some(RideGroup::Tumble));
        assert_eq!(
            ride_group(
                Case::Wingsuit,
                state("S_JC_BOOST_WINGSUIT_RECOVER_FROM_FALL")
            ),
            Some(RideGroup::Recovery)
        );
        assert_eq!(
            ride_group(Case::Wingsuit, state("S_JC_WINGSUIT_OPEN_FROM_FALL")),
            Some(RideGroup::Lean)
        );
        assert_eq!(
            ride_group(Case::Parachute, state("S_JC_PARACHUTE_OPEN_FROM_WINGSUIT")),
            Some(RideGroup::Lean)
        );
        assert_eq!(
            ride_group(Case::Flight, state("S_JC_REEL_IN_TO_FALLING_HIGH")),
            Some(RideGroup::Lean)
        );
        // The suit's flight takes its attitude from the root's frame, a fall that is not a reel's
        // keeps the player upright, and the canopy's idle holds the root.
        assert_eq!(
            ride_group(Case::Wingsuit, state("S_JC_WINGSUIT_IDLE")),
            None
        );
        assert_eq!(ride_group(Case::Flight, state("S_FALLING")), None);
        assert_eq!(
            ride_group(Case::Parachute, state("S_JC_PARACHUTE_IDLE")),
            None
        );
        assert_eq!(ride_group(Case::OnFoot, None), None);
        assert_eq!(ride_group(Case::GrappleLock, None), None);
    }
}
