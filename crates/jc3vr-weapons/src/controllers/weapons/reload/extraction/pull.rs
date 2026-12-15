//! The pull of an inserted magazine: a hand that closed on it, judged by the direction it goes.
//!
//! The hand's displacement from where it grabbed is measured in the moving gun frame. The pull
//! frees the magazine once the hand is [`pull_m`](ExtractionTuning::pull_m) away within a cone of
//! the well's outward axis ([`cone_deg`](ExtractionTuning::cone_deg)), and ends in a refusal if
//! the hand pushes back into the well or goes [`abandon_m`](ExtractionTuning::abandon_m) away
//! outside the cone. A pull that leans toward the muzzle as the hand comes down is the natural
//! motion, and a fixed band across the axis refuses it.

use glam::Vec3;
use jc3vr_input::frame::Hand;

use crate::controllers::weapons::reload::{
    extraction::{MagazineId, Pull, Sample, valid},
    serial,
    tuning::ExtractionTuning,
};

/// What a step of the pull found.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(super) enum Step {
    /// No pull is under way.
    Idle,
    /// The hand holds the magazine and has not freed it.
    Pulling(Progress),
    /// The hand freed the magazine.
    Completed(Progress),
    /// The pull ended without freeing the magazine.
    Cancelled(Cancelled),
}

/// How far a pull has come, measured from where the hand grabbed.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(super) struct Progress {
    /// The hand's travel along the well's outward axis, negative back into the well.
    pub travel_m: f32,
    /// How far the hand is from the line through its grab along the axis.
    pub sideways_m: f32,
    /// How far the hand is from where it grabbed.
    pub distance_m: f32,
    /// The displacement's angle from the axis, degrees; zero before the hand has moved.
    pub angle_deg: f32,
    /// How long the hand has held the magazine, seconds.
    pub elapsed_s: f32,
    /// Where the hand grabbed, in the gun frame.
    pub grab: Vec3,
}

/// A pull that ended without freeing the magazine.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(super) struct Cancelled {
    /// The hand that pulled.
    pub hand: Hand,
    pub reason: CancelReason,
    /// How far the pull had come, when the sample at the end could say.
    pub progress: Option<Progress>,
}

/// Why a pull ended without freeing the magazine.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub(super) enum CancelReason {
    /// The grip opened.
    Released,
    /// The gun, the magazine, or the hand's tracking changed under the pull.
    Lost,
    /// The hand pushed back into the well.
    PushedBack,
    /// The hand went far from its grab outside the cone.
    OffAxis,
}

impl CancelReason {
    /// The reason as the log names it.
    pub(super) const fn label(self) -> &'static str {
        match self {
            CancelReason::Released => "the grip opened",
            CancelReason::Lost => "the gun, the magazine, or the hand's tracking changed",
            CancelReason::PushedBack => "the hand pushed back into the well",
            CancelReason::OffAxis => "the hand went off the well's axis",
        }
    }

    /// Whether the hand did this itself in a way that tells it the pull will not take, so the pull
    /// is worth a cue. Opening the grip is the player's own choice, and a lost sample is not the
    /// hand's doing.
    pub(super) const fn refused(self) -> bool {
        matches!(self, CancelReason::PushedBack | CancelReason::OffAxis)
    }
}

impl Pull {
    pub(super) fn hand(&self) -> Option<Hand> {
        self.held.map(|h| h.id.holder.other())
    }

    /// Where the hand grabbed, in the gun frame, while a pull is under way.
    pub(super) fn grab(&self) -> Option<Vec3> {
        self.held.map(|h| h.local)
    }

    /// End the pull, naming the hand that pulled if one was.
    pub(super) fn reset(&mut self) -> Option<Hand> {
        self.held.take().map(|h| h.id.holder.other())
    }

    /// Only `claimed` starts a pull; a held grip over the magazine never acquires it implicitly.
    /// `dt` is the tick's length, real seconds.
    pub(super) fn step(
        &mut self,
        sample: Option<Sample>,
        claimed: bool,
        grip_held: bool,
        dt: f32,
        config: &ExtractionTuning,
    ) -> Step {
        let acquired = self.held;
        let Some(sample) = sample.filter(|s| valid(s, config)) else {
            return self.end(acquired, CancelReason::Lost, None);
        };
        let local = sample.frame.orientation.inverse() * (sample.grip - sample.frame.position);
        let Some(mut acquired) = acquired else {
            if grip_held && claimed && (local.length() <= config.grab_radius_m || sample.in_zone) {
                self.held = Some(Acquired {
                    id: sample.id,
                    expected: sample.expected,
                    local,
                    world_scale: sample.world_scale,
                    elapsed_s: 0.0,
                });
            }
            return Step::Idle;
        };
        if acquired.id != sample.id
            || acquired.expected != sample.expected
            || acquired.world_scale != sample.world_scale
        {
            return self.end(Some(acquired), CancelReason::Lost, None);
        }
        if dt.is_finite() && dt > 0.0 {
            acquired.elapsed_s += dt;
        }
        let outward = sample.frame.orientation.inverse() * sample.outward;
        let progress = acquired.progress(local, outward);
        if !grip_held {
            return self.end(Some(acquired), CancelReason::Released, Some(progress));
        }
        if progress.travel_m < -config.grab_radius_m {
            return self.end(Some(acquired), CancelReason::PushedBack, Some(progress));
        }
        if progress.distance_m >= config.pull_m {
            if progress.angle_deg <= config.cone_deg {
                self.held = None;
                return Step::Completed(progress);
            }
            if progress.distance_m >= config.abandon_m {
                return self.end(Some(acquired), CancelReason::OffAxis, Some(progress));
            }
        }
        self.held = Some(acquired);
        Step::Pulling(progress)
    }

    fn end(
        &mut self,
        acquired: Option<Acquired>,
        reason: CancelReason,
        progress: Option<Progress>,
    ) -> Step {
        self.held = None;
        match acquired {
            Some(acquired) => Step::Cancelled(Cancelled {
                hand: acquired.id.holder.other(),
                reason,
                progress,
            }),
            None => Step::Idle,
        }
    }
}

/// The grab a pull is measured from.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(super) struct Acquired {
    id: MagazineId,
    expected: serial::Identity,
    local: Vec3,
    world_scale: f32,
    elapsed_s: f32,
}

impl Acquired {
    /// The pull with the hand at `local` (gun frame) and the well's outward axis `outward` in the
    /// same frame.
    fn progress(&self, local: Vec3, outward: Vec3) -> Progress {
        let delta = local - self.local;
        let travel_m = delta.dot(outward);
        let distance_m = delta.length();
        let angle_deg = if distance_m > f32::EPSILON {
            (travel_m / distance_m).clamp(-1.0, 1.0).acos().to_degrees()
        } else {
            0.0
        };
        Progress {
            travel_m,
            sideways_m: (delta - outward * travel_m).length(),
            distance_m,
            angle_deg,
            elapsed_s: self.elapsed_s,
            grab: self.local,
        }
    }
}
