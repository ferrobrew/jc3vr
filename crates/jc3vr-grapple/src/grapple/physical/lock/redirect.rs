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
//! - Where the ground under the arc leaves room only for a shorter line than the rider's distance
//!   ([`crate::grapple::physical::lock::clearance`]), the rush closes in first, unturned, until the
//!   turn would end on an arc that clears the ground ([`Planned::Approach`]), and only then turns.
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

/// What a planned redirect does first.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(crate) enum Planned {
    /// The turn starts now.
    Turn(Redirect),
    /// The rush closes in, unturned, until the rider is within `start_m` of the hook, and then
    /// turns as `then` plans: a turn started further out would end on an arc longer than the ground
    /// clears.
    Approach { start_m: f32, then: Redirect },
}

impl Planned {
    /// The turn the plan makes, now or after its approach.
    pub(crate) fn redirect(&self) -> &Redirect {
        match self {
            Planned::Turn(redirect) | Planned::Approach { then: redirect, .. } => redirect,
        }
    }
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
    /// The longest line whose arc clears the ground, metres, or `None` where nothing limits it.
    pub(crate) max_radius_m: Option<f32>,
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
    /// Plan the redirect of a rush, or `None` for one with no heading or no arc to turn onto, or
    /// whose arc no line clear of the ground leaves room for.
    pub(crate) fn plan(input: &RedirectInput) -> Option<Planned> {
        let clear_m = match input.max_radius_m {
            Some(max) if max.is_nan() || max < input.min_radius_m => return None,
            Some(max) => max,
            None => return Self::turn(input).map(Planned::Turn),
        };
        let distance = input.offset.length();
        let direction = input.offset.try_normalize()?;
        // The turn slows as it closes in, so it closes in less than a turn at its starting speed
        // would: where a turn started ends is found by running it, and the start that ends it on
        // the clear length by halving the span between them.
        let ending = |start_m: f32| -> Option<(Self, f32)> {
            let offset = direction * start_m;
            let mut turn = Self::turn(&RedirectInput { offset, ..*input })?;
            turn.to_mps = turn.to_mps.min(bearable_speed(input, direction, clear_m));
            let end_m = turn.end_m(offset, input.velocity, input.dt);
            turn.radius_m = end_m;
            Some((turn, end_m))
        };
        if ending(distance).is_some_and(|(_, end_m)| end_m <= clear_m) {
            // The ground does not limit a turn started now.
            return Self::turn(input).map(Planned::Turn);
        }
        let (mut fits, mut over) = (clear_m, distance);
        for _ in 0..START_SEARCH_STEPS {
            let mid = 0.5 * (fits + over);
            match ending(mid) {
                Some((_, end_m)) if end_m > clear_m => over = mid,
                _ => fits = mid,
            }
        }
        let (then, _) = ending(fits)?;
        Some(Planned::Approach {
            start_m: fits,
            then,
        })
    }

    /// How far from a still hook a turn started now with the rider at `offset`, moving at
    /// `velocity` against it, ends: the turn run over ticks of `dt` seconds, the rider carried
    /// along each tick's velocity.
    fn end_m(mut self, mut offset: Vec3, mut velocity: Vec3, dt: f32) -> f32 {
        if !(dt.is_finite() && dt > 0.0) {
            return offset.length();
        }
        let ticks = (self.duration_s / dt).ceil().min(MAX_TURN_TICKS) as usize + 1;
        for _ in 0..ticks {
            let Some(step) = self.step(offset, velocity, dt) else {
                break;
            };
            velocity = step.velocity;
            offset += velocity * dt;
            if step.done {
                break;
            }
        }
        offset.length()
    }

    /// The deceleration the turn brakes the rush by, metres per second squared.
    pub(crate) fn brake_mps2(&self) -> f32 {
        let lost = (self.from_mps - self.to_mps).max(0.0);
        if self.duration_s > 0.0 {
            lost / self.duration_s
        } else {
            f32::INFINITY
        }
    }

    /// Plan the turn of a rush that starts now.
    fn turn(input: &RedirectInput) -> Option<Self> {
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
        let to_mps = speed.min(bearable_speed(input, input.offset / distance, radius_m));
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

/// The fastest a turn may end on a line `radius_m` long, closing in along `direction` (the rider's
/// unit direction from the hook): the swing gains speed falling to the arc's bottom, where the line
/// turns it hardest, so the turn keeps no more than leaves the bottom's speed within what the line
/// bears. Unlimited for a line with no strength to spare.
fn bearable_speed(input: &RedirectInput, direction: Vec3, radius_m: f32) -> f32 {
    if input.bearable_mps2 <= 0.0 {
        return f32::INFINITY;
    }
    let drop_m = bottom_drop_m(direction, radius_m);
    let bearable = input.bearable_mps2 * radius_m - 2.0 * GRAVITY_MPS2 * drop_m;
    bearable.max(0.0).sqrt()
}

/// How far below the turn's end the arc's bottom lies, metres, for a turn that ends `radius_m` from
/// the hook along `direction`, the rider's unit direction from it at the turn's start: the turn
/// closes in along about that direction.
fn bottom_drop_m(direction: Vec3, radius_m: f32) -> f32 {
    (radius_m * (1.0 + direction.y)).clamp(0.0, 2.0 * radius_m.max(0.0))
}

/// How many times the search for an approach's start halves its span: a few centimetres on a long
/// line.
const START_SEARCH_STEPS: usize = 12;

/// The most ticks a planned turn is run for, against a tick too short for its length.
const MAX_TURN_TICKS: f32 = 600.0;

/// The swing's level heading: the level part of `velocity` when at least `level_min` of the speed
/// runs level, or else the level part of `facing`.
pub(crate) fn swing_heading(velocity: Vec3, facing: Vec3, level_min: f32) -> Option<Vec3> {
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
            bearable_mps2: bearable_mps2(6.0, 0.8),
            max_radius_m: None,
            dt: DT,
        }
    }

    /// The turn planned for a rush with nothing limiting its line.
    fn turn(input: &RedirectInput) -> Redirect {
        match Redirect::plan(input).unwrap() {
            Planned::Turn(redirect) => redirect,
            planned => panic!("an approach with no ground: {planned:?}"),
        }
    }

    /// Run a redirect to its end against a still hook at the origin, returning the rider, its
    /// velocity, the ticks it took, and the largest change of velocity in a tick.
    fn run(offset: Vec3, velocity: Vec3) -> (Vec3, Vec3, usize, f32) {
        let mut redirect = turn(&input(offset, velocity));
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
        let plan = turn(&input(offset, rush));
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
        let plan = turn(&input(offset, rush));
        let bearable = bearable_mps2(6.0, 0.8);
        assert!(plan.to_mps < 36.0);
        // At the arc's bottom, with what the fall there adds, the line bears the swing.
        let drop = bottom_drop_m(offset.normalize(), plan.radius_m);
        let bottom = plan.to_mps.powi(2) + 2.0 * GRAVITY_MPS2 * drop;
        assert!((bottom / plan.radius_m - bearable).abs() < 1e-2, "{plan:?}");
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
        let plan = turn(&input(offset, Vec3::Y * 37.0));
        assert!(plan.heading.abs_diff_eq(Vec3::X, 1e-5));
        let (rider, velocity, _, _) = run(offset, Vec3::Y * 37.0);
        assert!(
            velocity.x > 0.0 && velocity.y.abs() < velocity.x,
            "{velocity}"
        );
        assert!(rider.y < 0.0, "still under the hook: {rider}");
    }

    #[test]
    fn a_rush_whose_arc_the_ground_cuts_short_closes_in_before_it_turns() {
        // A rush almost level at a hook 31 m off, with room for only a 6 m line under it.
        let offset = Vec3::new(-31.0, -2.4, 0.0);
        let rush = -offset.normalize() * 31.0;
        let limited = RedirectInput {
            max_radius_m: Some(6.0),
            ..input(offset, rush)
        };
        let Some(Planned::Approach { start_m, then }) = Redirect::plan(&limited) else {
            panic!("the rush closes in first");
        };
        assert!(start_m < 31.0 && start_m > 6.0, "{start_m}");
        assert!(then.radius_m <= 6.0 && then.radius_m > 5.5, "{then:?}");
        assert!(then.duration_s > DT && then.duration_s <= 0.5, "{then:?}");
        // Within the start, the turn begins and ends on the clear line.
        let near = RedirectInput {
            offset: offset.normalize() * (start_m - 0.1),
            ..limited
        };
        let Some(Planned::Turn(now)) = Redirect::plan(&near) else {
            panic!("the turn starts within the start");
        };
        assert!(now.radius_m <= 6.0 + 1e-3, "{now:?}");
        // A clear length beyond the turn's end changes nothing.
        let roomy = RedirectInput {
            max_radius_m: Some(100.0),
            ..input(offset, rush)
        };
        assert_eq!(
            Redirect::plan(&roomy),
            Some(Planned::Turn(turn(&input(offset, rush))))
        );
    }

    #[test]
    fn no_redirect_where_the_ground_leaves_less_than_the_least_radius() {
        let offset = Vec3::new(-24.0, 0.5, 0.0);
        let rush = -offset.normalize() * 40.0;
        for max in [2.0, -1.0, f32::NAN] {
            let limited = RedirectInput {
                max_radius_m: Some(max),
                ..input(offset, rush)
            };
            assert_eq!(Redirect::plan(&limited), None, "{max}");
        }
    }

    #[test]
    fn the_brake_is_the_speed_lost_over_the_turn() {
        // A short line: the turn ends on the least radius and keeps only what it bears.
        let offset = Vec3::new(-6.0, -4.5, 0.0);
        let rush = -offset.normalize() * 31.0;
        let plan = turn(&input(offset, rush));
        let expected = (31.0 - plan.to_mps) / plan.duration_s;
        assert!((plan.brake_mps2() - expected).abs() < 1e-3);
        assert!(plan.brake_mps2() > 5.0 * GRAVITY_MPS2, "{plan:?}");
        // A long line bears the whole speed and brakes nothing.
        let offset = Vec3::new(-48.0, -36.0, 0.0);
        let plan = turn(&input(offset, -offset.normalize() * 31.0));
        assert!(plan.brake_mps2().abs() < 1e-3, "{plan:?}");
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
