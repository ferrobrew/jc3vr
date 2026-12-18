//! The swing's boost. Pure.
//!
//! With the boost wingsuit, while the lock holds a swing, the turn stick (the stick of the hand that
//! does not hold the grapple) boosts instead of turning. A push out of rest fires one burst
//! ([`BoostStick`]), as the suit's barrel roll fires on a throw, and holding the push out fires
//! another at each `lock.boost.repeat_s`. A burst ([`Burst`]) pushes for `lock.boost.burst_s` at
//! `lock.boost.accel_g` along the stick's direction relative to the view ([`push_direction`]),
//! with the part along the line taken out on each reel tick, so it pumps the swing rather than
//! pulling against the line: forward pumps the swing on, back brakes it, and sideways swings it
//! across.

use body_rig::math::constants::GRAVITY_MPS2;
use glam::{Quat, Vec2, Vec3};

use crate::grapple::physical::config::LockBoostTuning;

/// The turn stick, read for the boost's bursts across ticks.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(crate) struct BoostStick {
    /// The stick has rested since the last burst, so the next push fires.
    rested: bool,
    /// The push under way fired a burst, and holding it fires the next at the repeat.
    pushing: bool,
    /// The seconds since the last burst.
    since_s: f32,
}

impl Default for BoostStick {
    fn default() -> Self {
        Self {
            rested: false,
            pushing: false,
            since_s: f32::INFINITY,
        }
    }
}

impl BoostStick {
    /// Read the stick (`stick`, +X right and +Y forward, `None` while it cannot be read) over a
    /// tick of `dt` seconds: the stick's push when it fires a burst. A stick already pushed when the
    /// reading starts fires nothing until it has rested.
    pub(crate) fn step(
        &mut self,
        stick: Option<Vec2>,
        dt: f32,
        tuning: &LockBoostTuning,
    ) -> Option<Vec2> {
        if dt.is_finite() && dt > 0.0 {
            self.since_s += dt;
        }
        let Some(stick) = stick.filter(|s| s.is_finite()) else {
            *self = Self::default();
            return None;
        };
        let lean = stick.length();
        if lean <= tuning.rest {
            self.rested = true;
            self.pushing = false;
            return None;
        }
        if lean < tuning.fire {
            return None;
        }
        let fresh = self.rested && self.since_s >= tuning.burst_s;
        let repeat = self.pushing && self.since_s >= tuning.repeat_s;
        if !(fresh || repeat) {
            return None;
        }
        self.rested = false;
        self.pushing = true;
        self.since_s = 0.0;
        Some(stick)
    }

    /// Whether a fresh push from rest would fire now, rather than a held one's repeat.
    pub(crate) fn rested(&self) -> bool {
        self.rested
    }
}

/// The world direction a stick push points relative to the view `view` (a world orientation): its
/// forward along where the view looks, its right across the view, level. `None` for a push with no
/// direction.
pub(crate) fn push_direction(stick: Vec2, view: Quat) -> Option<Vec3> {
    let forward = (view * Vec3::NEG_Z).try_normalize()?;
    let right = {
        let right = view * Vec3::X;
        Vec3::new(right.x, 0.0, right.z).try_normalize()?
    };
    (forward * stick.y + right * stick.x).try_normalize()
}

/// One burst of the boost.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(crate) struct Burst {
    /// The push's world direction, unit length.
    direction: Vec3,
    /// The seconds the burst still pushes.
    left_s: f32,
}

impl Burst {
    /// A burst along `direction`, or `None` for one with no direction.
    pub(crate) fn new(direction: Vec3, tuning: &LockBoostTuning) -> Option<Self> {
        Some(Self {
            direction: direction.try_normalize()?,
            left_s: tuning.burst_s.max(0.0),
        })
    }

    /// The velocity the burst adds over a reel tick of `dt` seconds with the rider at `offset`
    /// from the hook's point: the push with its part along the line taken out, so a push straight
    /// along the line adds nothing.
    pub(crate) fn take(&mut self, dt: f32, offset: Vec3, tuning: &LockBoostTuning) -> Vec3 {
        if !dt.is_finite() || dt <= 0.0 || !offset.is_finite() {
            return Vec3::ZERO;
        }
        let seconds = dt.min(self.left_s);
        self.left_s = (self.left_s - seconds).max(0.0);
        let across = match offset.try_normalize() {
            Some(radial) => self.direction - radial * self.direction.dot(radial),
            None => self.direction,
        };
        across * (tuning.accel_g.max(0.0) * GRAVITY_MPS2 * seconds)
    }

    /// Whether the burst has pushed its whole length.
    pub(crate) fn spent(&self) -> bool {
        self.left_s <= 0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::grapple::tuning::GRAPPLE;

    const DT: f32 = 1.0 / 30.0;

    fn tuning() -> LockBoostTuning {
        GRAPPLE.get().lock.boost
    }

    #[test]
    fn a_push_out_of_rest_fires_once_and_a_held_push_repeats() {
        let tuning = tuning();
        let mut stick = BoostStick::default();
        // A stick already pushed when the reading starts fires nothing until it rests.
        assert_eq!(stick.step(Some(Vec2::Y), DT, &tuning), None);
        assert_eq!(stick.step(Some(Vec2::ZERO), DT, &tuning), None);
        let mut fired = Vec::new();
        let mut t = 0.0;
        while t < tuning.repeat_s * 2.5 {
            fired.extend(stick.step(Some(Vec2::Y), DT, &tuning).map(|_| t));
            t += DT;
        }
        assert_eq!(fired.len(), 3, "{fired:?}");
        assert_eq!(fired[0], 0.0);
        assert!((fired[1] - tuning.repeat_s).abs() <= DT + 1e-4, "{fired:?}");
        // A lean short of the fire threshold, or a lost reading, fires nothing.
        let mut stick = BoostStick::default();
        stick.step(Some(Vec2::ZERO), DT, &tuning);
        let short = Vec2::Y * (tuning.rest + tuning.fire) * 0.5;
        assert_eq!(stick.step(Some(short), DT, &tuning), None);
        stick.step(None, DT, &tuning);
        assert_eq!(stick.step(Some(Vec2::Y), DT, &tuning), None);
    }

    #[test]
    fn a_fresh_push_waits_out_the_burst_under_way() {
        let tuning = tuning();
        let mut stick = BoostStick::default();
        stick.step(Some(Vec2::ZERO), DT, &tuning);
        assert!(stick.step(Some(Vec2::X), DT, &tuning).is_some());
        stick.step(Some(Vec2::ZERO), DT, &tuning);
        assert!(stick.rested());
        assert_eq!(stick.step(Some(Vec2::X), DT, &tuning), None);
        let mut ticks = 0;
        while stick.step(Some(Vec2::X), DT, &tuning).is_none() {
            ticks += 1;
            assert!(ticks < 100);
        }
        assert!(ticks as f32 * DT <= tuning.burst_s + DT, "{ticks}");
    }

    #[test]
    fn the_push_follows_the_view_and_its_level_right() {
        // The view turned a quarter to the left and pitched down: forward follows the look, right
        // stays level.
        let view = Quat::from_rotation_y(std::f32::consts::FRAC_PI_2) * Quat::from_rotation_x(-0.3);
        let forward = push_direction(Vec2::Y, view).unwrap();
        assert!(forward.x < -0.9 && forward.y < 0.0, "{forward}");
        let right = push_direction(Vec2::X, view).unwrap();
        assert!(right.abs_diff_eq(Vec3::NEG_Z, 1e-5), "{right}");
        let back = push_direction(Vec2::NEG_Y, view).unwrap();
        assert!(back.abs_diff_eq(-forward, 1e-5));
        assert_eq!(push_direction(Vec2::ZERO, view), None);
    }

    #[test]
    fn a_burst_pushes_across_the_line_for_its_length() {
        let tuning = tuning();
        let mut burst = Burst::new(Vec3::X, &tuning).unwrap();
        // Hanging under the hook, a level push is all across the line.
        let below = Vec3::NEG_Y * 10.0;
        let mut total = Vec3::ZERO;
        while !burst.spent() {
            total += burst.take(DT, below, &tuning);
        }
        let expected = tuning.accel_g * GRAVITY_MPS2 * tuning.burst_s;
        assert!((total.x - expected).abs() < 1e-3, "{total}");
        assert!(total.y.abs() < 1e-5);
        assert_eq!(burst.take(DT, below, &tuning), Vec3::ZERO);
        // A push along the line adds nothing to it; at a slant, only its part across.
        let mut along = Burst::new(Vec3::NEG_Y, &tuning).unwrap();
        assert!(along.take(DT, below, &tuning).length() < 1e-5);
        let slant = Vec3::new(-10.0, -10.0, 0.0);
        let mut burst = Burst::new(Vec3::X, &tuning).unwrap();
        let push = burst.take(DT, slant, &tuning);
        assert!(push.dot(slant).abs() < 1e-4, "{push}");
        // Left of and below the hook, a push to the right runs down the arc toward its bottom.
        assert!(push.x > 0.0 && push.y < 0.0, "{push}");
    }
}
