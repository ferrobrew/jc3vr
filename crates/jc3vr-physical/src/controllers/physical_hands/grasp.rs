//! Holding a loose object, pure: which reachable object a hand would take and whether it may, where
//! on the object the hand holds it, when the hold is torn away, and the palm's motion.
//!
//! A hand holds an object at the point it touched ([`Grip`]): the point is fixed in the body's
//! frame and in the palm's, and so is the body's orientation in the palm's frame. The hold then
//! asks the point to stay where the palm carries it and the body to turn with the palm
//! ([`crate::controllers::physical_hands::hold`]), so that a plank held by one end hangs and swings
//! from the hand rather than from its middle.

use body_rig::math::{geometry::point_velocity, rotation::angular_velocity, smooth::follow_factor};
use glam::{Quat, Vec3};
use jc3vr_body::controllers::{
    clock::TimeScale,
    grab::world_reach::{Reach, TargetKind},
    physics::rigid::BodyPose,
};
use jc3vr_input::frame::Pose;

use crate::controllers::physical_hands::{
    pickup::{PickupTuning, RestTuning},
    tuning::PHYSICAL_HANDS,
};

/// The nearest of `reaches`.
pub fn nearest(reaches: impl IntoIterator<Item = Reach>) -> Option<Reach> {
    reaches
        .into_iter()
        .filter(|r| r.distance.is_finite())
        .min_by(|a, b| a.distance.total_cmp(&b.distance))
}

/// Where a hand holds a body: the grab point in the body's frame and in the palm's, and the body's
/// orientation in the palm's frame, all fixed at the grab.
#[derive(Debug, Copy, Clone, PartialEq)]
pub struct Grip {
    /// The grab point in the body's frame, about its centre of mass.
    on_body: Vec3,
    /// The grab point in the palm's frame.
    in_palm: Vec3,
    /// The body's orientation in the palm's frame.
    rotation: Quat,
    /// The surface's outward normal at the grab point in the body's frame; zero when the grab
    /// found none.
    normal: Vec3,
}

/// Where a grip would have its body: the grab point and the body's orientation, world space.
#[derive(Debug, Copy, Clone, PartialEq)]
pub struct GripTarget {
    pub point: Vec3,
    pub orientation: Quat,
}

impl Grip {
    /// The grip of a palm at `palm` on a body at `body`, taken at the world point `point`.
    pub fn of(palm: Pose, body: BodyPose, point: Vec3) -> Self {
        let inverse = palm.orientation.inverse();
        Self {
            on_body: body.local(point),
            in_palm: inverse * (point - palm.position),
            rotation: (inverse * body.orientation).normalize(),
            normal: Vec3::ZERO,
        }
    }

    /// This grip, taken on a surface whose outward normal was `normal` (world space) when the body
    /// was at `body`: what a hand drawn on the body rests against.
    pub(crate) fn on_surface(self, normal: Vec3, body: BodyPose) -> Self {
        let local = body.orientation.inverse() * normal;
        Self {
            normal: local.try_normalize().unwrap_or(Vec3::ZERO),
            ..self
        }
    }

    /// Retain the original palm-local contact when an animated grip becomes dynamic.
    pub(crate) fn regrip(palm: Pose, body: BodyPose, point: Vec3, in_palm: Vec3) -> Self {
        Self {
            in_palm,
            ..Self::of(palm, body, point)
        }
    }

    /// The palm pose that keeps this grip on the body's current anatomical contact.
    pub(crate) fn palm(&self, body: BodyPose) -> Pose {
        let orientation = (body.orientation * self.rotation.inverse()).normalize();
        Pose {
            position: self.anchor(body) - orientation * self.in_palm,
            orientation,
        }
    }

    /// The grab point on the body at `body`, world space.
    pub fn anchor(&self, body: BodyPose) -> Vec3 {
        body.point(self.on_body)
    }

    /// How far a hand with its palm at `palm` is drawn from there to rest on the body at `body`:
    /// the grab point is put on the body, and, as the hold lags (`lag_m`, the grab point's
    /// distance from where the hand would have it), the palm is lifted clear of the surface it
    /// grabbed, on the normal's side, by the palm box's extent along the normal and
    /// [`RestTuning::clearance_m`]. A grip that found no normal is only put on the body.
    pub(crate) fn rest_shift(
        &self,
        body: BodyPose,
        palm: Pose,
        half_extents: Vec3,
        lag_m: f32,
        rest: &RestTuning,
    ) -> Vec3 {
        let anchor = self.anchor(body);
        let mut shift = anchor - self.target(palm).point;
        let Some(normal) = (body.orientation * self.normal).try_normalize() else {
            return shift;
        };
        let span = rest.lag_full_m - rest.lag_from_m;
        let weight = if span > 0.0 && lag_m.is_finite() {
            ((lag_m - rest.lag_from_m) / span).clamp(0.0, 1.0)
        } else {
            f32::from(lag_m >= rest.lag_full_m)
        };
        if weight <= 0.0 {
            return shift;
        }
        let extent = (palm.orientation.inverse() * normal)
            .abs()
            .dot(half_extents.abs());
        let height = (palm.position + shift - anchor).dot(normal);
        let wanted = extent + rest.clearance_m;
        if height < wanted {
            shift += normal * (wanted - height) * weight;
        }
        shift
    }

    /// Where the body should be with the palm at `palm`.
    pub fn target(&self, palm: Pose) -> GripTarget {
        GripTarget {
            point: palm.position + palm.orientation * self.in_palm,
            orientation: (palm.orientation * self.rotation).normalize(),
        }
    }

    /// The centre of mass of a body at `target`.
    pub(crate) fn centre_at(&self, target: GripTarget) -> Vec3 {
        target.point - target.orientation * self.on_body
    }
}

/// How far a hold's grab point strains from the hand across ticks, which decides when the hold is
/// torn away. A heavy object drags behind the hand, slowly, and stays held while it follows; a
/// hold is let go when its grab point is caught, past [`PickupTuning::break_distance_m`] and not
/// closing on the hand for [`PickupTuning::stuck_s`] (a crate snagged on a wall, a door at its
/// hinge's limit), or at once past [`PickupTuning::tear_distance_m`], further than the hand
/// could reach ([`TearRule`]). Closing is judged against the hand's own motion, from both
/// velocities, so a door held while riding a fast car follows the hand however fast the two move
/// together. An object the hands cannot lift is measured across the ground only: its sag below the
/// hand is its weight resting on what supports it, not a snag. A grab point held back by
/// the player's own body ([`StrainSample::own_body`]) is not caught either: the player can move it
/// clear, and tearing the object from the hand for it would drop what is held against the chest.
///
/// Nor is one that still moves toward the hand in the frame that carries the player
/// ([`StrainSample::carrier_velocity`]), however the hand outruns it: what slows it is its weight,
/// which the pull is still overcoming, so it is heavy and coming, not caught, and it stays held
/// until it lags past the tear distance. Something that holds an object back stops it moving
/// toward the hand at all.
///
/// The watch runs in real time, as the hold does: the palm moves in real time, so in slow motion
/// a grab point keeps up with it as at full speed and a snag is let go as soon.
#[derive(Debug, Copy, Clone, PartialEq, Default)]
pub(crate) struct Strain {
    /// How long the grab point has been past the break distance without following the hand,
    /// seconds of real time.
    stuck_s: f32,
    acquisition_s: f32,
}

/// One tick of a hold, as its [`Strain`] measures it, world space.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(crate) struct StrainSample {
    /// The grab point on the body now.
    pub anchor: Vec3,
    /// Where the hand would have the grab point.
    pub target: Vec3,
    /// The grab point's velocity, metres per second of game time.
    pub velocity: Vec3,
    /// The velocity of where the hand would have the grab point, metres per second of game time.
    pub(crate) hand_velocity: Vec3,
    /// Whether the hands holding the body can lift it.
    pub liftable: bool,
    /// Whether the body rests against the player's own drawn torso, so that the lag is the
    /// player's body in the way rather than a snag in the world.
    pub(crate) own_body: bool,
    /// The velocity of the frame that carries the player, the player character's, metres per
    /// second of game time: a grab point that moves toward the hand in it yields to the pull.
    pub(crate) carrier_velocity: Vec3,
    /// The share of their strength the hands pulled the object with on the tick or physics step
    /// before, `0..=1`, for the tear's log: one is a pull as hard as they can.
    pub(crate) pull_share: f32,
}

/// Why a hold's strain tore it from the hand, with what it measured on the tick it did.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(crate) struct Tear {
    pub(crate) rule: TearRule,
    /// How far the grab point lagged behind where the hand would have it, metres: across the
    /// ground only for an object the hands cannot lift.
    pub(crate) lag_m: f32,
    /// How fast the grab point came toward the hand, metres per second of real time; below zero it
    /// fell further behind.
    pub(crate) approach_mps: f32,
    /// How fast the grab point moved toward the hand in the frame that carries the player, metres
    /// per second of real time: what it yielded to the pull.
    pub(crate) yield_mps: f32,
    /// How long the grab point had been caught, seconds of real time.
    pub(crate) stuck_s: f32,
    /// The share of their strength the hands pulled with ([`StrainSample::pull_share`]).
    pub(crate) pull_share: f32,
    /// Whether the hands could lift the object.
    pub(crate) liftable: bool,
}

/// The rule by which a hold's strain tore it from the hand.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub(crate) enum TearRule {
    /// The grab point lagged past [`PickupTuning::tear_distance_m`], further than the hand could
    /// reach, or its lag was not a number.
    TooFar,
    /// The grab point was caught past [`PickupTuning::break_distance_m`] for
    /// [`PickupTuning::stuck_s`]: it neither came toward the hand nor moved toward it.
    Caught,
}

impl TearRule {
    pub(crate) const fn label(self) -> &'static str {
        match self {
            TearRule::TooFar => "it lagged further than the hand reaches",
            TearRule::Caught => "it was caught: it neither came nor moved toward the hand",
        }
    }
}

impl Strain {
    /// The strain of a grip just taken on a body of `mass_kg` moving at `speed_mps` against the
    /// hand, which stops it with `force_n`: not judged caught while it stops
    /// ([`GraspTuning`](crate::controllers::physical_hands::tuning::GraspTuning)).
    pub(crate) fn acquired(speed_mps: f32, mass_kg: f32, force_n: f32) -> Self {
        let tuning = &PHYSICAL_HANDS.get().grasp;
        let stopping_s = mass_kg * speed_mps / force_n;
        Self {
            stuck_s: 0.0,
            acquisition_s: if stopping_s.is_finite() && stopping_s > 0.0 {
                (stopping_s * tuning.acquisition_stopping_scale).min(tuning.max_acquisition_s)
            } else {
                0.0
            },
        }
    }
    /// Fold in one tick of `dt` game seconds at `time_scale` game seconds per real second, and
    /// return the tear when the hold is torn away.
    pub(crate) fn tear(
        &mut self,
        sample: &StrainSample,
        dt: f32,
        time_scale: f32,
        config: &PickupTuning,
    ) -> Option<Tear> {
        let across = |v: Vec3| {
            if sample.liftable {
                v
            } else {
                Vec3::new(v.x, 0.0, v.z)
            }
        };
        let lag = across(sample.target - sample.anchor);
        let distance = lag.length();
        let scale = TimeScale::new(time_scale);
        let finite = |v: Vec3| if v.is_finite() { v } else { Vec3::ZERO };
        let closing = finite(sample.velocity) - finite(sample.hand_velocity);
        let approach = across(closing).dot(lag.normalize_or_zero()) * scale.get();
        let yielding = across(finite(sample.velocity) - finite(sample.carrier_velocity))
            .dot(lag.normalize_or_zero())
            * scale.get();
        let pull_share = if sample.pull_share.is_finite() {
            sample.pull_share.clamp(0.0, 1.0)
        } else {
            1.0
        };
        let tear = |rule, stuck_s| Tear {
            rule,
            lag_m: distance,
            approach_mps: approach,
            yield_mps: yielding,
            stuck_s,
            pull_share,
            liftable: sample.liftable,
        };
        if !distance.is_finite() || distance > config.tear_distance_m.max(0.0) {
            return Some(tear(TearRule::TooFar, self.stuck_s));
        }
        self.acquisition_s = (self.acquisition_s - scale.real_dt(dt).max(0.0)).max(0.0);
        let caught = self.acquisition_s <= 0.0
            && !sample.own_body
            && distance > config.break_distance_m.max(0.0)
            && approach.max(yielding) < config.stuck_speed_mps.max(0.0);
        self.stuck_s = if caught {
            self.stuck_s + scale.real_dt(dt)
        } else {
            0.0
        };
        (caught && self.stuck_s >= config.stuck_s.max(0.0))
            .then(|| tear(TearRule::Caught, self.stuck_s))
    }
}

/// Whether a hand may take hold of a body of `mass_kg` at all.
pub(crate) fn can_hold(mass_kg: f32, config: &PickupTuning) -> bool {
    mass_kg.is_finite() && mass_kg > 0.0 && mass_kg <= config.max_mass_kg
}

/// Whether a hand may take hold of an articulated object of `mass_kg`, which its constraint
/// carries.
pub(crate) fn can_hold_articulated(mass_kg: f32, config: &PickupTuning) -> bool {
    mass_kg.is_finite() && mass_kg > 0.0 && mass_kg <= config.max_articulated_mass_kg
}

/// Whether a hand may take hold of a body of `mass_kg` reached as `kind`.
pub fn can_take(kind: &TargetKind, mass_kg: f32, config: &PickupTuning) -> bool {
    match kind {
        TargetKind::Articulated { .. } => can_hold_articulated(mass_kg, config),
        _ => can_hold(mass_kg, config),
    }
}

/// A palm's motion on a tick: its place, and its linear and angular velocity, world space.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(crate) struct PalmMotion {
    pub pose: Pose,
    pub velocity: Vec3,
    pub angular_velocity: Vec3,
}

impl PalmMotion {
    /// The velocity of the point `at` carried rigidly with the palm.
    pub fn point_velocity(&self, at: Vec3) -> Vec3 {
        point_velocity(self.pose.position, self.velocity, self.angular_velocity, at)
    }
}

/// A position's velocity, smoothed across ticks.
#[derive(Debug, Copy, Clone, PartialEq, Default)]
pub(crate) struct VelocityTracker {
    last: Option<Vec3>,
    velocity: Vec3,
}

impl VelocityTracker {
    pub const fn new() -> Self {
        Self {
            last: None,
            velocity: Vec3::ZERO,
        }
    }

    /// Forget the motion: after a teleport, or when the hand stops being tracked.
    pub fn reset(&mut self) {
        *self = Self::new();
    }

    /// Take the position `at` after `dt` seconds, smoothing over `time_constant_s`, and return the
    /// velocity.
    pub fn update(&mut self, at: Vec3, dt: f32, time_constant_s: f32) -> Vec3 {
        if !at.is_finite() {
            return self.velocity;
        }
        if let Some(last) = self.last
            && dt.is_finite()
            && dt > 0.0
        {
            let raw = (at - last) / dt;
            if raw.is_finite() {
                self.velocity = self.velocity.lerp(raw, follow_factor(dt, time_constant_s));
            }
        }
        self.last = Some(at);
        self.velocity
    }
}

/// An orientation's angular velocity, world space, smoothed across ticks.
#[derive(Debug, Copy, Clone, PartialEq, Default)]
pub(crate) struct AngularTracker {
    last: Option<Quat>,
    velocity: Vec3,
}

impl AngularTracker {
    pub const fn new() -> Self {
        Self {
            last: None,
            velocity: Vec3::ZERO,
        }
    }

    pub fn reset(&mut self) {
        *self = Self::new();
    }

    /// Take the orientation `at` after `dt` seconds, smoothing over `time_constant_s`, and return
    /// the angular velocity.
    pub fn update(&mut self, at: Quat, dt: f32, time_constant_s: f32) -> Vec3 {
        if !at.is_finite() {
            return self.velocity;
        }
        let at = at.normalize();
        if let Some(last) = self.last
            && dt.is_finite()
            && let Some(raw) = angular_velocity(last, at, dt)
        {
            self.velocity = self.velocity.lerp(raw, follow_factor(dt, time_constant_s));
        }
        self.last = Some(at);
        self.velocity
    }
}

#[cfg(test)]
mod tests {
    use std::f32::consts::FRAC_PI_2;

    use body_rig::math::constants::GRAVITY_MPS2;
    use jc3vr_core::game_ptr::GamePtr;

    use super::*;
    use crate::controllers::physical_hands::pickup::{HandStrength, PICKUP};

    /// Whether `hands` hands at a strength of one can lift a body of `mass_kg` against gravity.
    fn can_lift(mass_kg: f32, hands: usize) -> bool {
        let strength = hands as f32 * HandStrength::current().force_n;
        mass_kg.is_finite() && mass_kg > 0.0 && mass_kg * GRAVITY_MPS2 <= strength
    }

    #[test]
    fn a_regrip_preserves_the_palm_contact_instead_of_accepting_the_fall_as_a_new_offset() {
        let palm = pose(Vec3::new(1.0, 1.4, 0.0), Quat::from_rotation_y(0.6));
        let contact = Vec3::new(0.02, -0.03, -0.04);
        let point = palm.position + palm.orientation * contact + Vec3::NEG_Y * 0.5;
        let fallen = body(point, Quat::from_rotation_z(0.8));
        let grip = Grip::regrip(palm, fallen, point, contact);
        assert!(grip.anchor(fallen).abs_diff_eq(point, 1e-5));
        assert!(
            grip.target(palm)
                .point
                .abs_diff_eq(point + Vec3::Y * 0.5, 1e-5)
        );
        let attached_palm = grip.palm(fallen);
        assert!(
            attached_palm
                .position
                .abs_diff_eq(palm.position + Vec3::NEG_Y * 0.5, 1e-5)
        );
        assert!(grip.target(attached_palm).point.abs_diff_eq(point, 1e-5));
    }

    #[test]
    fn ragdoll_and_motorcycle_scale_loads_fit_strength_without_making_cars_liftable() {
        for mass_kg in [75.0, 200.0, 300.0] {
            assert!(can_lift(mass_kg, 1));
        }
        assert!(!can_lift(1500.0, 2));
        assert!(!can_hold(f32::INFINITY, PICKUP.get()));
        assert!(!can_lift(f32::NAN, 2));
    }

    #[test]
    fn acquisition_is_bounded_and_never_bypasses_the_hard_tear_limit() {
        let sample = StrainSample {
            anchor: Vec3::ZERO,
            target: Vec3::X * (PICKUP.get().break_distance_m + 0.1),
            velocity: Vec3::ZERO,
            hand_velocity: Vec3::ZERO,
            liftable: true,
            own_body: false,
            carrier_velocity: Vec3::ZERO,
            pull_share: 1.0,
        };
        let max_acquisition_s = PHYSICAL_HANDS.get().grasp.max_acquisition_s;
        let mut strain = Strain::acquired(11.0, 10.0, HandStrength::current().force_n);
        assert!(strain.acquisition_s <= max_acquisition_s);
        let mut torn_at = None;
        for tick in 0..100 {
            if strain.tear(&sample, 0.01, 1.0, PICKUP.get()).is_some() {
                torn_at = Some(tick as f32 * 0.01);
                break;
            }
        }
        assert!(torn_at.unwrap() <= PICKUP.get().stuck_s + max_acquisition_s);
        let mut strain = Strain::acquired(100.0, 10.0, 1.0);
        assert!(
            strain
                .tear(
                    &StrainSample {
                        target: Vec3::X * (PICKUP.get().tear_distance_m + 0.01),
                        ..sample
                    },
                    0.01,
                    1.0,
                    PICKUP.get()
                )
                .is_some()
        );
    }

    fn pose(position: Vec3, orientation: Quat) -> Pose {
        Pose {
            position,
            orientation,
        }
    }

    fn body(centre: Vec3, orientation: Quat) -> BodyPose {
        BodyPose {
            centre,
            orientation,
        }
    }

    fn reach(distance: f32, kind: TargetKind) -> Reach {
        Reach {
            object: GamePtr::new(0x1000 as *const _).unwrap(),
            body: 1,
            point: Vec3::ZERO,
            distance,
            normal: Vec3::ZERO,
            kind,
        }
    }

    #[test]
    fn the_nearest_reach_wins() {
        let near = reach(0.03, TargetKind::Weapon);
        let far = reach(0.08, TargetKind::Prop { mass_kg: 2.0 });
        assert_eq!(nearest([far, near]), Some(near));
        assert_eq!(nearest([reach(f32::NAN, TargetKind::Weapon)]), None);
        assert_eq!(nearest([]), None);
    }

    #[test]
    fn a_grip_holds_the_touched_point_where_the_hand_took_it() {
        let palm = pose(Vec3::new(1.0, 1.0, 0.0), Quat::from_rotation_y(0.3));
        let held = body(Vec3::new(1.6, 0.9, -0.2), Quat::from_rotation_x(0.5));
        let point = Vec3::new(1.05, 0.95, -0.02);
        let grip = Grip::of(palm, held, point);
        let same = grip.target(palm);
        assert!(same.point.distance(point) < 1e-5);
        assert!(grip.anchor(held).distance(point) < 1e-5);
        assert!(same.orientation.angle_between(held.orientation) < 1e-3);
        assert!(grip.centre_at(same).distance(held.centre) < 1e-5);
    }

    #[test]
    fn turning_the_wrist_swings_the_far_end_like_a_lever() {
        // A plank 1 m long held at its near end, its centre half a metre out along -Z.
        let palm = pose(Vec3::ZERO, Quat::IDENTITY);
        let plank = body(Vec3::new(0.0, 0.0, -0.5), Quat::IDENTITY);
        let grip = Grip::of(palm, plank, Vec3::new(0.0, 0.0, -0.02));
        let turned = grip.target(pose(Vec3::ZERO, Quat::from_rotation_y(FRAC_PI_2)));
        // The grab point barely moves; the centre swings round to -X.
        assert!(turned.point.length() < 0.03);
        let centre = grip.centre_at(turned);
        assert!((centre - Vec3::new(-0.5, 0.0, 0.0)).length() < 1e-4);
        assert!(
            (turned.orientation.angle_between(plank.orientation) - FRAC_PI_2).abs() < 1e-3,
            "the body turns with the hand"
        );
    }

    #[test]
    fn the_lift_follows_the_hands_strength() {
        let config = *PICKUP.get();
        let one = HandStrength::current().force_n / GRAVITY_MPS2;
        assert!(can_lift(one * 0.9, 1));
        assert!(!can_lift(one * 1.1, 1));
        assert!(can_lift(one * 1.1, 2));
        assert!(!can_lift(one, 0));
        assert!(!can_lift(f32::INFINITY, 2));
        assert!(can_hold(config.max_mass_kg, &config));
        assert!(!can_hold(config.max_mass_kg * 1.01, &config));
        // A hinged object is taken far heavier, since its hinge carries it.
        let hinged = TargetKind::Articulated { mass_kg: 0.0 };
        assert!(can_take(&hinged, config.max_mass_kg * 2.0, &config));
        assert!(!can_take(
            &hinged,
            config.max_articulated_mass_kg * 1.01,
            &config
        ));
        assert!(!can_take(
            &TargetKind::Weapon,
            config.max_mass_kg * 2.0,
            &config
        ));
    }

    const TICK: f32 = 1.0 / 30.0;

    fn sample(lag: Vec3, velocity: Vec3, liftable: bool) -> StrainSample {
        StrainSample {
            anchor: Vec3::ZERO,
            target: lag,
            velocity,
            hand_velocity: Vec3::ZERO,
            liftable,
            own_body: false,
            carrier_velocity: Vec3::ZERO,
            pull_share: 1.0,
        }
    }

    /// The ticks a hold lasts at `sample` and `time_scale`, up to `limit`.
    fn ticks_held(sample: &StrainSample, time_scale: f32, limit: usize) -> usize {
        let mut strain = Strain::default();
        (0..limit)
            .take_while(|_| {
                strain
                    .tear(sample, TICK, time_scale, PICKUP.get())
                    .is_none()
            })
            .count()
    }

    #[test]
    fn a_heavy_object_dragged_behind_the_hand_stays_held() {
        // Past the break distance, but coming toward the hand at a walk's drag.
        let lag = Vec3::new(0.0, 0.0, -(PICKUP.get().break_distance_m + 0.2));
        let dragged = sample(lag, lag.normalize() * 0.8, true);
        assert_eq!(ticks_held(&dragged, 1.0, 300), 300);
    }

    #[test]
    fn a_caught_grab_point_is_torn_away_after_the_stuck_time() {
        let lag = Vec3::new(PICKUP.get().break_distance_m + 0.1, 0.0, 0.0);
        let caught = sample(lag, Vec3::ZERO, true);
        let ticks = ticks_held(&caught, 1.0, 300);
        let expected = (PICKUP.get().stuck_s / TICK).ceil() as usize;
        assert!(ticks.abs_diff(expected) <= 1, "{ticks} vs {expected}");
        // Moving away from the hand is no better than standing still.
        let pulled_away = sample(lag, -lag.normalize(), true);
        assert!(ticks_held(&pulled_away, 1.0, 300).abs_diff(expected) <= 1);
        // Inside the break distance nothing is caught, however still.
        let near = sample(
            lag.normalize() * PICKUP.get().break_distance_m * 0.9,
            Vec3::ZERO,
            true,
        );
        assert_eq!(ticks_held(&near, 1.0, 300), 300);
    }

    #[test]
    fn a_grab_point_held_back_by_the_players_own_body_is_not_caught() {
        let lag = Vec3::new(PICKUP.get().break_distance_m + 0.1, 0.0, 0.0);
        let resting = StrainSample {
            own_body: true,
            ..sample(lag, Vec3::ZERO, true)
        };
        assert_eq!(ticks_held(&resting, 1.0, 300), 300);
        // The time it spends against the body does not count toward a snag once it leaves.
        let caught = sample(lag, Vec3::ZERO, true);
        let mut strain = Strain::default();
        for _ in 0..((PICKUP.get().stuck_s / TICK) as usize - 2) {
            assert!(strain.tear(&caught, TICK, 1.0, PICKUP.get()).is_none());
        }
        assert!(strain.tear(&resting, TICK, 1.0, PICKUP.get()).is_none());
        for _ in 0..((PICKUP.get().stuck_s / TICK) as usize - 2) {
            assert!(strain.tear(&caught, TICK, 1.0, PICKUP.get()).is_none());
        }
        // Past the tear distance it is still torn at once.
        let far = StrainSample {
            target: Vec3::X * (PICKUP.get().tear_distance_m + 0.05),
            ..resting
        };
        assert_eq!(ticks_held(&far, 1.0, 10), 0);
    }

    #[test]
    fn following_again_restarts_the_stuck_time() {
        let lag = Vec3::new(PICKUP.get().break_distance_m + 0.1, 0.0, 0.0);
        let caught = sample(lag, Vec3::ZERO, true);
        let following = sample(lag, lag.normalize(), true);
        let mut strain = Strain::default();
        for _ in 0..200 {
            for _ in 0..((PICKUP.get().stuck_s / TICK) as usize - 2) {
                assert!(strain.tear(&caught, TICK, 1.0, PICKUP.get()).is_none());
            }
            assert!(strain.tear(&following, TICK, 1.0, PICKUP.get()).is_none());
        }
    }

    #[test]
    fn following_is_judged_against_the_hands_motion() {
        // A door held while riding a car at 40 m/s: the hand and the door both move fast across
        // the lag's line, and the door closes on the hand at half a metre a second.
        let lag = Vec3::new(PICKUP.get().break_distance_m + 0.2, 0.0, 0.0);
        let ride = Vec3::new(-40.0, 0.0, 15.0);
        let riding = StrainSample {
            velocity: ride + lag.normalize() * 0.5,
            hand_velocity: ride,
            carrier_velocity: ride,
            ..sample(lag, Vec3::ZERO, true)
        };
        assert_eq!(ticks_held(&riding, 1.0, 300), 300);
        // Moving with the hand and the car at the same speed, it is neither closing on the hand
        // nor moving toward it: caught, as a door at its hinge's stop is.
        let caught = StrainSample {
            velocity: ride,
            ..riding
        };
        let expected = (PICKUP.get().stuck_s / TICK).ceil() as usize;
        assert!(ticks_held(&caught, 1.0, 300).abs_diff(expected) <= 1);
    }

    #[test]
    fn a_heavy_object_the_hand_outruns_stays_held_while_it_still_moves_toward_the_hand() {
        let config = PICKUP.get();
        let lag = Vec3::new(config.break_distance_m + 0.1, 0.0, 0.0);
        let toward = lag.normalize();
        // The hand pulls away faster than the object follows, so it falls further behind, but it
        // moves toward the hand: its weight slows it, and the pull is still overcoming it.
        let heavy = StrainSample {
            velocity: toward * 0.5,
            hand_velocity: toward * 1.5,
            ..sample(lag, Vec3::ZERO, true)
        };
        assert_eq!(ticks_held(&heavy, 1.0, 300), 300);
        // The same on a platform that carries the player: what counts is its motion in the
        // platform's frame.
        let ride = Vec3::new(12.0, 0.0, -30.0);
        let riding = StrainSample {
            velocity: heavy.velocity + ride,
            hand_velocity: heavy.hand_velocity + ride,
            carrier_velocity: ride,
            ..heavy
        };
        assert_eq!(ticks_held(&riding, 1.0, 300), 300);
        // Not moving toward the hand at all while it pulls away, the object is caught.
        let caught = StrainSample {
            velocity: Vec3::ZERO,
            ..heavy
        };
        let expected = (config.stuck_s / TICK).ceil() as usize;
        assert!(ticks_held(&caught, 1.0, 300).abs_diff(expected) <= 1);
        // Yielding again restarts the stuck time, as following again does.
        let mut strain = Strain::default();
        for _ in 0..200 {
            for _ in 0..((config.stuck_s / TICK) as usize - 2) {
                assert!(strain.tear(&caught, TICK, 1.0, config).is_none());
            }
            assert!(strain.tear(&heavy, TICK, 1.0, config).is_none());
        }
        // Yielding does not keep a hold past the tear distance.
        let far = StrainSample {
            target: Vec3::X * (config.tear_distance_m + 0.05),
            ..heavy
        };
        assert_eq!(ticks_held(&far, 1.0, 10), 0);
    }

    #[test]
    fn a_tear_says_which_rule_tore_it_and_what_it_measured() {
        let config = PICKUP.get();
        let lag = Vec3::new(config.break_distance_m + 0.1, 0.0, 0.0);
        let falling_behind = StrainSample {
            hand_velocity: lag.normalize() * 0.3,
            ..sample(lag, Vec3::ZERO, true)
        };
        let mut strain = Strain::default();
        let tear = (0..300)
            .find_map(|_| strain.tear(&falling_behind, TICK, 1.0, config))
            .unwrap();
        assert_eq!(tear.rule, TearRule::Caught);
        assert!((tear.lag_m - lag.length()).abs() < 1e-5, "{tear:?}");
        assert!((tear.approach_mps + 0.3).abs() < 1e-5, "{tear:?}");
        assert_eq!(tear.yield_mps, 0.0);
        assert!(tear.stuck_s >= config.stuck_s, "{tear:?}");
        assert_eq!(tear.pull_share, 1.0);
        assert!(tear.liftable);
        // Too far, across the ground for what the hands cannot lift.
        let dragged = Vec3::new(config.tear_distance_m + 0.2, 0.5, 0.0);
        let mut strain = Strain::default();
        let far = strain
            .tear(&sample(dragged, Vec3::ZERO, false), TICK, 1.0, config)
            .unwrap();
        assert_eq!(far.rule, TearRule::TooFar);
        assert!((far.lag_m - dragged.x).abs() < 1e-5, "{far:?}");
        assert!(!far.liftable);
    }

    #[test]
    fn past_the_tear_distance_the_hold_is_torn_at_once() {
        let far = Vec3::new(0.0, 0.0, PICKUP.get().tear_distance_m + 0.05);
        assert_eq!(ticks_held(&sample(far, far.normalize(), true), 1.0, 10), 0);
        assert_eq!(ticks_held(&sample(Vec3::NAN, Vec3::ZERO, true), 1.0, 10), 0);
    }

    #[test]
    fn an_object_too_heavy_to_lift_sags_without_being_torn() {
        // Hanging well below the hand, still, with its weight on the ground.
        let sag = Vec3::new(0.0, PICKUP.get().tear_distance_m + 0.3, 0.0);
        assert_eq!(ticks_held(&sample(sag, Vec3::ZERO, false), 1.0, 300), 300);
        // The same lag on one the hands can lift is a snag.
        assert_eq!(ticks_held(&sample(sag, Vec3::ZERO, true), 1.0, 300), 0);
        // Its drag across the ground still counts.
        let snagged = Vec3::new(PICKUP.get().break_distance_m + 0.1, 0.8, 0.0);
        assert!(ticks_held(&sample(snagged, Vec3::ZERO, false), 1.0, 300) < 300);
    }

    #[test]
    fn the_stuck_time_and_the_follow_run_in_real_time() {
        let lag = Vec3::new(PICKUP.get().break_distance_m + 0.1, 0.0, 0.0);
        let caught = sample(lag, Vec3::ZERO, true);
        let full = ticks_held(&caught, 1.0, 300);
        let slow = ticks_held(&caught, 0.5, 300);
        assert!(slow.abs_diff(full / 2) <= 1, "{slow} vs {full}");
        // A grab point following at the real-time threshold in game time is, at half speed,
        // following at half of it in real time.
        let creeping = sample(
            lag,
            lag.normalize() * PICKUP.get().stuck_speed_mps * 1.5,
            true,
        );
        assert_eq!(ticks_held(&creeping, 1.0, 300), 300);
        assert!(ticks_held(&creeping, 0.5, 300) < 300);
    }

    #[test]
    fn the_trackers_follow_a_steady_motion() {
        let mut tracker = VelocityTracker::new();
        let mut spin = AngularTracker::new();
        let dt = 1.0 / 60.0;
        let mut velocity = Vec3::ZERO;
        let mut angular = Vec3::ZERO;
        for i in 0..120 {
            let t = dt * i as f32;
            velocity = tracker.update(Vec3::new(2.0 * t, 0.0, 0.0), dt, 0.03);
            angular = spin.update(Quat::from_rotation_y(1.5 * t), dt, 0.03);
        }
        assert!((velocity - Vec3::new(2.0, 0.0, 0.0)).length() < 1e-3);
        assert!((angular - Vec3::new(0.0, 1.5, 0.0)).length() < 1e-3);
        tracker.reset();
        assert_eq!(tracker, VelocityTracker::new());
        // The first sample after a reset has nothing to difference against.
        assert_eq!(tracker.update(Vec3::splat(5.0), dt, 0.03), Vec3::ZERO);
    }

    #[test]
    fn a_palm_carries_its_points_round() {
        let palm = PalmMotion {
            pose: pose(Vec3::ZERO, Quat::IDENTITY),
            velocity: Vec3::X,
            angular_velocity: Vec3::new(0.0, 2.0, 0.0),
        };
        // A point 0.5 m along -Z is swung toward -X by the turn, cancelling the palm's own +X.
        let v = palm.point_velocity(Vec3::new(0.0, 0.0, -0.5));
        assert!(v.length() < 1e-5);
    }

    fn rest() -> RestTuning {
        RestTuning {
            lag_from_m: 0.02,
            lag_full_m: 0.06,
            clearance_m: 0.005,
        }
    }

    #[test]
    fn a_hand_on_a_body_that_cannot_follow_rests_on_its_surface_instead_of_in_it() {
        // A lid's top, normal up, grabbed by a palm laid on it.
        let lid = body(Vec3::new(0.0, 1.0, 0.0), Quat::IDENTITY);
        let palm = pose(Vec3::new(0.0, 1.0, 0.0), Quat::IDENTITY);
        let grab = Vec3::new(0.0, 1.0, 0.0);
        let grip = Grip::of(palm, lid, grab).on_surface(Vec3::Y, lid);
        let half = Vec3::new(0.045, 0.02, 0.05);
        // The controller then sinks 0.3 m below the grab point while the lid stays: the palm is
        // drawn lifted from there onto the surface, its box clear of it.
        let sunk = pose(Vec3::new(0.0, 0.7, 0.0), Quat::IDENTITY);
        let shift = grip.rest_shift(lid, sunk, half, 0.3, &rest());
        let drawn = sunk.position + shift;
        assert!((drawn.y - (1.0 + 0.02 + 0.005)).abs() < 1e-4, "{drawn}");
        // The hand's sideways position is the grab point's, unchanged.
        assert!(drawn.x.abs() < 1e-5 && drawn.z.abs() < 1e-5);
        // A grip with no normal is only put on the body.
        let bare = Grip::of(palm, lid, grab);
        let bare_shift = bare.rest_shift(lid, sunk, half, 0.3, &rest());
        assert!(bare_shift.abs_diff_eq(grab - bare.target(sunk).point, 1e-5));
    }

    #[test]
    fn a_hold_that_follows_the_hand_is_drawn_where_the_controller_is() {
        let lid = body(Vec3::new(0.0, 1.0, 0.0), Quat::IDENTITY);
        let palm = pose(Vec3::new(0.0, 1.0, 0.0), Quat::IDENTITY);
        let grip = Grip::of(palm, lid, Vec3::new(0.0, 1.0, 0.0)).on_surface(Vec3::Y, lid);
        let half = Vec3::new(0.045, 0.02, 0.05);
        // The grab point is where the hand has it: no lag, so no lift, however low the palm's box
        // sits on the surface.
        assert!(grip.rest_shift(lid, palm, half, 0.0, &rest()).length() < 1e-5);
        // Part way through the blend the lift is part of what the palm is short of.
        let part = grip.rest_shift(lid, palm, half, 0.04, &rest());
        assert!((part.y - 0.5 * 0.025).abs() < 1e-5, "{part}");
        // The body turning takes the normal with it: the lid turned over, the lift is downward.
        let turned = body(
            Vec3::new(0.0, 1.0, 0.0),
            Quat::from_rotation_x(std::f32::consts::PI),
        );
        let down = grip.rest_shift(turned, palm, half, 0.3, &rest());
        assert!(down.y < 0.0, "{down}");
        // A lag that is not a number draws no lift.
        assert!(grip.rest_shift(lid, palm, half, f32::NAN, &rest()).length() < 1e-5);
    }
}
