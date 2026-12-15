//! The swing's redirect at the lock, and the swing's facing. Pure.
//!
//! A reel carries the character straight at the hook, so at the lock nearly all of its speed runs
//! along the line and almost none across it. Left alone, it would coast in until its approach
//! ends and only then swing, and the small speed across the line would pick the swing's plane.
//! The lock instead turns the rush into an arc under the hook in the direction of travel
//! ([`Redirect`]):
//!
//! - The swing's plane holds the heading and gravity. The heading is the rush's level direction,
//!   or, for a rush straight up or down, the character's own facing.
//! - Each tick the velocity, measured against the hook's motion, turns toward the plane's tangent.
//!   The tangent's orientation stays fixed through the turn so it does not reverse when the rider
//!   crosses the hook's height. Close to the hook, the turn has less time to close in.
//! - The redirect sets the speed until the turn ends. It preserves the incoming speed where the
//!   line can support it and blends to a lower speed on tighter arcs.
//!
//! While the swing holds, the character faces its heading, leaning with a share of the line's
//! tilt in the swing's plane ([`swing_facing`]): mostly upright, pitched a little with the swing.

use body_rig::math::constants::GRAVITY_MPS2;
use glam::{Quat, Vec3};

/// The plan of a redirect: the swing's heading, and how fast the velocity turns and its speed
/// changes.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(crate) struct Redirect {
    /// The swing's level heading: with gravity, the swing's plane.
    pub(crate) heading: Vec3,
    /// The fixed orientation of the tangent in the swing plane.
    normal: Vec3,
    /// The speed at the lock, and the speed the arc keeps, metres per second.
    pub(crate) from_mps: f32,
    pub(crate) to_mps: f32,
    /// How long the turn lasts, and how long it has run, seconds.
    pub(crate) duration_s: f32,
    elapsed_s: f32,
    /// The angle the velocity turns through, radians.
    pub(crate) turn_rad: f32,
    /// The arc's radius the plan expects the turn to end on, metres.
    pub(crate) radius_m: f32,
}

/// What a redirect is planned from.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(crate) struct RedirectInput {
    /// The rider's offset from the hook, and its velocity against the hook's.
    pub(crate) offset: Vec3,
    pub(crate) velocity: Vec3,
    /// The character's level facing, the heading of a rush with no level direction.
    pub(crate) facing: Vec3,
    /// The redirect's tuned length, seconds.
    pub(crate) duration_s: f32,
    /// How much of the rush's speed must run level for its level direction to be the heading.
    pub(crate) level_min: f32,
    /// The minimum planned radius of the arc, in metres.
    pub(crate) min_radius_m: f32,
    /// The acceleration across the line that it supports, in metres per second squared.
    pub(crate) bearable_mps2: f32,
    /// The duration of the first tick of the redirect, in seconds.
    pub(crate) dt: f32,
}

/// What a tick of the redirect gives.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(crate) struct RedirectStep {
    /// The velocity against the hook's.
    pub(crate) velocity: Vec3,
    /// Whether the turn is done: the swing takes over.
    pub(crate) done: bool,
}

impl Redirect {
    /// Plan the redirect of a rush, or `None` for one with no heading or no arc to turn onto.
    pub(crate) fn plan(input: &RedirectInput) -> Option<Self> {
        let speed = input.velocity.length();
        let distance = input.offset.length();
        if !(speed.is_finite()
            && speed > 0.0
            && distance.is_finite()
            && distance > input.min_radius_m)
        {
            return None;
        }
        let heading = swing_heading(input.velocity, input.facing, input.level_min)?;
        let normal = arc_normal(input.offset, heading)?;
        let tangent = normal.cross(input.offset).try_normalize()?;
        let turn_rad = input.velocity.angle_between(tangent);
        // A right-angle turn at constant speed covers this fraction of the full travel toward
        // the hook. The estimate leaves room for the line to support the resulting swing.
        let closing = (-input.velocity.dot(input.offset / distance)).max(0.0);
        let inward_mps = closing * std::f32::consts::FRAC_2_PI;
        let room = distance - input.min_radius_m;
        let duration_s = input.duration_s.min(room / inward_mps);
        if duration_s <= input.dt {
            return None;
        }
        let radius_m = distance - inward_mps * duration_s;
        let to_mps = if input.bearable_mps2 > 0.0 {
            speed.min((input.bearable_mps2 * radius_m).sqrt())
        } else {
            speed
        };
        Some(Self {
            heading,
            normal,
            from_mps: speed,
            to_mps,
            duration_s,
            elapsed_s: 0.0,
            turn_rad,
            radius_m,
        })
    }

    /// Advance the redirect by `dt` seconds for a rider at `offset` from the hook moving at
    /// `velocity` against it. `None` once the rider has left the swing's plane for its side,
    /// where the plane has no arc: the turn ends where it is.
    pub(crate) fn step(&mut self, offset: Vec3, velocity: Vec3, dt: f32) -> Option<RedirectStep> {
        let tangent = self.normal.cross(offset).try_normalize()?;
        let remaining_s = self.duration_s - self.elapsed_s;
        self.elapsed_s += dt;
        let progress = (self.elapsed_s / self.duration_s).min(1.0);
        let speed = self.from_mps + (self.to_mps - self.from_mps) * progress;
        let direction = if progress >= 1.0 {
            tangent
        } else {
            turn_toward(
                velocity.try_normalize().unwrap_or(tangent),
                tangent,
                dt / remaining_s,
                self.normal,
            )
        };
        Some(RedirectStep {
            velocity: direction * speed,
            done: progress >= 1.0,
        })
    }
}

/// The direction the character faces on a swing headed along `heading`, with the rider at
/// `rider` and the hook at `hook`: the heading pitched with `share` of the line's lean in the
/// swing's plane, at most `max_rad`. A line leaning forward over the rider (the hook ahead) leans
/// the body forward, and one leaning back leans it back.
pub(crate) fn swing_facing(
    heading: Vec3,
    rider: Vec3,
    hook: Vec3,
    share: f32,
    max_rad: f32,
) -> Vec3 {
    let up = (hook - rider).try_normalize().unwrap_or(Vec3::Y);
    let lean = up.dot(heading).atan2(up.y);
    let pitch = (-share * lean).clamp(-max_rad, max_rad);
    if pitch.is_finite() {
        heading * pitch.cos() + Vec3::Y * pitch.sin()
    } else {
        heading
    }
}

/// The acceleration across the line its strength bears on a swing: `max_accel_g` scaled by
/// `share`, less gravity's pull at the swing's bottom, metres per second squared.
pub(crate) fn bearable_mps2(max_accel_g: f32, share: f32) -> f32 {
    (max_accel_g * share - 1.0) * GRAVITY_MPS2
}

/// The swing's level heading: the level part of `velocity` when at least `level_min` of the speed
/// runs level, or else the level part of `facing`.
fn swing_heading(velocity: Vec3, facing: Vec3, level_min: f32) -> Option<Vec3> {
    let level = |v: Vec3| Vec3::new(v.x, 0.0, v.z);
    let speed = velocity.length();
    let travel = level(velocity);
    (travel.length() >= level_min * speed)
        .then(|| travel.try_normalize())
        .flatten()
        .or_else(|| level(facing).try_normalize())
}

/// Orient the plane's normal so its tangent points along the heading when below the hook and
/// descends when at or above it. A rider directly to the side of the plane has no tangent.
fn arc_normal(offset: Vec3, heading: Vec3) -> Option<Vec3> {
    let normal = heading.cross(Vec3::Y).try_normalize()?;
    let tangent = normal.cross(offset).try_normalize()?;
    Some(if offset.y >= 0.0 && tangent.y > 0.0 {
        -normal
    } else {
        normal
    })
}

/// Turn `direction` through a `share` of the angle to `target`. Use the plane's normal when the
/// vectors are opposed and do not define a rotation axis.
fn turn_toward(direction: Vec3, target: Vec3, share: f32, fallback_axis: Vec3) -> Vec3 {
    let cross = direction.cross(target);
    let angle = cross.length().atan2(direction.dot(target));
    let axis = cross.try_normalize().unwrap_or(fallback_axis);
    (Quat::from_axis_angle(axis, angle * share) * direction).normalize_or(target)
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f32 = 1.0 / 30.0;

    fn input(offset: Vec3, velocity: Vec3) -> RedirectInput {
        RedirectInput {
            offset,
            velocity,
            facing: Vec3::X,
            duration_s: 0.5,
            level_min: 0.25,
            min_radius_m: 3.0,
            bearable_mps2: bearable_mps2(4.0, 0.8),
            dt: DT,
        }
    }

    /// Run a redirect to its end against a still hook at the origin, returning the rider, its
    /// velocity, the ticks it took, and the largest change of velocity in a tick.
    fn run(offset: Vec3, velocity: Vec3) -> (Vec3, Vec3, usize, f32) {
        let mut redirect = Redirect::plan(&input(offset, velocity)).unwrap();
        let (mut rider, mut velocity) = (offset, velocity);
        let mut largest = 0.0_f32;
        for tick in 1..1000 {
            let step = redirect.step(rider, velocity, DT).unwrap();
            largest = largest.max((step.velocity - velocity).length());
            velocity = step.velocity;
            rider += velocity * DT;
            if step.done {
                return (rider, velocity, tick, largest);
            }
        }
        panic!("the redirect never ends");
    }

    #[test]
    fn a_rush_at_a_hook_ahead_and_above_turns_into_an_arc_under_it_keeping_its_speed() {
        // Behind and below a hook 60 m off, rushing straight at it at 31 m/s along +X.
        let offset = Vec3::new(-48.0, -36.0, 0.0);
        let rush = -offset.normalize() * 31.0;
        let plan = Redirect::plan(&input(offset, rush)).unwrap();
        assert!(plan.heading.abs_diff_eq(Vec3::X, 1e-5), "{plan:?}");
        assert!((plan.turn_rad - std::f32::consts::FRAC_PI_2).abs() < 1e-3);
        assert!(
            (plan.to_mps - 31.0).abs() < 1e-3,
            "a long line bears the whole speed: {}",
            plan.to_mps
        );
        let (rider, velocity, ticks, largest) = run(offset, rush);
        assert!(
            (ticks as f32 * DT - 0.5).abs() <= DT,
            "about half a second: {ticks}"
        );
        // The arc runs forward and down, across the line, in the vertical plane of the heading.
        // Across the line: one straight step of the tick can add at most its own angular travel.
        let tangent = Vec3::Z.cross(rider).normalize();
        assert!(
            velocity.angle_between(tangent) < velocity.length() * DT / rider.length() + 1e-3,
            "{velocity}"
        );
        assert!(velocity.x > 0.0 && velocity.y < 0.0 && velocity.z.abs() < 1e-4);
        assert!((velocity.length() - 31.0).abs() < 1e-3);
        // A constant turn of a right angle over half a second at 31 m/s: no tick lurches.
        let smooth = 31.0 * std::f32::consts::FRAC_PI_2 / 0.5 * DT;
        assert!(largest < smooth * 1.2, "{largest} against {smooth}");
    }

    #[test]
    fn the_plane_comes_from_the_heading_not_the_speed_across_the_line() {
        // The same rush with a little speed across the line: the arc stays in the heading's plane.
        let offset = Vec3::new(-48.0, -36.0, 0.0);
        let rush = -offset.normalize() * 31.0 + Vec3::Z * 1.5;
        let (_, velocity, _, _) = run(offset, rush);
        let heading = Vec3::new(rush.x, 0.0, rush.z).normalize();
        let normal = heading.cross(Vec3::Y).normalize();
        assert!(velocity.dot(normal).abs() < 1e-3, "{velocity}");
    }

    #[test]
    fn a_short_line_keeps_the_speed_it_bears() {
        let offset = Vec3::new(-16.0, -12.0, 0.0);
        let rush = -offset.normalize() * 36.0;
        let plan = Redirect::plan(&input(offset, rush)).unwrap();
        let bearable = bearable_mps2(4.0, 0.8);
        assert!(plan.to_mps < 36.0);
        assert!((plan.to_mps.powi(2) / plan.radius_m - bearable).abs() < 1e-2);
        let (rider, velocity, _, _) = run(offset, rush);
        assert!(
            rider.length() >= 2.0 * 1.5 - 0.5,
            "the turn ends clear of the hook: {rider}"
        );
        assert!((velocity.length() - plan.to_mps).abs() < 1e-3);
    }

    #[test]
    fn a_rush_straight_up_swings_out_along_the_facing() {
        let offset = Vec3::NEG_Y * 30.0;
        let plan = Redirect::plan(&input(offset, Vec3::Y * 37.0)).unwrap();
        assert!(plan.heading.abs_diff_eq(Vec3::X, 1e-5));
        let (rider, velocity, _, _) = run(offset, Vec3::Y * 37.0);
        assert!(
            velocity.x > 0.0 && velocity.y.abs() < velocity.x,
            "{velocity}"
        );
        assert!(rider.y < 0.0, "still under the hook: {rider}");
    }

    #[test]
    fn a_rider_level_with_the_hook_swings_down_under_it() {
        for radial in [Vec3::NEG_X, Vec3::X] {
            let normal = arc_normal(radial, Vec3::X).unwrap();
            assert_eq!(normal.cross(radial), Vec3::NEG_Y);
        }
        assert_eq!(arc_normal(Vec3::Z * 5.0, Vec3::X), None);
    }

    #[test]
    fn the_swing_faces_its_heading_leaning_with_a_share_of_the_line() {
        let max = 30f32.to_radians();
        // Under the hook: upright.
        let facing = swing_facing(Vec3::X, Vec3::NEG_Y * 10.0, Vec3::ZERO, 0.5, max);
        assert!(facing.abs_diff_eq(Vec3::X, 1e-5));
        // The hook 40 degrees ahead: leaning forward by half that.
        let rider = Vec3::new(-40f32.to_radians().sin(), -40f32.to_radians().cos(), 0.0) * 10.0;
        let facing = swing_facing(Vec3::X, rider, Vec3::ZERO, 0.5, max);
        assert!(
            (facing.y + 20f32.to_radians().sin()).abs() < 1e-4,
            "{facing}"
        );
        // The hook far behind: leaning back, no further than the limit.
        let facing = swing_facing(Vec3::X, Vec3::new(10.0, -1.0, 0.0), Vec3::ZERO, 0.5, max);
        assert!((facing.y - max.sin()).abs() < 1e-4, "{facing}");
    }
}
