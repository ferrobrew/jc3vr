//! Grip targets for the weapons the physical hands' probes cannot find: a gun in a living
//! character's hands or holstered on its body, and a weapon on a rack or in a locker. Dropped
//! weapon bodies and the grapple's remote targets are found elsewhere. Pure: the grip targets
//! placed on them and which one a grab took.
//!
//! Each target is a short segment along the gun, from the grip of the hand that holds it to the
//! grip of the other hand (or the gun's origin without one), in the cockpit frame. Each hand
//! without a gun of its own is offered the point of the segment nearest it, so that a hand closing
//! anywhere on the gun takes it, and the marker shows where. A grab of one
//! ([`GrabVolume::WorldWeapon`]) takes the target whose segment is nearest the grabbing hand.
//!
//! It also holds the hold's other pure grab rules: the free hand's handover target on the held
//! gun's pistol grip ([`handover_candidate`] and [`broad_handover_candidate`]), a measured grip
//! carried onto the wrist the gun is drawn on now ([`grip_on_current_wrist`]), and the stagger a
//! take puts on a character ([`stagger_impulse`]).

use body_rig::math::geometry::{closest_on_segment, segment_distance};
use glam::Vec3;
use jc3gi::{
    character::{character::Character, inventory::WeaponSlot},
    equipment::weapon::WeaponBase,
};
use jc3vr_body::controllers::grab::{Candidate, GrabVolume, models::ModelSet};
use jc3vr_core::game_ptr::GamePtr;
use jc3vr_input::frame::{Hand, Pose};

use crate::controllers::weapons::{
    engine, engine::HeldWeapon, hold::tuning::HOLD, regions::GunRegion,
};

/// Where a target weapon is.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum TargetKind {
    /// In the hands of this living character.
    Held { character: GamePtr<Character> },
    /// Holstered on the body of this living character.
    Holstered { character: GamePtr<Character> },
    /// This weapon, on a rack.
    Rack { weapon: GamePtr<WeaponBase> },
    /// One displayed gun of a paired rack, identified across cached completion.
    RackMember {
        weapon: GamePtr<WeaponBase>,
        generation: u64,
        member: u8,
    },
}

/// A weapon a hand can take.
#[derive(Debug, Copy, Clone, PartialEq)]
pub struct WorldTarget {
    pub kind: TargetKind,
    pub weapon: GamePtr<WeaponBase>,
    pub slot: WeaponSlot,
    /// The ends of the gun's segment, in the cockpit frame.
    pub points: [Vec3; 2],
    /// The first gun's pose in the world, which a take slides the gun into the hand from.
    pub gun: Pose,
    /// The models of the weapon, or of the one gun of a displayed pair, read while it was live.
    pub models: ModelSet,
}

/// How near a hand must come to a target weapon's segment to take it, in player-scale metres, by
/// where the weapon is.
#[derive(Debug, Copy, Clone, PartialEq)]
pub struct TakeRadii {
    /// A gun on a living character, in its hands or holstered on its body.
    pub held: f32,
    /// A weapon on a rack or in a locker.
    pub rack: f32,
}

impl TakeRadii {
    /// The same radius wherever the weapon is.
    pub const fn uniform(radius: f32) -> Self {
        Self {
            held: radius,
            rack: radius,
        }
    }

    /// The radius of a target of `kind`, or `None` for one that is not finite and positive.
    pub fn of(&self, kind: TargetKind) -> Option<f32> {
        let radius = match kind {
            TargetKind::Held { .. } | TargetKind::Holstered { .. } => self.held,
            TargetKind::Rack { .. } | TargetKind::RackMember { .. } => self.rack,
        };
        (radius.is_finite() && radius > 0.0).then_some(radius)
    }
}

impl From<f32> for TakeRadii {
    fn from(radius: f32) -> Self {
        Self::uniform(radius)
    }
}

/// The grip targets on `targets`, of `radii`, for each hand in `free` with its drawn point in
/// `points` (by [`Hand::index`]): each at the point of the gun's segment nearest the hand.
pub fn candidates(
    targets: &[WorldTarget],
    radii: impl Into<TakeRadii>,
    free: [bool; 2],
    points: [Option<Vec3>; 2],
) -> Vec<Candidate> {
    let radii = radii.into();
    let mut out = Vec::new();
    for target in targets {
        let [a, b] = target.points;
        let Some(radius) = radii.of(target.kind) else {
            continue;
        };
        if !a.is_finite() || !b.is_finite() {
            continue;
        }
        for hand in Hand::BOTH.into_iter().filter(|h| free[h.index()]) {
            let Some(point) = points[hand.index()].filter(|p| p.is_finite()) else {
                continue;
            };
            out.push(Candidate {
                volume: GrabVolume::WorldWeapon,
                centre: closest_on_segment(point, a, b),
                radius,
                hand: Some(hand),
            });
        }
    }
    out
}

/// The target of `targets` that placed `candidate`: the one whose segment its grab point lies on.
pub(crate) fn placed_by<'a>(
    targets: &'a [WorldTarget],
    candidate: &Candidate,
) -> Option<&'a WorldTarget> {
    let distance = |target: &WorldTarget| {
        segment_distance(candidate.centre, target.points[0], target.points[1])
    };
    targets
        .iter()
        .filter(|target| distance(target).is_finite())
        .min_by(|a, b| distance(a).total_cmp(&distance(b)))
}

/// The target a grab at `point` took: the one whose segment is nearest it, within its radius of
/// `reach` of the segment.
pub fn chosen(
    targets: &[WorldTarget],
    point: Vec3,
    reach: impl Into<TakeRadii>,
) -> Option<WorldTarget> {
    let reach = reach.into();
    if !point.is_finite() {
        return None;
    }
    targets
        .iter()
        .filter(|t| t.points.iter().all(|p| p.is_finite()))
        .filter_map(|t| {
            let radius = reach.of(t.kind)?;
            let distance = segment_distance(point, t.points[0], t.points[1]);
            (distance.is_finite() && distance <= radius).then_some((t, distance))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(t, _)| *t)
}

/// The nearest target offered to each hand on one input tick.
#[derive(Debug, Default)]
pub(crate) struct Offers {
    hands: [Option<WorldTarget>; 2],
}

impl Offers {
    pub(crate) const fn new() -> Self {
        Self { hands: [None; 2] }
    }

    pub(crate) fn clear(&mut self) {
        self.hands = [None; 2];
    }

    pub(crate) fn gather(
        targets: &[WorldTarget],
        reach: impl Into<TakeRadii>,
        free: [bool; 2],
        points: [Option<Vec3>; 2],
    ) -> Self {
        let reach = reach.into();
        Self {
            hands: Hand::BOTH.map(|hand| {
                points[hand.index()]
                    .filter(|_| free[hand.index()])
                    .and_then(|point| chosen(targets, point, reach))
            }),
        }
    }

    /// Consume only the cached offer, even when another target becomes nearer before completion.
    pub(crate) fn take(
        &mut self,
        hand: Hand,
        point: Option<Vec3>,
        reach: impl Into<TakeRadii>,
    ) -> Option<WorldTarget> {
        let offered = self.hands[hand.index()].take()?;
        chosen(std::slice::from_ref(&offered), point?, reach)
    }

    /// The character whose gun is offered to `hand`, if the offer is of a gun in a character's
    /// hands or holstered on its body.
    pub(crate) fn character(&self, hand: Hand) -> Option<GamePtr<Character>> {
        match self.hands[hand.index()]?.kind {
            TargetKind::Held { character } | TargetKind::Holstered { character } => Some(character),
            TargetKind::Rack { .. } | TargetKind::RackMember { .. } => None,
        }
    }

    /// A completed finite source cannot also be taken by the other hand from this tick's cache.
    pub(crate) fn acquired(&mut self, target: WorldTarget) {
        for offer in &mut self.hands {
            if offer.is_some_and(|other| other.weapon == target.weapon && other.kind == target.kind)
            {
                *offer = None;
            }
        }
    }
}

/// The consumer revalidates the cached source; an invalid source is never replaced with a new one.
pub(crate) fn complete_offer<T, E>(
    offer: Option<WorldTarget>,
    complete: impl FnOnce(WorldTarget) -> Result<T, E>,
) -> Result<Option<T>, E> {
    offer.map(complete).transpose()
}

/// A free hand's transfer target around the held gun's measured pistol grip, in the cockpit frame.
/// A hand already touching another region keeps that region's action instead of transferring the
/// gun through the wider grip reach. The caller checks that the mod owns the gun's attach bones
/// and that the guns mode acts ([`HandoverPolicy::allowed`]).
#[derive(Debug, Copy, Clone, PartialEq)]
pub(crate) struct Handover {
    pub holder: Hand,
    pub grip: Vec3,
    pub radius: f32,
    pub free: [bool; 2],
    pub points: [Option<Vec3>; 2],
    pub contact: Option<GunRegion>,
}

pub(crate) fn handover_candidate(input: Handover) -> Option<Candidate> {
    let hand = input.holder.other();
    let point = input.points[hand.index()]?;
    if !input.free[hand.index()]
        || !point.is_finite()
        || !input.grip.is_finite()
        || !input.radius.is_finite()
        || input.radius <= 0.0
        || input
            .contact
            .is_some_and(|region| region != GunRegion::Grip)
    {
        return None;
    }
    Some(Candidate {
        volume: GrabVolume::Handle,
        centre: input.grip,
        radius: input.radius,
        hand: Some(hand),
    })
}

/// The broad transfer policy, independent of whether region geometry was available this tick.
pub(crate) struct HandoverPolicy {
    pub allowed: bool,
    pub(crate) engaged_foregrip: bool,
    pub guns: [Option<HeldWeapon>; 2],
    pub offer: Handover,
}

pub(crate) fn handover_blocked(
    docking: bool,
    pending: bool,
    closed: bool,
    near_socket: bool,
) -> bool {
    docking || pending || (!closed && near_socket)
}

pub(crate) fn broad_handover_candidate(input: HandoverPolicy) -> Option<Candidate> {
    if !input.allowed || input.engaged_foregrip {
        return None;
    }
    let gun = engine::lone_gun(input.guns, input.offer.free)?;
    if gun.holder != Some(input.offer.holder) {
        return None;
    }
    handover_candidate(input.offer)
}

/// The native grip point read at `placed_wrist`, recomposed on the wrist the gun is drawn on now.
/// Both wrist positions and the point are in their respective world and cockpit frames; the local
/// offset is converted to player-scale metres before recomposition.
pub(crate) fn grip_on_current_wrist(
    point_world: Vec3,
    placed_wrist: Pose,
    current_wrist: Pose,
    world_scale: f32,
) -> Option<Vec3> {
    if !point_world.is_finite()
        || !placed_wrist.position.is_finite()
        || !placed_wrist.orientation.is_finite()
        || !placed_wrist.orientation.is_normalized()
        || !current_wrist.position.is_finite()
        || !current_wrist.orientation.is_finite()
        || !current_wrist.orientation.is_normalized()
        || !world_scale.is_finite()
        || world_scale <= 0.0
    {
        return None;
    }
    let local =
        placed_wrist.orientation.inverse() * (point_world - placed_wrist.position) / world_scale;
    let point = current_wrist.position + current_wrist.orientation * local;
    point.is_finite().then_some(point)
}

/// The impulse that staggers a character without knocking it down, from its hit-reaction tuning:
/// `type_scale` scales an impulse of the reaction's damage type, a scaled impulse above
/// `stumble_threshold` staggers it, and one at `ragdoll_threshold` knocks it down. The scaled
/// impulse is the steal's `over_stumble` times the stumble threshold, capped at its
/// `under_ragdoll` share of the knockdown
/// ([`StealTuning`](crate::controllers::weapons::hold::tuning::StealTuning)). `None` without a
/// usable tuning, or when no impulse staggers without knocking down.
pub(crate) fn stagger_impulse(
    type_scale: f32,
    stumble_threshold: f32,
    ragdoll_threshold: f32,
) -> Option<f32> {
    let tuning = &HOLD.get().hold.steal;
    if !(type_scale.is_finite() && stumble_threshold.is_finite() && type_scale > 0.0) {
        return None;
    }
    let scaled = stumble_threshold.max(0.0) * tuning.over_stumble;
    let scaled = if ragdoll_threshold.is_finite() && ragdoll_threshold > 0.0 {
        if stumble_threshold >= ragdoll_threshold {
            return None;
        }
        scaled.min(ragdoll_threshold * tuning.under_ragdoll)
    } else {
        scaled
    };
    (scaled > 0.0).then_some(scaled / type_scale)
}

#[cfg(test)]
mod tests;
