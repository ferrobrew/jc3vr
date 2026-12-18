//! The masses, strengths, and carrier motion a carry is driven with.

use glam::Vec3;
use jc3vr_body::controllers::grab::world_reach::TargetKind;
use jc3vr_input::frame::Hand;

use crate::controllers::physical_hands::{
    characters::{pull, tuning::CHARACTERS},
    hold::{HandHold, HoldTuning},
    pickup::{
        HandStrength, PickupTuning, diagnostics,
        diagnostics::DriveRecord,
        state::{Held, HeldKind, PickupState},
    },
};

/// The mass a hand holding a body of `bone_kg` reached as `kind` carries: the whole ragdoll's for
/// a body of a character's ragdoll, which drags the rest of it, and the body's own otherwise.
pub(crate) fn held_mass(kind: &TargetKind, bone_kg: f32) -> f32 {
    match kind {
        TargetKind::Character(target) if target.ragdoll && target.mass_kg.is_finite() => {
            target.mass_kg.max(bone_kg)
        }
        _ => bone_kg,
    }
}

/// The mass one hand's joint carries of `held`, kilograms, with `hands` hands on its body and
/// `assembly` on the whole assembly: the assembly's mass shared between its hands, except for a
/// character's ragdoll, whose joint carries only the bone it holds (`bone_kg`, shared between the
/// hands on that bone). The rest of the ragdoll hangs from the bone by its own constraints, which
/// pass its weight and inertia to the joint over the physics step; a drive that asked for the
/// whole body's momentum and weight through the bone alone would overshoot it many times over each
/// step and fling it.
pub(crate) fn joined_mass_kg(
    held: &Held,
    bone_kg: Option<f32>,
    hands: usize,
    assembly: usize,
) -> f32 {
    if held.kind == HeldKind::Ragdoll {
        let bone_kg = bone_kg.filter(|m| m.is_finite() && *m > 0.0).unwrap_or(0.0);
        bone_kg / hands.max(1) as f32
    } else {
        held.mass_kg / assembly.max(1) as f32
    }
}

/// The change in the carrier's velocity since the last tick that a carried object takes on, scaled
/// by [`PickupTuning::carrier_motion_share`] and capped at the hold's top speed; zero unless both
/// velocities are known and finite.
pub(super) fn carrier_change(
    previous: Option<Vec3>,
    now: Option<Vec3>,
    config: &PickupTuning,
) -> Vec3 {
    let (Some(previous), Some(now)) = (previous, now) else {
        return Vec3::ZERO;
    };
    let change = now - previous;
    if !change.is_finite() {
        return Vec3::ZERO;
    }
    (change * config.carrier_motion_share.clamp(0.0, 1.0))
        .clamp_length_max(config.max_speed_mps.max(0.0))
}

/// The pull of one hand of `strength` on `held`: the hand's force, and the scoped ragdoll carry
/// for a body of a character's ragdoll, which drags the whole body hanging from the bone.
pub(super) fn carry_force_n(kind: HeldKind, strength: HandStrength) -> f32 {
    let force = strength.force_n.max(0.0);
    match kind {
        HeldKind::Ragdoll => force * CHARACTERS.get().characters.ragdoll_carry_strength,
        _ => force,
    }
}

pub(crate) fn carry_tuning(
    held: &Held,
    holds: &[Option<HandHold>; 2],
    config: &PickupTuning,
    strength: HandStrength,
) -> HoldTuning {
    let mut tuning = if held.kind == HeldKind::Prop {
        HoldTuning::carrying(config, strength, held.mass_kg, holds)
    } else {
        HoldTuning::of(config, strength)
    };
    if held.kind == HeldKind::Ragdoll {
        let scale = CHARACTERS.get().characters.ragdoll_carry_strength;
        tuning.hand_force_n *= scale;
        tuning.hand_torque_nm *= scale;
    }
    tuning
}

pub(super) fn assembly_hands(
    held: &[Option<Held>; 2],
    subject: &Held,
    local_hands: usize,
) -> usize {
    local_hands
        + held
            .iter()
            .flatten()
            .filter(|other| !other.same(subject) && other.same_assembly(subject))
            .count()
}

pub(super) fn assembly_mass_share(
    held: &[Option<Held>; 2],
    subject: &Held,
    local_hands: usize,
) -> f32 {
    let total_mass = held
        .iter()
        .flatten()
        .filter(|other| other.same_assembly(subject))
        .map(|other| other.mass_kg)
        .fold(subject.mass_kg, f32::max);
    let assembly_count = assembly_hands(held, subject, local_hands).max(1);
    let body_count = local_hands.max(1);
    total_mass * body_count as f32 / assembly_count as f32
}

/// Whether `hands` hands lift `held` clear of the ground, with the hold's `tuning`. A limp character
/// is lifted by the hands' pull on the whole body rather than their carry
/// ([`pull::lifts`]): one hand drags a soldier and two carry one.
pub(super) fn lifts_count(held: &Held, hands: usize, tuning: &HoldTuning) -> bool {
    if held.kind == HeldKind::Ragdoll {
        return pull::lifts(held.mass_kg, hands, &CHARACTERS.get().characters.pull);
    }
    held.mass_kg.is_finite()
        && held.mass_kg * tuning.gravity.length() <= hands as f32 * tuning.hand_force_n
}

pub(super) fn record_drive(state: &PickupState, index: usize, held: &Held, drive: DriveRecord) {
    if let Some(key) = state.evidence_holds[index]
        .filter(|key| key.target.object == held.object && key.target.body == held.body)
    {
        diagnostics::driven(Hand::BOTH[index], key, drive);
    }
}
