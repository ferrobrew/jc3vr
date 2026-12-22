//! What a deliberate throw is aimed at, and the arc that reaches it, pure.
//!
//! A throw in VR falls short of what the player means to hit and strays from it: the hand feels no
//! weight to throw against, and an arm crossing the body carries the throw to one side. So a throw
//! made toward what the player was looking at leaves on the ballistic arc that reaches it, within a
//! bound on the speed, and then flies as anything thrown does: nothing bends it in flight.
//!
//! The look is the head's from before the swing ([`GazeTrail`]), because the head tips up and turns
//! as the arm comes over. The head only points near what the eyes are on, so the look is searched as
//! a fan of rays round its axis ([`fan`]) for the nearest thing standing up from the ground, and the
//! ground under the axis itself is the target when nothing does ([`choose`]).
//!
//! The arc ([`reach`]) is the one nearest the throw the hand made: of all the times the throw could
//! take to the target, the one whose velocity differs least from the hand's own. How much of the
//! change is made ([`Aimed::strength`]) falls off with a gentle throw, with a throw off to the side
//! of the target, and with a distant target, so a throw away from what the player looks at is left
//! alone.

use std::{collections::VecDeque, f32::consts::FRAC_PI_4, time::Instant};

use body_rig::math::constants::GRAVITY_MPS2;
use glam::Vec3;

use crate::controllers::{aim::ray::Ray, physics::tuning::ThrowAim};

/// Where the head has pointed, world space, over the last moment.
#[derive(Debug, Clone, Default)]
pub(super) struct GazeTrail {
    looks: VecDeque<(Instant, Vec3)>,
}

impl GazeTrail {
    pub(super) const fn new() -> Self {
        Self {
            looks: VecDeque::new(),
        }
    }

    /// Forget the trail: the player was moved, and looks at something else.
    pub(super) fn clear(&mut self) {
        self.looks.clear();
    }

    /// Note that the head points along `direction` at `now`, and forget the looks further back than
    /// `keep_s` needs.
    pub(super) fn note(&mut self, now: Instant, direction: Vec3, keep_s: f32) {
        let age = |at: Instant| now.saturating_duration_since(at).as_secs_f32();
        // One look at or past the horizon stays, so that a look `keep_s` back always has one.
        while self.looks.get(1).is_some_and(|(at, _)| age(*at) >= keep_s) {
            self.looks.pop_front();
        }
        if let Some(direction) = direction.try_normalize() {
            self.looks.push_back((now, direction));
        }
    }

    /// Where the head pointed `before_s` before `now`: the latest look at least that old, or the
    /// oldest there is. `None` without one, or when the latest is older than that itself, since the
    /// trail has then stopped.
    pub(super) fn before(&self, now: Instant, before_s: f32) -> Option<Vec3> {
        let age = |at: Instant| now.saturating_duration_since(at).as_secs_f32();
        self.looks
            .back()
            .filter(|(at, _)| age(*at) < before_s.max(MIN_TRAIL_S))?;
        self.looks
            .iter()
            .rev()
            .find(|(at, _)| age(*at) >= before_s)
            .or_else(|| self.looks.front())
            .map(|(_, direction)| *direction)
    }
}

/// The least age, seconds, at which the latest look counts as the trail having stopped. A numerical
/// floor for a tuning that reads the look at the release itself.
const MIN_TRAIL_S: f32 = 0.1;

/// A throw as the hand made it. Velocities are world space, per game second unless they say
/// otherwise.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(super) struct Throw {
    /// Where the object leaves the hand.
    pub(super) from: Vec3,
    /// The grip's own velocity, per real second: which way, and how hard, the player threw.
    pub(super) grip_mps: Vec3,
    /// The hand's share of what the object would leave with.
    pub(super) share: Vec3,
    /// The player's own movement, which the object carries besides.
    pub(super) inherited: Vec3,
    /// The fastest the hand's share may be made.
    pub(super) limit: f32,
    /// How much of a throw it is, from a toss at zero to a full throw at one
    /// ([`ThrowAssist::effort`](crate::controllers::physics::tuning::ThrowAssist::effort)).
    pub(super) effort: f32,
}

/// What a ray of the fan met.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(super) struct Seen {
    pub(super) point: Vec3,
    pub(super) normal: Vec3,
}

/// What a throw is aimed at, and how it gets there.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(super) struct Aimed {
    pub(super) point: Vec3,
    /// Whether the target stands up from the ground, rather than being the ground.
    pub(super) upright: bool,
    /// The share of the change to the aimed arc that is made, `0..=1`.
    pub(super) strength: f32,
    /// The hand's share that reaches the target, or gets nearest within the limit.
    share: Vec3,
    /// How far from the target that passes, metres.
    pub(super) miss_m: f32,
}

impl Aimed {
    /// The hand's share `throw` leaves with.
    pub(super) fn share_of(&self, throw: &Throw) -> Vec3 {
        throw.share.lerp(self.share, self.strength)
    }
}

/// The rays the look along `gaze` from `eye` is searched with, each with how far off the look it is
/// weighed as being, degrees: below it counts for less, since the eyes drop to something near the
/// ground before the head does. They start past the hands and what they hold.
pub(super) fn fan(eye: Vec3, gaze: Vec3, tuning: &ThrowAim) -> Vec<(Ray, f32)> {
    let Some(gaze) = gaze.try_normalize() else {
        return Vec::new();
    };
    let (yaw, pitch) = (gaze.x.atan2(-gaze.z), gaze.y.clamp(-1.0, 1.0).asin());
    let step = tuning.fan_step_deg.max(0.5);
    let steps = |deg: f32| (deg.max(0.0) / step).floor() as i32;
    let side = steps(tuning.fan_side_deg);
    let mut rays = Vec::new();
    for row in -steps(tuning.fan_down_deg)..=steps(tuning.fan_up_deg) {
        for column in -side..=side {
            let (across, up) = (column as f32 * step, row as f32 * step);
            let (yaw, pitch) = (yaw + across.to_radians(), pitch + up.to_radians());
            let level = pitch.cos();
            let direction = Vec3::new(yaw.sin() * level, pitch.sin(), -yaw.cos() * level);
            let up = if up < 0.0 {
                up * tuning.below_share
            } else {
                up
            };
            if let Some(ray) = Ray::new(eye + direction * tuning.look_from_m, direction) {
                rays.push((ray, across.hypot(up)));
            }
        }
    }
    rays
}

/// What `throw` is aimed at: of what the look along `gaze` from `eye` meets, whichever is nearest
/// the look, near the way the hand threw, and within the throw's reach. `cast` returns what a ray
/// meets within a distance. `None` when nothing in the look is a target for this throw.
pub(super) fn choose(
    throw: &Throw,
    eye: Vec3,
    gaze: Vec3,
    tuning: &ThrowAim,
    mut cast: impl FnMut(&Ray, f32) -> Option<Seen>,
) -> Option<Aimed> {
    if throw.effort <= 0.0 || !throw.share.is_finite() || !throw.inherited.is_finite() {
        return None;
    }
    let length = tuning.far_none_m + eye.distance(throw.from);
    let mut best: Option<(f32, Aimed)> = None;
    for (ray, off_deg) in fan(eye, gaze, tuning) {
        let Some(seen) = cast(&ray, length) else {
            continue;
        };
        let upright = seen.normal.y.abs() <= tuning.upright_max_normal_y;
        // The ground is a target only where the look itself meets it.
        if !upright && off_deg > 0.0 {
            continue;
        }
        let to = seen.point - throw.from;
        let distance = to.length();
        if !(distance.is_finite() && distance >= tuning.near_m) {
            continue;
        }
        let aside_deg = aside(throw.grip_mps, to).to_degrees();
        let strength = throw.effort * tuning.toward(aside_deg) * tuning.near(distance);
        if strength <= 0.0 {
            continue;
        }
        let Some((share, miss_m)) = reach(throw, to) else {
            continue;
        };
        let off = if upright { off_deg } else { tuning.ground_deg };
        let cost = off + aside_deg * tuning.aside_share + miss_m * tuning.miss_deg_per_m;
        if best.is_none_or(|(least, _)| cost < least) {
            best = Some((
                cost,
                Aimed {
                    point: seen.point,
                    upright,
                    strength,
                    share,
                    miss_m,
                },
            ));
        }
    }
    best.map(|(_, aimed)| aimed)
}

/// How far a throw along `thrown` is from the ways a throw could be made at a target `to` away,
/// radians: any elevation from straight at it up to the lob that carries furthest toward it, on the
/// target's own heading.
fn aside(thrown: Vec3, to: Vec3) -> f32 {
    let (Some(thrown), Some(straight)) = (thrown.try_normalize(), to.try_normalize()) else {
        return std::f32::consts::PI;
    };
    let Some(heading) = to.with_y(0.0).try_normalize() else {
        return thrown.angle_between(straight);
    };
    let low = straight.y.clamp(-1.0, 1.0).asin();
    let high = FRAC_PI_4 + low * 0.5;
    let elevation = thrown.y.clamp(-1.0, 1.0).asin().clamp(low, high);
    thrown.angle_between(heading * elevation.cos() + Vec3::Y * elevation.sin())
}

/// The hand's share nearest `throw`'s own that carries the object to a place `to` from where it
/// leaves the hand, under gravity and with the player's movement, and how far off that place it
/// passes, metres: zero within the throw's limit, and otherwise as near as the limit allows.
fn reach(throw: &Throw, to: Vec3) -> Option<(Vec3, f32)> {
    let ratio = (LONGEST_S / SHORTEST_S).powf(1.0 / (FLIGHTS - 1) as f32);
    (0..FLIGHTS)
        .map(|k| SHORTEST_S * ratio.powi(k as i32))
        .map(|time| {
            let exact = to / time + Vec3::Y * (0.5 * GRAVITY_MPS2 * time) - throw.inherited;
            let share = exact.clamp_length_max(throw.limit.max(0.0));
            let miss = share.distance(exact) * time;
            (
                share,
                miss,
                miss * MISS_WEIGHT + share.distance(throw.share),
            )
        })
        .filter(|(share, miss, _)| share.is_finite() && miss.is_finite())
        .min_by(|a, b| a.2.total_cmp(&b.2))
        .map(|(share, miss, _)| (share, miss))
}

/// The flights [`reach`] looks among, seconds, and how many: a numerical search, close enough that
/// neighbours differ by three hundredths of a flight.
const SHORTEST_S: f32 = 0.08;
const LONGEST_S: f32 = 4.0;
const FLIGHTS: usize = 128;

/// How many metres per second of change to the throw a metre's miss is worth: enough that a target
/// within the limit is reached rather than nearly reached.
const MISS_WEIGHT: f32 = 50.0;

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::controllers::physics::tuning::PHYSICS;

    fn tuning() -> &'static ThrowAim {
        &PHYSICS.get().release.aim
    }

    /// A direction at `heading` degrees right of -Z and `elevation` degrees up.
    fn direction(heading: f32, elevation: f32) -> Vec3 {
        let (heading, elevation) = (heading.to_radians(), elevation.to_radians());
        Vec3::new(
            heading.sin() * elevation.cos(),
            elevation.sin(),
            -heading.cos() * elevation.cos(),
        )
    }

    /// A throw from the hand at `grip_mps`, helped along by the plain assist, from a standing player
    /// whose hand is at `from`.
    fn throw(from: Vec3, grip_mps: Vec3) -> Throw {
        let release = &PHYSICS.get().release;
        let speed = grip_mps.length();
        Throw {
            from,
            grip_mps,
            share: grip_mps * release.assist.factor(speed),
            inherited: Vec3::ZERO,
            limit: speed * release.aim.gain,
            effort: release.assist.effort(speed),
        }
    }

    /// Where an object leaving `from` at `velocity` comes down to the height `y`.
    fn lands(from: Vec3, velocity: Vec3, y: f32) -> Vec3 {
        let drop = from.y - y;
        let time =
            (velocity.y + (velocity.y.powi(2) + 2.0 * GRAVITY_MPS2 * drop).sqrt()) / GRAVITY_MPS2;
        from + velocity * time - Vec3::Y * (0.5 * GRAVITY_MPS2 * time * time)
    }

    const EYE: Vec3 = Vec3::new(0.0, 1.7, 0.0);
    const HAND: Vec3 = Vec3::new(0.25, 1.6, -0.3);

    /// Level ground at `y = 0`, and a barrel-sized box, 0.7 m across and 1 m high, centred on
    /// `barrel` at its foot.
    fn yard(barrel: Option<Vec3>) -> impl FnMut(&Ray, f32) -> Option<Seen> {
        move |ray, length| {
            let ground = (ray.direction.y < 0.0).then(|| {
                let along = -ray.origin.y / ray.direction.y;
                (along, Vec3::Y)
            });
            let side = barrel.and_then(|at| {
                // The face toward the player, square to the line to it.
                let normal = (EYE - at).with_y(0.0).normalize();
                let face = at + normal * 0.35;
                let along = (face - ray.origin).dot(normal) / ray.direction.dot(normal);
                let hit = ray.at(along) - face;
                (along > 0.0 && (0.0..=1.0).contains(&hit.y) && hit.with_y(0.0).length() <= 0.35)
                    .then_some((along, normal))
            });
            [ground, side]
                .into_iter()
                .flatten()
                .filter(|(along, _)| *along <= length)
                .min_by(|a, b| a.0.total_cmp(&b.0))
                .map(|(along, normal)| Seen {
                    point: ray.at(along),
                    normal,
                })
        }
    }

    #[test]
    fn an_honest_throw_at_a_barrel_five_to_twelve_metres_off_lands_on_it() {
        for distance in [5.0, 6.0, 8.0, 10.0, 12.0] {
            let barrel = Vec3::new(0.0, 0.0, -distance);
            // The head points nine degrees over the barrel, as it did before the take's throw at
            // 713.7, and the hand throws flat and to the left of it.
            let to_barrel = (barrel + Vec3::Y * 0.5 - EYE).normalize();
            let gaze = direction(-3.0, to_barrel.y.asin().to_degrees() + 9.0);
            let made = throw(HAND, direction(-12.0, 3.0) * 5.5);
            let aimed = choose(&made, EYE, gaze, tuning(), yard(Some(barrel)))
                .unwrap_or_else(|| panic!("{distance} m: the barrel is a target"));
            assert!(aimed.upright, "{distance} m");
            let leaves = aimed.share_of(&made);
            assert!(leaves.length() <= made.limit + 1e-3);
            let at = lands(HAND, leaves, aimed.point.y);
            let off = (at - aimed.point).length();
            assert!(off < 1.0, "{distance} m: passes {off} m from the aim point");
            // Without the help it falls well short.
            let plain = lands(HAND, made.share, aimed.point.y);
            assert!(
                (plain - aimed.point).length() > off,
                "{distance} m: the help must help"
            );
        }
    }

    #[test]
    fn a_throw_away_from_the_look_is_left_alone() {
        let barrel = Vec3::new(0.0, 0.0, -8.0);
        let gaze = (barrel + Vec3::Y * 0.5 - EYE).normalize();
        for (what, thrown) in [
            ("to the side", direction(70.0, 5.0)),
            ("behind", direction(180.0, 5.0)),
            ("straight up", direction(0.0, 88.0)),
            ("at the feet", direction(0.0, -80.0)),
        ] {
            let made = throw(HAND, thrown * 5.5);
            assert_eq!(
                choose(&made, EYE, gaze, tuning(), yard(Some(barrel))),
                None,
                "{what}"
            );
        }
    }

    #[test]
    fn a_toss_a_near_thing_and_a_distant_one_are_no_targets() {
        let gaze = direction(0.0, -8.0);
        let toss = throw(HAND, direction(0.0, 10.0) * 2.0);
        let hard = throw(HAND, direction(0.0, 10.0) * 5.5);
        let at = |distance: f32| yard(Some(Vec3::new(0.0, 0.0, -distance)));
        assert_eq!(choose(&toss, EYE, gaze, tuning(), at(8.0)), None);
        // What is within the arm's reach is what the hand held, or the wall beside the player.
        let near = |ray: &Ray, _: f32| {
            Some(Seen {
                point: ray.at(1.5),
                normal: Vec3::Z,
            })
        };
        assert_eq!(choose(&hard, EYE, gaze, tuning(), near), None);
        assert_eq!(
            choose(&hard, EYE, direction(0.0, 0.5), tuning(), at(30.0)),
            None
        );
        // Open sky.
        assert_eq!(
            choose(&hard, EYE, direction(0.0, 40.0), tuning(), |_, _| None),
            None
        );
    }

    #[test]
    fn a_look_at_bare_ground_is_thrown_at() {
        // A spot on the ground 7 m off, with nothing standing near it.
        let spot = Vec3::new(0.0, 0.0, -7.0);
        let made = throw(HAND, direction(-10.0, 5.0) * 5.5);
        let aimed = choose(&made, EYE, (spot - EYE).normalize(), tuning(), yard(None))
            .expect("the spot is a target");
        assert!(!aimed.upright);
        assert!(aimed.point.distance(spot) < 0.05, "{}", aimed.point);
        let at = lands(HAND, aimed.share_of(&made), 0.0);
        assert!(at.distance(spot) < 1.0, "{at}");
    }

    #[test]
    fn a_target_past_the_limit_is_come_nearer_to_within_it() {
        let made = throw(HAND, direction(0.0, 0.0) * 4.0);
        let to = Vec3::new(0.0, -1.0, -14.0);
        let (share, miss) = reach(&made, to).unwrap();
        assert!(share.length() <= made.limit + 1e-3);
        assert!(miss > 0.5);
        let plain = lands(HAND, made.share, 0.6);
        let helped = lands(HAND, share, 0.6);
        assert!(helped.z < plain.z - 1.0, "{helped} against {plain}");
    }

    #[test]
    fn the_players_own_movement_is_allowed_for() {
        // Walking to the right at 3 m/s: the throw still comes down on the target.
        let made = Throw {
            inherited: Vec3::X * 3.0,
            ..throw(HAND, direction(0.0, 5.0) * 6.0)
        };
        let to = Vec3::new(0.0, -1.0, -7.0);
        let (share, miss) = reach(&made, to).unwrap();
        assert!(miss < 1e-3);
        let at = lands(HAND, share + made.inherited, HAND.y + to.y);
        assert!(at.distance(HAND + to) < 0.05, "{at}");
    }

    #[test]
    fn a_direct_throw_that_would_reach_is_barely_changed() {
        let to = Vec3::new(0.0, -1.0, -5.0);
        let made = throw(HAND, direction(0.0, 5.0) * 6.0);
        let time = 5.0 / made.share.with_y(0.0).length();
        let on_target = Throw {
            share: to / time + Vec3::Y * (0.5 * GRAVITY_MPS2 * time),
            ..made
        };
        let (share, _) = reach(&on_target, to).unwrap();
        assert!(share.distance(on_target.share) < 0.15);
    }

    #[test]
    fn the_look_is_the_one_from_before_the_swing() {
        let mut trail = GazeTrail::new();
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        // Steady on the target, then tipping up through the swing.
        for k in 0..60_u64 {
            let ms = k * 13;
            let pitch = if ms < 500 {
                -15.0
            } else {
                (ms - 500) as f32 * 0.07 - 15.0
            };
            trail.note(at(ms), direction(0.0, pitch), 0.3);
        }
        let release = at(59 * 13);
        let look = trail.before(release, 0.3).unwrap();
        assert!((look.y.asin().to_degrees() + 15.0).abs() < 0.1, "{look}");
        let now = trail.before(release, 0.0).unwrap();
        assert!(now.y > look.y + 0.2);
        // A trail that stopped long ago says nothing.
        assert_eq!(trail.before(release + Duration::from_secs(2), 0.3), None);
        trail.clear();
        assert_eq!(trail.before(release, 0.3), None);
    }
}
