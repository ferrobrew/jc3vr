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
//! - [`RideGroup`] names the cases that ride and how much ([`ride_group`]), and [`is_lying`] the
//!   states in which a thrown body lies with its head in its shoulders, where the view takes a
//!   smaller share.
//! - [`ride_angle`] turns the body's pitch into the view's, about the view's right axis.
//! - [`PitchRide`] eases the view's pitch toward it.

use std::sync::LazyLock;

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
    pitch.is_finite().then_some(BodyPitch { pitch, right })
}

/// Who rides the body's pitch, and how much.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum RideGroup {
    /// The physics or a clip throws the body about and can turn it over: a ragdoll, its get-up, a
    /// death, and the boost wingsuit's recovery from a fall. The view rides the whole pitch both
    /// ways, and the followed head is followed tightly, so the throw and the tumble are felt. Once
    /// the body lies in a crash's ragdoll or the get-up's pose matching ([`is_lying`]), the share
    /// eases to the tuning's lying share.
    Tumble,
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
            Self::Lean => "lean",
        }
    }

    /// The share of the body's pitch the view takes, by the pitch's sign, with `lying` the weight,
    /// from 0 to 1, of the lying share against the tumble's.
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
        Case::Wingsuit if state_is(is_tumbling_recovery) => Some(RideGroup::Tumble),
        Case::Wingsuit if state_is(is_wingsuit_opening) => Some(RideGroup::Lean),
        Case::Parachute if state_is(is_canopy_opening) => Some(RideGroup::Lean),
        Case::Flight if state_is(is_reel_fall) => Some(RideGroup::Lean),
        _ => None,
    }
}

/// The view's pitch for a body pitched `body` (see [`BodyPitch`]) in the `group`, radians about
/// the view's level right axis `view_right`, positive turning the view down: the twist about the
/// view's right axis of the body's pitch, scaled by the group's share, with `lying` the weight of
/// the lying share ([`RideGroup::share`]). A body facing the view's way gives the view its pitch
/// times the share, a body turned across the view gives none (its pitch would be a roll of the
/// view), and a body facing the other way gives the opposite. Upside down the view turns over too,
/// whatever the share, so the angle runs on continuously as the body turns past the vertical.
pub(crate) fn ride_angle(
    body: BodyPitch,
    view_right: Vec3,
    group: RideGroup,
    lying: f32,
    tuning: &RideTuning,
) -> f32 {
    let share = group.share(body.pitch, lying, tuning);
    let alignment = body.right.dot(view_right).clamp(-1.0, 1.0);
    let half = body.pitch * 0.5;
    let angle = 2.0 * (share * alignment * half.sin()).atan2(half.cos());
    if angle.is_finite() { angle } else { 0.0 }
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

    /// Drop the ride at once: the view stands up with Rico in an instant recovery.
    pub fn cut(&mut self) {
        *self = Self::new();
    }
}

/// Whether `state` is the boost wingsuit's recovery from a fall: out of a ragdoll's tumble, the
/// game turns the body over and onto the flight's heading.
fn is_tumbling_recovery(state: u32) -> bool {
    static RECOVERY: LazyLock<StateSet> =
        LazyLock::new(|| StateSet::new(["S_JC_BOOST_WINGSUIT_RECOVER_FROM_FALL"]));
    RECOVERY.contains(state)
}

/// Whether `state` lays a thrown body down with its head pushed into its shoulders: the ragdoll a
/// crash landing starts, which lands Rico face down, and the get-up's pose matching, in which the ragdoll lies still while the game matches it to a get-up.
/// A view turned with the whole pitch of that body hangs the eyes in its collar, while in the
/// other ragdolls the ride keeps them out of the chest.
pub(crate) fn is_lying(state: u32) -> bool {
    static LYING: LazyLock<StateSet> =
        LazyLock::new(|| StateSet::new(["S_CRASH_LAND_RAGDOLL", "S_GETUP_POSEMATCHING"]));
    LYING.contains(state)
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
    use std::f32::consts::{FRAC_PI_2, PI};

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
            lying_share: 0.5,
            lying_ease_s: 0.2,
        }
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
        let tuning = tuning();
        let (spine, right) = pitched(-0.5);
        let body = body_pitch(spine, right).unwrap();
        let along = ride_angle(body, Vec3::X, RideGroup::Tumble, 0.0, &tuning);
        assert!((along - -0.5).abs() < 1e-4, "{along}");
        let against = ride_angle(body, Vec3::NEG_X, RideGroup::Tumble, 0.0, &tuning);
        assert!((against + along).abs() < 1e-4);
        let across = ride_angle(body, Vec3::Z, RideGroup::Tumble, 0.0, &tuning);
        assert!(
            across.abs() < 1e-4,
            "a pitch across the view is a roll it does not take"
        );
    }

    #[test]
    fn the_view_turns_over_continuously_with_a_body_passing_upside_down() {
        let mut tuning = tuning();
        tuning.tumble_share = 0.5;
        let angle = |degrees: f32| {
            let (spine, right) = pitched(degrees.to_radians());
            ride_angle(
                body_pitch(spine, right).unwrap(),
                Vec3::X,
                RideGroup::Tumble,
                0.0,
                &tuning,
            )
        };
        let before = angle(179.0);
        let after = angle(-179.0);
        assert!(
            wrap(after - before).abs() < 4.0_f32.to_radians(),
            "{before} to {after}"
        );
        assert!(angle(30.0) < 30.0_f32.to_radians() * 0.6);
    }

    #[test]
    fn a_lean_rides_the_lean_back_by_its_own_share() {
        let tuning = tuning();
        let lean = |degrees: f32| {
            let (spine, right) = pitched(degrees.to_radians());
            ride_angle(
                body_pitch(spine, right).unwrap(),
                Vec3::X,
                RideGroup::Lean,
                1.0,
                &tuning,
            )
        };
        let back = lean(-40.0);
        assert!((back - (-40.0_f32).to_radians()).abs() < 1e-4, "{back}");
        let forward = lean(60.0);
        assert!(forward.abs() < 1e-6, "{forward}");
    }

    #[test]
    fn a_lying_body_takes_the_lying_share_eased_in_by_its_weight() {
        let tuning = tuning();
        let (spine, right) = pitched(1.2);
        let body = body_pitch(spine, right).unwrap();
        let at = |lying: f32| ride_angle(body, Vec3::X, RideGroup::Tumble, lying, &tuning);
        let thrown = at(0.0);
        assert!((thrown - 1.2).abs() < 1e-4, "{thrown}");
        let lying = at(1.0);
        let expected = 2.0 * (0.5 * 0.6_f32.sin()).atan2(0.6_f32.cos());
        assert!(
            (lying - expected).abs() < 1e-4,
            "{lying} against {expected}"
        );
        let halfway = at(0.5);
        assert!(lying < halfway && halfway < thrown, "{halfway}");
        assert_eq!(
            at(f32::NAN),
            thrown,
            "a bad weight keeps the tumble's share"
        );
        assert_eq!(at(3.0), lying, "the weight is clamped");
        // The weight is the tumble's alone: a lean keeps its own shares.
        assert_eq!(
            RideGroup::Lean.share(-0.4, 1.0, &tuning),
            tuning.lean_back_share
        );
    }

    #[test]
    fn the_crash_landing_and_the_pose_matching_lie_and_the_other_ragdolls_do_not() {
        for name in ["S_CRASH_LAND_RAGDOLL", "S_GETUP_POSEMATCHING"] {
            assert!(state(name).is_some_and(is_lying), "{name}");
        }
        for name in [
            "S_FULL_RAGDOLL",
            "S_FLAILING_RAGDOLL",
            "S_RAGDOLL_COVERING",
            "S_GETUP_BLENDIN",
            "S_DYING",
        ] {
            assert!(!state(name).is_some_and(is_lying), "{name}");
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
    fn no_target_holds_the_pitch_and_a_cut_drops_it() {
        let tuning = tuning();
        let mut ride = PitchRide::new();
        for _ in 0..30 {
            ride.step(Some(0.6), DT, &tuning);
        }
        let held = ride.angle;
        assert_eq!(ride.step(None, DT, &tuning), held);
        ride.cut();
        assert_eq!(ride.angle, 0.0);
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
            Some(RideGroup::Tumble)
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
