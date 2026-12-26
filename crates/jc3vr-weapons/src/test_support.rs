//! Fixtures the crate's tests share.

use std::ptr;

use glam::Vec3;
use jc3gi::equipment::weapon::WeaponBase;
use jc3vr_body::controllers::grab::{Candidate, GrabVolume, GripTarget, Mark, MarkAt, resolve};
use jc3vr_core::game_ptr::GamePtr;
use jc3vr_input::frame::Hand;

use crate::controllers::loadout::ObjectAddress;

/// A pointer to no object at `address`, for the logic that only compares one. Nothing may
/// dereference it.
pub(crate) const fn ptr_at<T>(address: usize) -> GamePtr<T> {
    match GamePtr::new(ptr::without_provenance(address)) {
        Some(ptr) => ptr,
        None => panic!("a game pointer is never null"),
    }
}

/// The loadout's key of the weapon [`ptr_at`] gives for `address`.
pub(crate) fn weapon_key(address: usize) -> ObjectAddress {
    ptr_at::<WeaponBase>(address).into()
}

/// The candidate `hand`, at `point`, takes among `candidates`, by the grip model's own resolver:
/// each candidate placed as its target, and the hand's reach among them chosen.
pub(crate) fn grab_volume(point: Vec3, hand: Hand, candidates: &[Candidate]) -> Option<GrabVolume> {
    let targets: Vec<GripTarget> = candidates
        .iter()
        .map(|c| c.target(Mark::ring(MarkAt::Cockpit(c.centre), c.radius)))
        .collect();
    resolve::choose(resolve::reaches(hand, &targets, Some(point))).map(|reach| reach.volume)
}
