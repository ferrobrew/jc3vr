//! The local player's draw inputs the character render blocks read, published by the character
//! hook on the game thread and loaded by the draws on the render worker threads: the `CRBIInfo`
//! pointers of the player's model instances (the ownership test for the head hide and the body's
//! palette edit) and of the models the player carries (with the player's own, the ownership test
//! for the near-eye stipple, and how far each is held back from it), the skeleton indices of the
//! bones the head hide and near-field hide collapse, and the point they collapse to.

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};

use glam::Vec3;
use jc3gi::character::character::AnimatedModel;
use parking_lot::Mutex;

/// Publish the `CRBIInfo` pointers of the local player's model instances, slot-for-slot (zero for
/// empty slots), from the character hook. Every render-block draw receives its owning model
/// instance's embedded `CRBIInfo` as the `info` argument, so pointer identity is an *exact*
/// ownership test — unlike the earlier position-radius check, which failed at vehicle/wingsuit
/// speeds and false-matched nearby characters. The slots are kept distinct because they are
/// different models with different skeletons: the parachute occupies one of them, and collapsing
/// the body skeleton's bone indices on the chute's skeleton crumpled the canopy.
pub fn publish_player_rbi_infos(infos: &[usize; PLAYER_MODEL_SLOTS]) {
    for (slot, &info) in PLAYER_RBI_INFOS.iter().zip(infos) {
        slot.store(info, Ordering::Relaxed);
    }
}

/// A model instance the local player carries.
#[derive(Debug, Copy, Clone, PartialEq)]
pub struct CarriedModel {
    /// The instance's `CRBIInfo` pointer, which every draw of it receives.
    pub info: usize,
    /// What the instance is of.
    pub source: CarriedSource,
    /// The model's name hash, for the log.
    pub model: u32,
    /// Whether the instance is set to be drawn, wherever the view points.
    pub shown: bool,
    /// How far the near-eye stipple is held back on it, from zero (it stipples as the player's own
    /// geometry does) to one (it is drawn solid at any distance), as an aimed gun is.
    pub solid: f32,
}

/// What a carried model is of.
#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash)]
pub enum CarriedSource {
    Wingsuit,
    /// A gun of the boost wingsuit.
    WingsuitGun,
    Parachute,
    /// A weapon in one of the inventory's slots.
    SlotWeapon,
    /// A weapon the mod keeps beyond the slots: docked on the body, or armed in a hand.
    KeptWeapon,
    /// The grappling device on the forearm.
    GrappleDevice,
}

impl CarriedSource {
    pub fn label(self) -> &'static str {
        match self {
            Self::Wingsuit => "wingsuit",
            Self::WingsuitGun => "wingsuit gun",
            Self::Parachute => "parachute",
            Self::SlotWeapon => "slot weapon",
            Self::KeptWeapon => "kept weapon",
            Self::GrappleDevice => "grapple device",
        }
    }
}

/// Publish the model instances the local player carries, from the character hook: the wingsuit's and
/// the parachute's models, the guns and parts of the player's weapons and of the boost wingsuit's
/// guns, and the grappling device on the forearm. Models past [`CARRIED_INFO_SLOTS`] are dropped,
/// and the call reports how many it kept.
pub fn publish_player_carried(models: &[CarriedModel]) -> usize {
    let mut kept = Vec::with_capacity(models.len().min(CARRIED_INFO_SLOTS));
    for &model in models.iter().filter(|model| model.info != 0) {
        let Some(slot) = CARRIED.get(kept.len()) else {
            break;
        };
        // The solidity before the pointer: a draw that finds the new pointer reads its own.
        slot.solid.store(model.solid.to_bits(), Ordering::Relaxed);
        slot.info.store(model.info, Ordering::Release);
        kept.push(model);
    }
    let len = kept.len();
    CARRIED_LEN.store(len, Ordering::Release);
    *CARRIED_MODELS.lock() = kept;
    len
}

/// A hand of the player's that the near-eye stipple leaves whole, with what is around it.
#[derive(Debug, Copy, Clone, PartialEq, Default)]
pub struct SolidHand {
    /// The palm from the render camera, along its axes: right, up, and ahead, metres.
    pub from_camera: Vec3,
    /// How far the stipple is held back there, in `[0, 1]`.
    pub solid: f32,
}

/// Publish the hands the near-eye stipple leaves whole, once per rendered frame. The hands of one
/// frame serve the next one's draws, whose camera they are placed from: a hand on a gun at the eye
/// moves little with the head between the two.
pub fn publish_solid_hands(hands: [SolidHand; 2]) {
    *SOLID_HANDS.lock() = hands;
}

/// The hands last published ([`publish_solid_hands`]), when either holds the stipple back.
pub fn solid_hands() -> Option<[SolidHand; 2]> {
    let hands = *SOLID_HANDS.lock();
    hands.iter().any(|hand| hand.solid > 0.0).then_some(hands)
}

static SOLID_HANDS: Mutex<[SolidHand; 2]> = Mutex::new(
    [SolidHand {
        from_camera: Vec3::ZERO,
        solid: 0.0,
    }; 2],
);

/// The model instances [`publish_player_carried`] last kept, for a reader that is not a draw.
pub fn carried_models() -> Vec<CarriedModel> {
    CARRIED_MODELS.lock().clone()
}

/// How many carried model instances [`publish_player_carried`] holds.
pub const CARRIED_INFO_SLOTS: usize = 96;

/// The local player's claim on a draw.
#[derive(Debug, Copy, Clone, PartialEq)]
pub struct PlayerDraw {
    /// The carried model's place in the published list; `None` for the player's own body.
    pub carried: Option<usize>,
    /// How far the near-eye stipple is held back on it ([`CarriedModel::solid`]).
    pub solid: f32,
}

/// The local player's claim on a draw with render info `info`, when it draws one of the player's own
/// model instances or one the player carries. Pointer identity, as for the head hide; zero is
/// never the player's.
#[inline]
pub fn player_draw(info: usize) -> Option<PlayerDraw> {
    if info == 0 {
        return None;
    }
    if PLAYER_RBI_INFOS
        .iter()
        .any(|slot| slot.load(Ordering::Relaxed) == info)
    {
        return Some(PlayerDraw {
            carried: None,
            solid: 0.0,
        });
    }
    let len = CARRIED_LEN.load(Ordering::Acquire).min(CARRIED_INFO_SLOTS);
    CARRIED[..len]
        .iter()
        .position(|slot| slot.info.load(Ordering::Acquire) == info)
        .map(|index| PlayerDraw {
            carried: Some(index),
            solid: f32::from_bits(CARRIED[index].solid.load(Ordering::Relaxed)),
        })
}

/// The number of model-instance slots on `CAnimatedModel`, as a `usize` for array sizing.
pub(crate) const PLAYER_MODEL_SLOTS: usize = AnimatedModel::MODEL_INSTANCE_SLOTS as usize;

/// The largest skeleton bone index `publish_collapse_bones` accepts. Skeleton indices beyond an
/// `i16`'s range are implausible (the engine's bone index space is i16-sized), so they are dropped
/// rather than risking a whole-body collapse.
const MAX_BONE_INDEX: u32 = 0x7FFF;

/// Publish the NECK bone's model-space position, from the character hook: the collapse target
/// point. Collapsed vertices contract here (inside the collar) rather than to each bone's own
/// position — vertices blended between a collapsed and a kept bone form a stretch cone to the
/// collapse point, and anchoring that point at the neck keeps the cone tucked into the collar
/// instead of dangling off the chin (the beard flap). The point cannot be sampled from the
/// palette itself: where the translation lives in each matrix depends on the block's palette
/// layout, and reading the wrong slots yields a pseudo-point rather than a position (observed
/// in-game as collapsed clusters parked ~0.6 m under the head, with blended vertices streaking
/// down toward them). Non-finite positions are dropped, leaving the previous target in place.
pub fn publish_collapse_target(position: glam::Vec3) {
    if !position.is_finite() {
        return;
    }
    for (slot, value) in COLLAPSE_TARGET.iter().zip(position.to_array()) {
        slot.store(value.to_bits(), Ordering::Relaxed);
    }
    COLLAPSE_TARGET_VALID.store(true, Ordering::Relaxed);
}

/// Publish the skeleton indices of the bones to collapse (HEAD plus the facial set), from the
/// character hook (the game thread owns the skeleton; the draws run on the render thread and only
/// load these). Index 0 (the root — also what a failed name lookup can resolve to) and
/// implausibly large values are dropped rather than risking a whole-body collapse.
pub fn publish_collapse_bones(indices: &[u32]) {
    let mut len = 0;
    for &index in indices {
        if index == 0 || index > MAX_BONE_INDEX || len >= COLLAPSE_BONES.len() {
            continue;
        }
        COLLAPSE_BONES[len].store(index, Ordering::Relaxed);
        len += 1;
    }
    COLLAPSE_BONE_LEN.store(len, Ordering::Relaxed);
}

/// Publish the skeleton indices of the near-field bones to collapse while the camera's eye is
/// inside Rico's body (the neck, clavicles, upper chest, and harness), from the character hook.
/// Empty when the eye is outside, so the colour passes draw the torso. Index 0 and implausibly
/// large values are dropped as in [`publish_collapse_bones`].
pub fn publish_near_field_bones(indices: &[u32]) {
    let mut len = 0;
    for &index in indices {
        if index == 0 || index > MAX_BONE_INDEX || len >= NEAR_FIELD_BONES.len() {
            continue;
        }
        NEAR_FIELD_BONES[len].store(index, Ordering::Relaxed);
        len += 1;
    }
    NEAR_FIELD_BONE_LEN.store(len, Ordering::Relaxed);
}

/// The published `CRBIInfo` pointer of the local player's body model, or zero when none is.
#[inline]
pub fn player_body_info() -> usize {
    PLAYER_RBI_INFOS[AnimatedModel::BODY_MODEL_SLOT as usize].load(Ordering::Relaxed)
}

/// The published skeleton indices of the bones to collapse.
#[inline]
pub fn collapse_bones() -> &'static [AtomicU32] {
    &COLLAPSE_BONES[..COLLAPSE_BONE_LEN.load(Ordering::Relaxed)]
}

/// The published skeleton indices of the near-field bones to collapse while the eye is inside Rico.
#[inline]
pub fn near_field_bones() -> &'static [AtomicU32] {
    &NEAR_FIELD_BONES[..NEAR_FIELD_BONE_LEN.load(Ordering::Relaxed)]
}

/// Whether the collapse target has been published at least once.
#[inline]
pub fn collapse_target_published() -> bool {
    COLLAPSE_TARGET_VALID.load(Ordering::Relaxed)
}

/// The published collapse target: the NECK bone's model-space position (see
/// [`publish_collapse_target`]).
#[inline]
pub fn collapse_target() -> glam::Vec3 {
    let [x, y, z] = &COLLAPSE_TARGET;
    glam::Vec3::new(
        f32::from_bits(x.load(Ordering::Relaxed)),
        f32::from_bits(y.load(Ordering::Relaxed)),
        f32::from_bits(z.load(Ordering::Relaxed)),
    )
}

/// The skeleton indices of the bones to collapse; the first [`COLLAPSE_BONE_LEN`] entries are
/// valid.
static COLLAPSE_BONES: [AtomicU32; 16] = [const { AtomicU32::new(0) }; 16];
static COLLAPSE_BONE_LEN: AtomicUsize = AtomicUsize::new(0);

/// The skeleton indices of the near-field bones to collapse while the eye is inside Rico; the first
/// [`NEAR_FIELD_BONE_LEN`] entries are valid.
static NEAR_FIELD_BONES: [AtomicU32; 48] = [const { AtomicU32::new(0) }; 48];
static NEAR_FIELD_BONE_LEN: AtomicUsize = AtomicUsize::new(0);

/// The NECK bone's model-space position as `f32` bits (see [`publish_collapse_target`]), plus a
/// flag for "published at least once".
static COLLAPSE_TARGET: [AtomicU32; 3] = [const { AtomicU32::new(0) }; 3];
static COLLAPSE_TARGET_VALID: AtomicBool = AtomicBool::new(false);

/// The `CRBIInfo` pointers of the local player's model instances, slot-for-slot (zero = empty).
static PLAYER_RBI_INFOS: [AtomicUsize; PLAYER_MODEL_SLOTS] =
    [const { AtomicUsize::new(0) }; PLAYER_MODEL_SLOTS];

/// A carried model instance as the draws read it: its `CRBIInfo` pointer, and its solidity as `f32`
/// bits.
struct CarriedSlot {
    info: AtomicUsize,
    solid: AtomicU32,
}

/// The model instances the local player carries; the first [`CARRIED_LEN`] entries are valid.
static CARRIED: [CarriedSlot; CARRIED_INFO_SLOTS] = [const {
    CarriedSlot {
        info: AtomicUsize::new(0),
        solid: AtomicU32::new(0),
    }
}; CARRIED_INFO_SLOTS];
static CARRIED_LEN: AtomicUsize = AtomicUsize::new(0);

/// The same models with what the log names them by.
static CARRIED_MODELS: Mutex<Vec<CarriedModel>> = Mutex::new(Vec::new());

#[cfg(test)]
mod tests {
    use super::*;

    fn carried(info: usize, solid: f32) -> CarriedModel {
        CarriedModel {
            info,
            source: CarriedSource::KeptWeapon,
            model: 0,
            shown: true,
            solid,
        }
    }

    /// One test, since the registry is shared: a draw is the player's by its render info, carries the
    /// solidity it was published with, and is no longer the player's once the model is put away.
    #[test]
    fn a_draw_is_the_players_by_its_render_info() {
        let mut own = [0; PLAYER_MODEL_SLOTS];
        own[0] = 0x10;
        publish_player_rbi_infos(&own);
        let models = [carried(0x20, 0.0), carried(0, 1.0), carried(0x30, 0.5)];
        assert_eq!(publish_player_carried(&models), 2);
        let claim = |carried, solid| Some(PlayerDraw { carried, solid });
        assert_eq!(player_draw(0x10), claim(None, 0.0));
        assert_eq!(player_draw(0x20), claim(Some(0), 0.0));
        assert_eq!(player_draw(0x30), claim(Some(1), 0.5));
        assert_eq!(player_draw(0x40), None);
        assert_eq!(player_draw(0), None);
        assert_eq!(carried_models(), [models[0], models[2]]);

        assert_eq!(publish_player_carried(&[carried(0x30, 1.0)]), 1);
        assert_eq!(player_draw(0x20), None);
        assert_eq!(player_draw(0x30), claim(Some(0), 1.0));

        let many: Vec<_> = (1..=CARRIED_INFO_SLOTS + 5)
            .map(|i| carried(0x100 * i, 0.0))
            .collect();
        assert_eq!(publish_player_carried(&many), CARRIED_INFO_SLOTS);
    }
}
