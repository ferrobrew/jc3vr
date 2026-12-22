//! Letting go: the throw a release gives what the hand held, and a hold lost from every hand.

use body_rig::math::constants::GRAVITY_MPS2;
use jc3vr_body::controllers::physics::{
    error::PhysicsError,
    release::{Load, ReleaseMotion, ReleaseSource},
    rigid::Velocities,
};
use jc3vr_input::frame::Hand;

use crate::controllers::physical_hands::pickup::{
    HandStrength,
    state::{Held, PickupState},
    tick::{BodyEngine, HoldLoss, TickOutcome, carry::carry_force_n},
};

/// Whether the last hand, of `strength`, lets go of `held` as a throw: what it can lift with the
/// pull it has on it, so a ragdoll within the scoped ragdoll carry is thrown as a prop is.
pub(super) fn can_throw(held: &Held, strength: HandStrength) -> bool {
    let mass = held.mass_kg;
    mass.is_finite() && mass > 0.0 && mass * GRAVITY_MPS2 <= carry_force_n(held.kind, strength)
}

/// The velocities `held` leaves with when the hand lets go of it, and the speed of the throw: the
/// one release everything a hand lets go of takes ([`release::at`]), at the body's centre of mass,
/// with the hand's spin. `None` when the hold cannot throw what it holds, or when the release has
/// no motion to give (the rig's was not fresh), so the body keeps the velocity it has.
pub(super) fn release_velocities(
    held: &Held,
    release: &ReleaseMotion,
    strength: HandStrength,
) -> Option<(f32, Velocities)> {
    if !can_throw(held, strength) || release.source == ReleaseSource::UnavailableAtRelease {
        return None;
    }
    let thrown = release.thrown();
    Some((
        thrown.linear.length(),
        Velocities {
            linear: thrown.linear,
            angular: thrown.angular,
        },
    ))
}

/// Let go of `held` from `hand`, held since `since_s` (display time), and return the throw's speed
/// ([`release_velocities`]). An object one hand cannot lift keeps the velocity it has. The joint
/// ends before the velocity is written, so it cannot hold the body back.
pub(super) fn throw(
    engine: &mut impl BodyEngine,
    hand: Hand,
    held: &Held,
    since_s: f64,
    strength: HandStrength,
) -> Result<Option<(f32, Velocities)>, PhysicsError> {
    let body = engine.read(held.body, held.object)?;
    let load = if held.ragdoll.is_some() {
        Load::Ragdoll
    } else {
        Load::Weighs(held.mass_kg)
    };
    let release = engine.release(hand, load, body.pose.centre, since_s);
    let Some((speed, velocities)) = release_velocities(held, &release, strength) else {
        return Ok(None);
    };
    engine.release_joints(held);
    engine.drive(held, velocities)?;
    Ok(Some((speed, velocities)))
}

/// Let go of `held` in every hand that holds it, as a lost hold.
pub(super) fn lose(
    state: &mut PickupState,
    held: &Held,
    outcome: &mut TickOutcome,
    loss: HoldLoss,
    why: String,
) {
    for hand in Hand::BOTH {
        let i = hand.index();
        if state.held[i].is_some_and(|h| h.same(held)) {
            state.set_held(i, None);
            outcome.released[i] = true;
            outcome.losses[i] = Some(loss);
        }
    }
    outcome.lost += 1;
    outcome.error = Some(why);
}
