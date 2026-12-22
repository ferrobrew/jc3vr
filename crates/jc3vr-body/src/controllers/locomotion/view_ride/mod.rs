//! The turn the held view rides with Rico's body, put together for the anchor
//! ([`crate::controllers::locomotion::anchor`]). Pure.
//!
//! [`ViewRide`] follows the body's turn through its [`RideGroup`] and eases the view's pitch toward
//! its share of it ([`crate::controllers::locomotion::ride`]), takes the lying share once a thrown
//! body has come to rest ([`crate::controllers::locomotion::rest`]), and settles the view onto the
//! flight out of the boost wingsuit's recovery ([`crate::controllers::locomotion::suit_recovery`]).

use glam::{Quat, Vec3};

use crate::controllers::locomotion::{
    rest::{Rest, RestPoints},
    ride::{BodyPitch, BodyTurn, PitchRide, RideGroup},
    suit_recovery::{SuitRecovery, pitched},
    tuning::{RestTuning, RideTuning, SuitRecoveryTuning},
    view::Handover,
};

#[cfg(test)]
mod tests;

/// The tuning the ride reads.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(crate) struct ViewRideTuning<'a> {
    pub(crate) ride: &'a RideTuning,
    pub(crate) rest: &'a RestTuning,
    pub(crate) suit_recovery: &'a SuitRecoveryTuning,
}

/// One tick's facts for [`ViewRide::step`].
#[derive(Debug, Copy, Clone, PartialEq)]
pub(crate) struct RideFacts {
    /// Who rides, or `None` where the view keeps its own pitch.
    pub(crate) group: Option<RideGroup>,
    /// The body's pitch, when it was measured.
    pub(crate) body: Option<BodyPitch>,
    /// The body's points its speed is read from, when they were measured.
    pub(crate) points: Option<RestPoints>,
    /// The root's rotation.
    pub(crate) root: Quat,
    /// The view's heading, radians.
    pub(crate) view_yaw: f32,
    /// The tick's length in the player's time, seconds.
    pub(crate) dt: f32,
}

/// What the view rides this tick.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(crate) struct Ridden {
    /// The turn of the held view's upright frame, world space.
    pub(crate) turn: Quat,
    /// The view's pitch in it, radians, positive down.
    pub(crate) pitch: f32,
    /// The share of the body's turn the view takes, from 0 to 1.
    pub(crate) share: f32,
    /// The weight of the lying share, from 0 to 1.
    pub(crate) lying: f32,
}

/// The held view's ride.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(crate) struct ViewRide {
    body: BodyTurn,
    pitch: PitchRide,
    rest: Rest,
    /// The weight of the lying share against the tumble's.
    lying: Handover,
    recovery: SuitRecovery,
}

impl ViewRide {
    pub(crate) const fn new() -> Self {
        Self {
            body: BodyTurn::new(),
            pitch: PitchRide::new(),
            rest: Rest::new(),
            lying: Handover::new(),
            recovery: SuitRecovery::new(),
        }
    }

    /// Fold in one tick of the boost wingsuit's recovery ([`SuitRecovery::step`]), before the
    /// anchor decides what holds the view: whether the view settles onto the flight, or has, and
    /// the recovery no longer holds it.
    pub(crate) fn recover(
        &mut self,
        recovering: bool,
        in_suit: bool,
        dt: f32,
        tuning: &SuitRecoveryTuning,
    ) -> bool {
        self.recovery.step(recovering, in_suit, dt, tuning)
    }

    /// Ride one tick, after [`Self::recover`].
    pub(crate) fn step(&mut self, facts: RideFacts, tuning: ViewRideTuning<'_>) -> Ridden {
        let RideFacts {
            group,
            body,
            points,
            root,
            view_yaw,
            dt,
        } = facts;
        let thrown = group == Some(RideGroup::Tumble);
        let resting = self.rest.step(points, thrown, dt, tuning.rest);
        let lying = self.lying.step(resting, dt, tuning.ride.lying_ease_s);
        if let Some(turn) =
            self.recovery
                .turn(&mut self.pitch, root, view_yaw, tuning.suit_recovery)
        {
            self.body.clear();
            return Ridden {
                turn,
                pitch: self.pitch.angle(),
                share: 0.0,
                lying,
            };
        }
        let right = Quat::from_rotation_y(view_yaw) * Vec3::X;
        let target = match group {
            Some(group) => body.map(|body| self.body.step(group, body, right, lying, tuning.ride)),
            None => {
                self.body.clear();
                Some(0.0)
            }
        };
        let pitch = self.pitch.step(target, dt, tuning.ride);
        let bank = self.recovery.left_bank(dt, tuning.suit_recovery.settle_s);
        Ridden {
            turn: (bank * pitched(right, pitch)).normalize(),
            pitch,
            share: group.map_or(0.0, |group| {
                group.share(body.map_or(0.0, |body| body.pitch), lying, tuning.ride)
            }),
            lying,
        }
    }

    /// Drop the ride at once: the view stands up with Rico in an instant recovery.
    pub(crate) fn cut(&mut self) {
        // The body's last place is kept: it is where the next throw's speed is read from.
        let rest = self.rest;
        *self = Self {
            rest,
            ..Self::new()
        };
    }

    /// Whether the thrown body has come to rest.
    pub(crate) fn at_rest(&self) -> bool {
        self.rest.at_rest()
    }

    /// The body's speed over the last tick, metres per real second.
    pub(crate) fn body_speed_mps(&self) -> Option<f32> {
        self.rest.speed_mps()
    }
}
