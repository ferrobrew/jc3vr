//! The floating panel's lazy follow of the head's orientation, and what it does with a cut.

use std::time::Instant;

use body_rig::math::smooth::half_life_factor;
use glam::Quat;
use jc3vr_view::hud::fade::FadeSwap;

/// What the follow is tuned by, from the panel's tuning.
#[derive(Copy, Clone, Debug, PartialEq)]
pub(crate) struct FollowParams {
    /// The follow's half-life, seconds.
    pub halflife_s: f32,
    /// The target's turn rate above which a step is a cut, degrees per second.
    pub snap_deg_per_s: f32,
    /// How long each leg of the fade around a cut takes, seconds.
    pub cut_fade_s: f32,
}

/// The panel's orientation for a frame.
#[derive(Copy, Clone, Debug, PartialEq)]
pub(crate) struct Followed {
    pub rotation: Quat,
    /// The fade's opacity, `0` (dark) to `1` (clear).
    pub opacity: f32,
    /// The turn rate of the cut that began this frame, degrees per second.
    pub cut_deg_per_s: Option<f32>,
}

/// Damped follow state: the panel's eased orientation.
pub(super) struct FollowState {
    /// The panel's orientation.
    rotation: Quat,
    /// The target the last update saw, for the turn rate of its step.
    target: Option<Quat>,
    /// The instant of the last update, for its time step.
    last_time: Option<Instant>,
    /// The fade a cut hides the jump behind.
    fade: FadeSwap,
}

impl FollowState {
    pub(super) const fn new() -> Self {
        Self {
            rotation: Quat::IDENTITY,
            target: None,
            last_time: None,
            fade: FadeSwap::new(),
        }
    }

    /// Forget the target, so the next update takes it as the panel's first: the panel stands at it
    /// at once and fades in, with no swing from wherever it was left.
    pub(super) fn restart(&mut self) {
        self.target = None;
        self.last_time = None;
        self.fade = FadeSwap::dark();
    }

    /// Ease the panel's rotation toward `target`, the head's rotation now, in real time.
    pub(super) fn update(&mut self, target: Quat, params: &FollowParams) -> Followed {
        let now = Instant::now();
        let dt = self
            .last_time
            .replace(now)
            .map_or(0.016, |last| now.duration_since(last).as_secs_f32());
        self.step(target, dt, params)
    }

    /// Ease the panel's rotation toward `target` over `dt` seconds with a critically damped
    /// slerp: `alpha = 1 - 2^(-dt/halflife); current = slerp(current, target, alpha)`. There is no
    /// deadzone: the panel always follows, with the half-life controlling the lag.
    ///
    /// A step of the target faster than `params.snap_deg_per_s` is a cut, not a turn of the head.
    /// The panel holds still and fades out, takes the target while dark, and fades back in, so it
    /// never swings across the view after a camera cut. The first target is taken as it is.
    pub(super) fn step(&mut self, target: Quat, dt: f32, params: &FollowParams) -> Followed {
        let mut cut_deg_per_s = None;
        let Some(previous) = self.target.replace(target) else {
            self.rotation = target;
            return Followed {
                rotation: target,
                opacity: self.fade.opacity(),
                cut_deg_per_s,
            };
        };
        if self.fade.is_steady() && dt > 1e-4 {
            let speed = previous.angle_between(target).to_degrees() / dt;
            if speed > params.snap_deg_per_s {
                self.fade.begin();
                cut_deg_per_s = Some(speed);
            }
        }

        let dt = dt.clamp(0.0, 0.1);
        if self.fade.advance(dt, params.cut_fade_s) {
            self.rotation = target;
        } else if !self.fade.is_fading_out() {
            let alpha = half_life_factor(dt, params.halflife_s);
            self.rotation = self.rotation.slerp(target, alpha);
        }
        Followed {
            rotation: self.rotation,
            opacity: self.fade.opacity(),
            cut_deg_per_s,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PARAMS: FollowParams = FollowParams {
        halflife_s: 0.2,
        snap_deg_per_s: 720.0,
        cut_fade_s: 0.1,
    };
    const DT: f32 = 1.0 / 75.0;

    #[test]
    fn the_first_target_is_taken_as_it_is() {
        let mut follow = FollowState::new();
        let target = Quat::from_rotation_y(2.0);
        let first = follow.step(target, DT, &PARAMS);
        assert_eq!(first.rotation, target);
        assert_eq!(first.opacity, 1.0);
        assert_eq!(first.cut_deg_per_s, None);
    }

    #[test]
    fn a_slow_turn_is_followed_with_lag() {
        let mut follow = FollowState::new();
        follow.step(Quat::IDENTITY, DT, &PARAMS);
        let mut angle = 0.0f32;
        let mut last = Followed {
            rotation: Quat::IDENTITY,
            opacity: 1.0,
            cut_deg_per_s: None,
        };
        for _ in 0..75 {
            angle += 90f32.to_radians() * DT;
            last = follow.step(Quat::from_rotation_y(angle), DT, &PARAMS);
            assert_eq!(last.cut_deg_per_s, None);
            assert_eq!(last.opacity, 1.0);
        }
        let lag = last.rotation.angle_between(Quat::from_rotation_y(angle));
        assert!(lag > 0.0 && lag < 90f32.to_radians());
    }

    #[test]
    fn a_cut_holds_the_panel_fades_it_out_and_snaps_it_while_dark() {
        let mut follow = FollowState::new();
        for _ in 0..30 {
            follow.step(Quat::IDENTITY, DT, &PARAMS);
        }
        let cut = Quat::from_rotation_y(120f32.to_radians());
        let begun = follow.step(cut, DT, &PARAMS);
        assert!(begun.cut_deg_per_s.is_some_and(|speed| speed > 720.0));
        assert_eq!(begun.rotation, Quat::IDENTITY, "the panel holds still");
        assert!(begun.opacity < 1.0);

        let mut snapped = None;
        for _ in 0..30 {
            let step = follow.step(cut, DT, &PARAMS);
            assert_eq!(step.cut_deg_per_s, None);
            if snapped.is_none() && step.rotation.angle_between(cut) < 1e-4 {
                snapped = Some(step.opacity);
            }
        }
        assert_eq!(snapped, Some(0.0), "the snap is made while dark");
        let settled = follow.step(cut, DT, &PARAMS);
        assert_eq!(settled.opacity, 1.0);
        assert!(settled.rotation.angle_between(cut) < 1e-4);
    }

    #[test]
    fn a_restart_stands_at_the_next_target_and_fades_in() {
        let mut follow = FollowState::new();
        follow.step(Quat::IDENTITY, DT, &PARAMS);
        follow.restart();
        let target = Quat::from_rotation_y(2.5);
        let first = follow.step(target, DT, &PARAMS);
        assert_eq!(first.rotation, target);
        assert_eq!(first.opacity, 0.0);
        let mut last = first;
        for _ in 0..20 {
            last = follow.step(target, DT, &PARAMS);
        }
        assert_eq!(last.opacity, 1.0);
        assert_eq!(last.rotation, target);
    }
}
