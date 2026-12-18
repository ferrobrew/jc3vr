//! A step's swing: its planned landing, probed for the ground, and the arc the foot follows to
//! it. Pure.
//!
//! A landing whose ground stands more than [`ContactFileTuning::rise_m`] over the root's floor (a
//! rock, a ledge, the high side of a slope) looks once more for ground nearer the pelvis, part of
//! the way from the stance spot to the pelvis's floor point, and lands on whichever of the two
//! stands nearer the root's floor. The second look is asked while the foot swings; one that has not
//! answered by the landing leaves the first.
//!
//! The swing is held in the frame of the support the foot left, as a planted foot is, so a moving
//! deck carries a swinging foot along with the planted one and the body standing on it.

use glam::{Vec2, Vec3};

use crate::{
    contact::{
        ContactFileTuning, ContactFrame, ContactTuning, FootPose, Ground, Probe, Release,
        Surroundings, stance_spot,
        support::{SupportFrame, SupportId},
    },
    math::{Side, angle::wrap, smooth::smoothstep},
};

/// A foot on its way to a landing.
#[derive(Debug, Copy, Clone, PartialEq)]
pub struct Swing {
    /// Where the foot left, in the frame of [`Swing::support`].
    pub from: FootPose,
    /// Where it lands, in the frame of [`Swing::support`]; the height is the ground's once the
    /// probe answers.
    pub to: FootPose,
    /// The support the foot left, whose frame the swing is held in.
    pub support: SupportId,
    pub(crate) landing: Landing,
    /// The second look for lower ground nearer the pelvis.
    pub(crate) narrowing: Narrowing,
    /// Seconds since the foot left.
    pub elapsed: f32,
    /// How long the swing takes, seconds.
    pub duration: f32,
    /// How high the arc lifts the foot at its middle, metres.
    pub arc_m: f32,
    pub reason: Release,
    /// How long the swing has waited at its landing for the probe's answer, seconds.
    pub(crate) waited: f32,
}

impl Swing {
    /// How far along the swing is, `0..=1`.
    pub fn progress(&self) -> f32 {
        if self.duration > 0.0 && self.duration.is_finite() {
            (self.elapsed / self.duration).clamp(0.0, 1.0)
        } else {
            1.0
        }
    }

    /// Whether the swing has reached its landing.
    pub fn arrived(&self) -> bool {
        self.progress() >= 1.0
    }

    /// Whether the landing's ground is known.
    pub fn landing_known(&self) -> bool {
        matches!(self.landing, Landing::Known(_))
    }

    /// Advance by `dt` seconds.
    pub(crate) fn advance(&mut self, dt: f32) {
        let before = self.elapsed;
        self.elapsed += dt;
        if self.duration.is_finite() && self.elapsed > self.duration {
            self.waited += (self.elapsed - self.duration.max(before)).max(0.0);
        }
    }

    /// Take the probe's answer for the landing, with the swing's support at `support` now: a hit
    /// puts the landing's ankle over the ground the probe found, and a landing that stands more
    /// than `file`'s rise over the root's floor in `frame` asks for a second look nearer the
    /// pelvis.
    pub(crate) fn answer(
        &mut self,
        probe: Probe,
        support: &SupportFrame,
        frame: &ContactFrame,
        file: &ContactFileTuning,
    ) {
        self.landing = match probe {
            Probe::Hit(ground) => {
                let mut to = support.to_model(self.to);
                to.ankle.y = ground.height + frame.ankle_height_m;
                self.to = support.to_local(to);
                if self.narrowing == Narrowing::Unasked {
                    self.narrowing = if ground.height - frame.root.y > file.rise_m {
                        let pelvis = Vec2::new(frame.pelvis.x, frame.pelvis.z);
                        let at = to.flat().lerp(pelvis, file.narrow_share.clamp(0.0, 1.0));
                        let nearer = FootPose {
                            ankle: Vec3::new(at.x, to.ankle.y, at.y),
                            yaw: to.yaw,
                        };
                        Narrowing::Asking {
                            to: support.to_local(nearer),
                        }
                    } else {
                        Narrowing::Done
                    };
                }
                Landing::Known(ground)
            }
            Probe::Miss => Landing::Missed,
            Probe::Pending => Landing::Pending,
        };
    }

    /// Take the second look's answer, with the swing's support at `support` now: its landing
    /// replaces the first where its ground stands nearer the root's floor in `frame`. The two
    /// landings' heights over the root's floor when it does.
    pub(crate) fn answer_narrowed(
        &mut self,
        probe: Probe,
        support: &SupportFrame,
        frame: &ContactFrame,
    ) -> Option<(f32, f32)> {
        let Narrowing::Asking { to } = self.narrowing else {
            return None;
        };
        let Landing::Known(first) = self.landing else {
            return None;
        };
        let ground = match probe {
            Probe::Pending => return None,
            Probe::Miss => {
                self.narrowing = Narrowing::Done;
                return None;
            }
            Probe::Hit(ground) => ground,
        };
        self.narrowing = Narrowing::Done;
        let first_rise = first.height - frame.root.y;
        let nearer_rise = ground.height - frame.root.y;
        if !(nearer_rise.is_finite() && nearer_rise.abs() < first_rise.abs()) {
            return None;
        }
        let mut nearer = support.to_model(to);
        nearer.ankle.y = ground.height + frame.ankle_height_m;
        self.to = support.to_local(nearer);
        self.landing = Landing::Known(ground);
        Some((first_rise, nearer_rise))
    }

    /// Where the second look is asked, in the swing's support's frame, while it is.
    pub(crate) fn narrowing_at(&self) -> Option<FootPose> {
        match self.narrowing {
            Narrowing::Asking { to } => Some(to),
            Narrowing::Unasked | Narrowing::Done => None,
        }
    }

    /// The foot's pose on the arc now, in the frame of [`Swing::support`].
    pub(crate) fn pose(&self) -> FootPose {
        let t = self.progress();
        let ease = smoothstep(t);
        let flat = self.from.flat().lerp(self.to.flat(), ease);
        let lift = self.arc_m.max(0.0) * 4.0 * t * (1.0 - t);
        FootPose {
            ankle: Vec3::new(
                flat.x,
                self.from.ankle.y + (self.to.ankle.y - self.from.ankle.y) * ease + lift,
                flat.y,
            ),
            yaw: wrap(self.from.yaw + wrap(self.to.yaw - self.from.yaw) * ease),
        }
    }
}

/// What the probe said of a swing's landing.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(crate) enum Landing {
    Known(Ground),
    Pending,
    Missed,
}

/// Where a swing's second look for lower ground stands.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(crate) enum Narrowing {
    /// The landing's ground is not known yet.
    Unasked,
    /// The landing stands high; ground is asked for at `to`, nearer the pelvis, in the swing's
    /// support's frame, at the first landing's height.
    Asking { to: FootPose },
    /// The landing is settled.
    Done,
}

/// A step to plan.
pub(crate) struct Plan<'a> {
    pub frame: &'a ContactFrame,
    pub side: Side,
    /// Where the foot leaves, in the model's frame.
    pub from: FootPose,
    /// The support it leaves, and that support's frame now.
    pub support: SupportId,
    pub support_frame: SupportFrame,
    /// The pelvis's own velocity, relative to the support, `(x, z)`.
    pub velocity: Vec2,
    pub reason: Release,
}

/// Plan the step `request` asks for: to the foot's stance spot under the pelvis, led along the
/// pelvis's travel over the swing, probed for the ground there.
pub(crate) fn plan(
    request: &Plan<'_>,
    world: &mut impl Surroundings,
    tuning: &ContactTuning,
    file: &ContactFileTuning,
) -> Swing {
    let Plan {
        frame,
        side,
        from,
        support,
        support_frame,
        velocity,
        reason,
    } = *request;
    let (spot, yaw) = stance_spot(frame, side);
    let lead = if velocity.is_finite() {
        velocity * tuning.step_s.max(0.0) * tuning.lead.max(0.0)
    } else {
        Vec2::ZERO
    };
    let spot = spot + lead;
    let to = FootPose {
        ankle: Vec3::new(spot.x, from.ankle.y, spot.y),
        yaw,
    };
    let mut swing = Swing {
        from: support_frame.to_local(from),
        to: support_frame.to_local(to),
        support,
        landing: Landing::Pending,
        narrowing: Narrowing::Unasked,
        elapsed: 0.0,
        duration: tuning.step_s.max(0.0),
        arc_m: tuning.arc_m,
        reason,
        waited: 0.0,
    };
    let probe = world.probe(side, spot, from.ankle.y);
    swing.answer(probe, &support_frame, frame, file);
    swing
}
