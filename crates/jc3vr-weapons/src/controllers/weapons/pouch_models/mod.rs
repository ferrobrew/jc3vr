//! The game's models of what the body's pouches hold, drawn on the pouches: a grenade on the
//! grenade pouch, a C4 charge on the C4 pouch (or the detonator, once no charge is left to give),
//! and the held gun's magazine on the magazine pouch, so the player sees on Rico's body what a hand
//! reaching there takes. The magazine a hand takes from the pouch is drawn in that hand the same
//! way ([`hand_tick`]), and so is a shell or a revolver's cylinder of rounds, which the game has no
//! model of, with the casing the gun's ejection effect throws out as a stand-in. The belt pouch a
//! revolver is pushed onto draws a speedloader of the same casings ([`speedloader`]).
//!
//! Each model is an instance the payload owns, made from a model the game already holds for the
//! item's lifetime ([`ModelInstanceManager::CreateInstanceFromModel`]): the grenade weapon's
//! projectile model ([`ThrownGrenadeWeapon::m_PhysicalProjectileModel`]), the C4 weapon's in-hand
//! model ([`PlantedExplosiveWeapon::m_InactiveModelInstance`]), the C4 weapon's trigger model
//! ([`trigger_model`]), the gun's spare magazine prop's model ([`WeaponData::m_MagazineObject`],
//! [`RigidObject::m_Model`]), and the casing model, which the gun's effects keep in the game's
//! model cache while the gun is loaded ([`ModelInstanceManager::CreateInstanceFromHash`]). The
//! instance keeps its own reference to the model, and the engine's cull draws it once it is in the
//! world, with no physics and no game object behind it ([`owned`]). A gun's magazine on the belt
//! and in the hand are both such instances of its spare magazine's model, and either one keeps that
//! model for the weapon while the game respawns the spare after a magazine is dropped.
//!
//! The input tick ([`input_tick`]) places each model where its pouch is, in the character's model
//! space and relative to the bone its pouch rides, and keeps the last two ticks' placements. The
//! render frame ([`render_frame`]) draws it on that bone as the body is posed now, carried by the
//! character's interpolated world transform at the frame's interpolation fraction, or between the
//! two placements when the bone cannot be read, so it rides the body as the body is drawn rather
//! than a tick behind it (`docs/mod/rendering/render-time-anchoring.md`). A prop on the chest also
//! takes the presentation layer's edit of the sternum ([`drawn_sternum_delta`]), which bends the
//! drawn spine after the head's motion since the ticks. The magazine in the hand
//! is drawn where the reload draws the round in the hand at the same fraction
//! ([`reload::held_round_matrix`]), on the hand as it is drawn.
//!
//! The instances are created, shown, hidden, and released on the game thread before the world
//! update, as the engine requires. A model whose pouch is not offered is hidden, as is the hand's
//! magazine once the hand no longer holds it; every instance is released outside gameplay, when
//! the local player changes, when its source model changes (another gun's magazine), and when the
//! payload unloads.
//!
//! [`ModelInstanceManager::CreateInstanceFromModel`]: jc3gi::graphics_engine::model_instance::ModelInstanceManager::CreateInstanceFromModel
//! [`ModelInstanceManager::CreateInstanceFromHash`]: jc3gi::graphics_engine::model_instance::ModelInstanceManager::CreateInstanceFromHash
//! [`WeaponData::m_MagazineObject`]: jc3gi::equipment::weapon::WeaponData::m_MagazineObject
//! [`RigidObject::m_Model`]: jc3gi::physics::RigidObject::m_Model

use std::{
    collections::BTreeSet,
    ptr,
    sync::atomic::{AtomicBool, Ordering},
    time::Instant,
};

use glam::{EulerRot, Mat4, Quat, Vec3};
use jc3gi::{
    character::{
        character::{Character, SafeBoneIndex},
        inventory::WeaponSlot,
    },
    equipment::weapon::{PlantedExplosiveWeapon, ThrownGrenadeWeapon, WeaponBase},
    graphics_engine::model_instance::Model,
    types::shared_ptr::SharedPtr,
};
use jc3vr_body::controllers::{
    body::{mirror, mirror::SampleId, rig::frames::Frames},
    hands::{
        grip,
        late::{drawn_sternum_delta, lerp_transform},
    },
    physics::local_player::LocalPlayer,
};
use jc3vr_core::{game_ptr::GamePtr, game_tick::GameTick};
use jc3vr_input::frame::{Hand, Pose};
use parking_lot::Mutex;
use serde::Deserialize;

use crate::controllers::weapons::{
    c4::detonator::trigger_model,
    hold::tuning::HOLSTERS,
    inventory::slots,
    mirror::pouches_rendered,
    pouch_models::{
        attachments::{RenderSample, Sample, placement},
        owned::{OwnedModel, magazine_source, without_magazine_prop},
        speedloader::Speedloaders,
    },
    reload,
    reload::plan::{HandModel, MAX_HELD_ROUNDS, RoundModel},
};

pub(crate) mod attachments;
pub(crate) mod owned;
mod speedloader;

/// What a pouch holds, drawn on it.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum Prop {
    Grenade,
    Charge,
    Magazine,
    /// The C4 detonator, on the C4 pouch once no charge is left to give.
    Detonator,
}

impl Prop {
    pub const COUNT: usize = 4;

    pub const ALL: [Prop; Prop::COUNT] =
        [Prop::Grenade, Prop::Charge, Prop::Magazine, Prop::Detonator];

    pub const fn label(self) -> &'static str {
        match self {
            Prop::Grenade => "grenade",
            Prop::Charge => "C4 charge",
            Prop::Magazine => "magazine",
            Prop::Detonator => "C4 detonator",
        }
    }

    pub const fn index(self) -> usize {
        match self {
            Prop::Grenade => 0,
            Prop::Charge => 1,
            Prop::Magazine => 2,
            Prop::Detonator => 3,
        }
    }

    /// Where the prop's model sits on its pouch.
    pub fn placement(self) -> ModelPlacement {
        let tuning = &HOLSTERS.get().pouch_models;
        match self {
            Prop::Charge => tuning.charge,
            Prop::Grenade | Prop::Magazine | Prop::Detonator => tuning.model,
        }
    }

    fn bone(self) -> SafeBoneIndex {
        match self {
            Self::Magazine => SafeBoneIndex::HIPS,
            Self::Grenade | Self::Charge | Self::Detonator => SafeBoneIndex::STERNUM,
        }
    }

    /// The world-space edit that carries the prop from its bone as the tick posed it onto the bone
    /// as the presentation layer draws it at `dtf`: the chest's for the chest's props, whose spine
    /// the layer bends after the head's motion since the ticks, and none for the hips, which it
    /// leaves as the tick posed them.
    fn drawn_edit(self, dtf: f32) -> Option<Mat4> {
        match self {
            Self::Magazine => None,
            Self::Grenade | Self::Charge | Self::Detonator => drawn_sternum_delta(dtf),
        }
    }
}

/// Where an item sits on its pouch: +X right, +Y up the spine, and +Z back, given for the right
/// side and mirrored for the left.
///
/// The placement is relative to the pouch's centre, in the frame of the girdle the pouch rides, and
/// mirrored across the body's midline for the left side.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModelPlacement {
    /// How far the item sits from the pouch's centre.
    pub offset_m: Vec3,
    /// How the item is turned on the pouch: about X, then Y, then Z.
    ///
    /// The turn is from the girdle's axes.
    pub rotation_deg: Vec3,
}

/// A pouch to draw a model on this tick: its centre and the orientation of the girdle it rides, in
/// the cockpit frame, the side of the body it is on, and for the magazine, the gun whose magazine
/// it holds.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(crate) struct ShownPouch {
    pub prop: Prop,
    pub pouch: Pose,
    pub side: Hand,
    /// The weapon whose magazine the magazine pouch holds.
    pub weapon: Option<GamePtr<WeaponBase>>,
}

/// The round in the hand to draw this tick: the weapon it is for, and the model that draws it.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(crate) struct HandRequest {
    /// The weapon whose round the hand holds.
    pub weapon: GamePtr<WeaponBase>,
    pub model: HandModel,
}

/// The pouches' models' readout.
#[derive(Debug, Copy, Clone, PartialEq, Default)]
pub struct PouchModelsStatus {
    /// Whether each prop's model is drawn, by [`Prop::ALL`]'s order.
    pub shown: [bool; Prop::COUNT],
    /// Whether a magazine or a stand-in round is drawn in a hand.
    pub hand: bool,
    /// How many stand-in rounds are drawn in the hand: zero for a spare magazine or nothing.
    pub hand_rounds: usize,
    /// How many rounds each gun hand's speedloader on its belt pouch shows, by [`Hand::index`].
    pub(crate) speedloaders: [usize; 2],
    /// Instances created since the payload loaded.
    pub created: u64,
    /// Render frames that drew at least one model.
    pub drawn: u64,
}

pub fn status() -> PouchModelsStatus {
    STATE.lock().status
}

/// The model's transform in the frame of the pouch it sits on: `placement`'s offset and turn,
/// mirrored across the body's midline for the left side.
pub fn on_pouch(placement: &ModelPlacement, side: Hand) -> Mat4 {
    let (offset, rotation) = match side {
        Hand::Right => (placement.offset_m, placement.rotation_deg),
        Hand::Left => (
            placement.offset_m * Vec3::new(-1.0, 1.0, 1.0),
            placement.rotation_deg * Vec3::new(1.0, -1.0, -1.0),
        ),
    };
    let r = rotation * (std::f32::consts::PI / 180.0);
    Mat4::from_rotation_translation(Quat::from_euler(EulerRot::XYZ, r.x, r.y, r.z), offset)
}

/// The displayed model origin in the cockpit frame, including its configured model-space offset.
pub(crate) fn display_centre(
    pouch: Pose,
    placement: &ModelPlacement,
    side: Hand,
    scale: f32,
) -> Vec3 {
    pouch.position + pouch.orientation * on_pouch(placement, side).w_axis.truncate() / scale
}

/// The model's world matrix at the interpolation fraction `dtf`: its placement in the character's
/// model space between the last two ticks', carried by the character's world transform between its
/// last two ticks'.
pub(crate) fn render_matrix(character: [Mat4; 2], local: [Mat4; 2], dtf: f32) -> Option<Mat4> {
    let matrix = render_transform(character, dtf) * render_transform(local, dtf);
    matrix.is_finite().then_some(matrix)
}

/// Carry a bone-relative pouch with the current solved posture and the rendered root transform.
pub(crate) fn bone_render_matrix(
    character: [Mat4; 2],
    bone: Mat4,
    local: Mat4,
    dtf: f32,
) -> Option<Mat4> {
    let matrix = render_character(character, dtf)? * bone * local;
    matrix.is_finite().then_some(matrix)
}

/// The character transform shared by the render placement and its diagnostic plane.
pub(crate) fn render_character(character: [Mat4; 2], dtf: f32) -> Option<Mat4> {
    let matrix = render_transform(character, dtf);
    matrix.is_finite().then_some(matrix)
}

/// Place the pouches' models for the tick: show each prop in `shown` on its pouch, carried into the
/// character's model space by `frames`, and hide the rest.
pub(crate) fn input_tick(game: &GameTick<'_>, frames: Option<Frames>, shown: &[ShownPouch]) {
    let owner = if jc3vr_core::hooks::in_gameplay() {
        LocalPlayer::get(game)
    } else {
        None
    };
    let mut state = STATE.lock();
    let (Some(mut local_player), Some(frames)) = (owner, frames) else {
        // Outside gameplay the world the instances live in may be torn down, so they go with it.
        unsafe { state.release_all() };
        return;
    };
    let owner = local_player.character_mut();
    ensure_cleanup();
    let owner_id = owner as *const Character as usize;
    if state.owner != Some(owner_id) {
        unsafe { state.release_all() };
        state.owner = Some(owner_id);
    }
    // The reload asks for the magazine in the hand on every tick it holds one, after this one; a
    // tick it did not ask on (the reload stood down) hides it.
    if state.hand_sequence != state.input_sequence {
        unsafe { state.hide_hand() };
    }
    state.input_sequence = state.input_sequence.wrapping_add(1);
    let mut attachments = Sample {
        id: SampleId {
            owner: owner_id,
            epoch: state.epoch,
            sequence: state.input_sequence,
        },
        at: Instant::now(),
        character: frames.character,
        attachments: Vec::new(),
    };
    let hand = *state.hand_spare();
    for prop in Prop::ALL {
        let wanted = shown.iter().find(|s| s.prop == prop);
        let slot = &mut state.slots[prop.index()];
        if let Some(wanted) = wanted
            && slot.owned.weapon() != wanted.weapon
        {
            unsafe { slot.release() };
            unsafe { slot.owned.retarget(wanted.weapon) };
        }
        // The owned instances keep their model while the game respawns a dropped magazine's prop.
        let model =
            wanted.and_then(|s| unsafe { source_model(owner, prop, s.weapon, &slot.owned, &hand) });
        let source = model.map(|model| unsafe { (*model).px } as usize);
        let mut attachment = placement(prop, wanted, source, &frames, &prop.placement());
        let local = attachment.local.ok();
        let previous_source = slot.owned.model();
        let previously_visible = slot.owned.visible();
        let created = match (model, local) {
            (Some(model), Some(local)) => unsafe {
                slot.show(model, local, Mat4::from(owner.m_WorldMatrixT1))
            },
            _ => {
                unsafe { slot.hide() };
                false
            }
        };
        slot.bone_local = local.and_then(|local| {
            // SAFETY: the game stage owns this live character observation.
            let bone = unsafe { grip::bone_model_pose(owner, prop.bone()) }?;
            let bone = bone.to_mat4();
            let local = bone.inverse() * local;
            local.is_finite().then_some(local)
        });
        let visible = slot.owned.visible();
        if previously_visible != visible || previous_source != slot.owned.model() {
            mirror::clear_pouch_render();
        }
        state.status.created += u64::from(created);
        state.status.shown[prop.index()] = visible;
        attachment.visible = visible;
        attachments.attachments.push(attachment);
    }
    state.attachments = Some(attachments);
    let character = Mat4::from(owner.m_WorldMatrixT1);
    // SAFETY: the game thread before the world update; the reload names the local player's
    // weapons it reloads this tick.
    let created = unsafe {
        state
            .speedloaders
            .input_tick(reload::belt_speedloaders(), &frames, character)
    };
    state.status.created += created;
    state.status.speedloaders = state.speedloaders.shown();
}

/// Draw the round `request` asks for in the hand holding a round from its pouch, or with `None`,
/// in no hand: the gun's spare magazine model, or the stand-in round model, one instance per round
/// the hand holds. Returns whether the instances draw it; when they do not (no local player the
/// pouches' models follow, no magazine model for the gun, or the stand-in not in the game's model
/// cache), the reload draws the round in the hand with the gun's own part, if it has one. The
/// reload places it each frame ([`reload::held_round_matrix`]).
///
/// # Safety
///
/// The request's weapon is a live weapon of the local player.
pub(crate) unsafe fn hand_tick(game: &GameTick<'_>, request: Option<HandRequest>) -> bool {
    let mut state = STATE.lock();
    let owner = state
        .owner
        .and_then(|_| LocalPlayer::get(game))
        .filter(|owner| state.owner == Some(owner.address()));
    let (Some(mut local_player), Some(request)) = (owner, request) else {
        unsafe { state.hide_hand() };
        return false;
    };
    let owner = local_player.character_mut();
    state.hand_sequence = state.input_sequence;
    let world = Mat4::from(owner.m_WorldMatrixT1);
    let weapon = request.weapon;
    let round = match request.model {
        HandModel::Spare => None,
        HandModel::Round(round) => Some(round),
    };
    // A spare magazine's instance and a stand-in round's are never the same model, so a change
    // between them starts the hand afresh.
    if state.hand_round != round.is_some() {
        unsafe { state.release_hand() };
        state.hand_round = round.is_some();
    }
    for owned in &mut state.hand {
        unsafe { owned.retarget(Some(weapon)) };
    }
    let shown = match round {
        None => unsafe { state.show_spare(weapon, world) },
        Some(round) => unsafe { state.show_rounds(weapon, round, world) },
    };
    if shown.is_none() {
        unsafe { state.hide_hand() };
        let unlogged = match round {
            None => unsafe { without_magazine_prop(weapon) }
                .filter(|name_hash| state.without_prop.insert(*name_hash))
                .map(|name_hash| (name_hash, "the held gun has no spare magazine model")),
            Some(round) => state.uncached_rounds.insert(round.name_hash).then_some((
                round.name_hash,
                "the stand-in round model is not in the model cache",
            )),
        };
        if let Some((hash, why)) = unlogged {
            tracing::info!(
                target: "controllers",
                hash = format_args!("{hash:#010x}"),
                "pouch models: {why} to draw in the hand"
            );
        }
        return false;
    }
    state.status.hand = true;
    state.status.hand_rounds = round.map_or(0, |r| r.count);
    true
}

/// Whether a magazine of the gun at `weapon` would be drawn in the hand by an instance of its
/// magazine model ([`hand_tick`]).
///
/// # Safety
///
/// As [`hand_tick`].
pub(crate) unsafe fn hand_draws(weapon: GamePtr<WeaponBase>) -> bool {
    let state = STATE.lock();
    state.owner.is_some()
        && unsafe {
            magazine_source(
                weapon,
                [
                    state.hand_spare(),
                    &state.slots[Prop::Magazine.index()].owned,
                ],
            )
        }
        .is_some()
}

/// Draw the pouches' models at the frame's interpolation fraction `dtf`. Called once per rendered
/// frame, before the engine's render update culls and draws the frame.
///
/// # Safety
///
/// The game thread, before the world update.
pub unsafe fn render_frame(dtf: f32) {
    mirror::clear_pouch_render();
    let mut state = STATE.lock();
    state.render_sequence = state.render_sequence.wrapping_add(1);
    if state.attachments.is_none() {
        return;
    }
    // The render update has no game tick: the game thread, outside the world update.
    let Some(owner) = (unsafe { Character::GetLocalPlayerCharacter().as_mut() }) else {
        unsafe { state.release_all() };
        return;
    };
    let owner_id = owner as *const Character as usize;
    let character = [
        Mat4::from(owner.m_WorldMatrixT0),
        Mat4::from(owner.m_WorldMatrixT1),
    ];
    if state.owner != Some(owner_id) {
        unsafe { state.release_all() };
        return;
    }
    let id = SampleId {
        owner: owner_id,
        epoch: state.epoch,
        sequence: state.render_sequence,
    };
    let mut sample = state.attachments.as_ref().and_then(|input| {
        RenderSample::new(id, input, render_character(character, dtf)?, Instant::now())
    });
    let mut drew = false;
    for prop in Prop::ALL {
        let slot = &state.slots[prop.index()];
        if !slot.owned.visible() {
            continue;
        }
        let Some(local) = slot.local else {
            continue;
        };
        let bone = slot.bone_local.and_then(|local| {
            // SAFETY: this is the live local character, observed on the render thread.
            let bone = unsafe { grip::bone_model_pose(owner, prop.bone()) }?;
            let bone = bone.to_mat4();
            bone_render_matrix(character, bone, local, dtf)
        });
        let Some(matrix) = bone.or_else(|| render_matrix(character, local, dtf)) else {
            continue;
        };
        let matrix = prop.drawn_edit(dtf).map_or(matrix, |edit| edit * matrix);
        // SAFETY: the game thread, outside the world update.
        if !unsafe { slot.owned.push(matrix) } {
            continue;
        }
        if let (Some(sample), Some(model)) = (&mut sample, slot.owned.model()) {
            sample.applied(prop, model, matrix);
        }
        drew = true;
    }
    // SAFETY: the game thread, outside the world update.
    drew |= unsafe { state.speedloaders.render_frame(character, dtf) };
    // The round in the hand rides the hand as it is drawn, where the reload draws its round, each
    // of a group at its own place round the group's axis.
    if let Some(weapon) = state.hand[0].weapon().filter(|_| state.hand[0].visible())
        && let Some(matrix) = reload::held_round_matrix(weapon, dtf)
    {
        for (owned, offset) in state.hand.iter().zip(state.hand_offsets) {
            // SAFETY: the game thread, outside the world update.
            drew |= unsafe { owned.push(matrix * Mat4::from_translation(offset)) };
        }
    }
    state.status.drawn += u64::from(drew);
    drop(state);
    if let Some(sample) = sample {
        pouches_rendered(&sample);
    }
}

/// Release every instance.
///
/// # Safety
///
/// The game thread, before the world update.
pub(crate) unsafe fn stand_down() {
    unsafe { STATE.lock().release_all() };
}

fn render_transform(transforms: [Mat4; 2], dtf: f32) -> Mat4 {
    let t = if dtf.is_finite() {
        dtf.clamp(0.0, 1.0)
    } else {
        1.0
    };
    lerp_transform(transforms[0], transforms[1], t)
}

/// One prop's instance and its placements.
#[derive(Debug, Copy, Clone, Default)]
struct Slot {
    owned: OwnedModel,
    bone_local: Option<Mat4>,
    /// The placement in the character's model space on the last two ticks, older first.
    local: Option<[Mat4; 2]>,
}

impl Slot {
    const EMPTY: Slot = Slot {
        owned: OwnedModel::EMPTY,
        bone_local: None,
        local: None,
    };

    /// Show the instance of `model` at `local`, making it first (at `local` carried by
    /// `character`, the character's latest world transform) or remaking it when its model changed.
    /// Returns whether it made an instance.
    ///
    /// # Safety
    ///
    /// The game thread, before the world update; `model` is a live shared model.
    unsafe fn show(
        &mut self,
        model: *const SharedPtr<Model>,
        local: Mat4,
        character: Mat4,
    ) -> bool {
        let was_visible = self.owned.visible();
        let Some(created) = (unsafe { self.owned.show(model, character * local) }) else {
            return false;
        };
        // A model shown afresh starts at its new place rather than sweeping from its last.
        if !was_visible || created {
            self.local = None;
        }
        self.local = Some(match self.local {
            Some([_, last]) => [last, local],
            None => [local, local],
        });
        created
    }

    /// Hide the instance, keeping it for when its pouch comes back.
    ///
    /// # Safety
    ///
    /// The game thread, before the world update.
    unsafe fn hide(&mut self) {
        unsafe { self.owned.hide() };
        self.local = None;
        self.bone_local = None;
    }

    /// Release the instance.
    ///
    /// # Safety
    ///
    /// The game thread, before the world update.
    unsafe fn release(&mut self) {
        unsafe { self.owned.release() };
        *self = Slot::EMPTY;
    }
}

struct State {
    slots: [Slot; Prop::COUNT],
    /// The round in the hand ([`hand_tick`]): the spare magazine in the first, or the stand-in
    /// rounds of a group, one per instance.
    hand: [OwnedModel; MAX_HELD_ROUNDS],
    /// Each hand instance's offset from the group's axis, in the model's own frame.
    hand_offsets: [Vec3; MAX_HELD_ROUNDS],
    /// Whether the hand's instances are of the stand-in round model rather than a spare magazine.
    hand_round: bool,
    /// The input tick [`hand_tick`] last showed the magazine in the hand on.
    hand_sequence: u64,
    /// The weapons, by name hash, already logged as having no spare magazine model.
    without_prop: BTreeSet<u32>,
    /// The stand-in round models, by name hash, already logged as not in the model cache.
    uncached_rounds: BTreeSet<u32>,
    /// The speedloaders on the belt pouches revolvers are pushed onto.
    speedloaders: Speedloaders,
    status: PouchModelsStatus,
    attachments: Option<Sample>,
    /// The address of the character the instances were made for, an identity only.
    owner: Option<usize>,
    epoch: u64,
    input_sequence: u64,
    render_sequence: u64,
}

impl State {
    /// # Safety
    ///
    /// The game thread, before the world update.
    unsafe fn release_all(&mut self) {
        for slot in &mut self.slots {
            unsafe { slot.release() };
        }
        unsafe { self.release_hand() };
        unsafe { self.speedloaders.release() };
        self.status.shown = [false; Prop::COUNT];
        self.status.speedloaders = [0; 2];
        self.attachments = None;
        self.owner = None;
        self.epoch = self.epoch.wrapping_add(1);
        mirror::clear_pouch_render();
    }

    /// The hand's instance a spare magazine model can be kept from: the first, while it is a spare
    /// magazine's.
    fn hand_spare(&self) -> &OwnedModel {
        if self.hand_round {
            &OwnedModel::EMPTY
        } else {
            &self.hand[0]
        }
    }

    /// Show the spare magazine of the gun at `weapon` in the hand, in the first instance. Returns
    /// whether it made an instance, or `None` without a model to draw.
    ///
    /// # Safety
    ///
    /// The game thread, before the world update; `weapon` is a live weapon of the local player.
    unsafe fn show_spare(&mut self, weapon: GamePtr<WeaponBase>, world: Mat4) -> Option<bool> {
        let belt = self.slots[Prop::Magazine.index()].owned;
        let model = unsafe { magazine_source(weapon, [&self.hand[0], &belt]) }?;
        let created = unsafe { self.hand[0].show(model, world) }?;
        for owned in &mut self.hand[1..] {
            unsafe { owned.hide() };
        }
        self.hand_offsets = [Vec3::ZERO; MAX_HELD_ROUNDS];
        self.status.created += u64::from(created);
        Some(created)
    }

    /// Show `round`'s group in the hand: the first instance from the game's model cache, and the
    /// rest from its reference. Returns whether it made an instance, or `None` while the model is
    /// not cached.
    ///
    /// # Safety
    ///
    /// The game thread, before the world update; `weapon` is a live weapon of the local player.
    unsafe fn show_rounds(
        &mut self,
        weapon: GamePtr<WeaponBase>,
        round: RoundModel,
        world: Mat4,
    ) -> Option<bool> {
        let mut created = unsafe { self.hand[0].show_cached(round.name_hash, world) }?;
        let model = self.hand[0].kept_for(Some(weapon))?;
        let mut offsets = [Vec3::ZERO; MAX_HELD_ROUNDS];
        for (offset, place) in offsets.iter_mut().zip(round.offsets()) {
            *offset = place;
        }
        for (i, owned) in self.hand.iter_mut().enumerate().skip(1) {
            if i < round.count {
                created |= unsafe { owned.show(model, world) } == Some(true);
            } else {
                unsafe { owned.hide() };
            }
        }
        self.hand_offsets = offsets;
        self.status.created += u64::from(created);
        Some(created)
    }

    /// Hide every instance in the hand, keeping them.
    ///
    /// # Safety
    ///
    /// The game thread, before the world update.
    unsafe fn hide_hand(&mut self) {
        for owned in &mut self.hand {
            unsafe { owned.hide() };
        }
        self.status.hand = false;
        self.status.hand_rounds = 0;
    }

    /// Release every instance in the hand.
    ///
    /// # Safety
    ///
    /// The game thread, before the world update.
    unsafe fn release_hand(&mut self) {
        for owned in &mut self.hand {
            unsafe { owned.release() };
        }
        self.hand_offsets = [Vec3::ZERO; MAX_HELD_ROUNDS];
        self.hand_round = false;
        self.status.hand = false;
        self.status.hand_rounds = 0;
    }
}

static STATE: Mutex<State> = Mutex::new(State {
    slots: [Slot::EMPTY; Prop::COUNT],
    hand: [OwnedModel::EMPTY; MAX_HELD_ROUNDS],
    hand_offsets: [Vec3::ZERO; MAX_HELD_ROUNDS],
    hand_round: false,
    hand_sequence: 0,
    without_prop: BTreeSet::new(),
    uncached_rounds: BTreeSet::new(),
    speedloaders: Speedloaders::EMPTY,
    status: PouchModelsStatus {
        shown: [false; Prop::COUNT],
        hand: false,
        hand_rounds: 0,
        speedloaders: [0; 2],
        created: 0,
        drawn: 0,
    },
    attachments: None,
    owner: None,
    epoch: 0,
    input_sequence: 0,
    render_sequence: 0,
});

static CLEANUP_REGISTERED: AtomicBool = AtomicBool::new(false);

/// Release the instances when the payload unloads, once one may exist.
fn ensure_cleanup() {
    if !CLEANUP_REGISTERED.swap(true, Ordering::AcqRel) {
        jc3vr_core::lifecycle::on_cleanup(|_renderer| {
            // SAFETY: the shutdown cleanups run on the game thread, outside the game's update.
            unsafe { STATE.lock().release_all() };
        });
    }
}

/// The model `prop` is drawn with for `owner`: the grenade weapon's projectile model, the C4
/// weapon's in-hand model or its trigger model, or a magazine model of the gun at `weapon`
/// ([`magazine_source`]). While the source is missing (a gun's spare magazine is respawned a while
/// after each one it drops), the model `own` (the prop's instance) or, for a magazine, `hand` (the
/// hand's) already holds for the same weapon; `None` without either.
///
/// # Safety
///
/// `owner` must be the live local player character, and `weapon` null or a live weapon of its, on
/// the game thread before the world update.
unsafe fn source_model(
    owner: &Character,
    prop: Prop,
    weapon: Option<GamePtr<WeaponBase>>,
    own: &OwnedModel,
    hand: &OwnedModel,
) -> Option<*const SharedPtr<Model>> {
    if prop == Prop::Magazine {
        return unsafe { magazine_source(weapon?, [own, hand]) };
    }
    unsafe { game_model(owner, prop) }.or_else(|| own.kept_for(weapon))
}

/// The grenade weapon's projectile model, or the C4 weapon's in-hand model or trigger model, for
/// `owner`.
///
/// # Safety
///
/// As [`source_model`].
unsafe fn game_model(owner: &Character, prop: Prop) -> Option<*const SharedPtr<Model>> {
    let model: *const SharedPtr<Model> = match prop {
        Prop::Grenade => {
            let weapon = unsafe { slot_weapon(owner, WeaponSlot::E_SLOT_HAND_GRENADE) }?;
            let grenade = unsafe { &*ptr::from_ref(weapon).cast::<ThrownGrenadeWeapon>() };
            &grenade.m_PhysicalProjectileModel
        }
        Prop::Charge => {
            let weapon = unsafe { slot_weapon(owner, WeaponSlot::E_SLOT_PLANTED_EXPLOSIVE) }?;
            let c4 = unsafe { &*ptr::from_ref(weapon).cast::<PlantedExplosiveWeapon>() };
            &c4.m_InactiveModelInstance
        }
        Prop::Detonator => {
            let weapon = unsafe { slot_weapon(owner, WeaponSlot::E_SLOT_PLANTED_EXPLOSIVE) }?;
            return unsafe { trigger_model(weapon) };
        }
        Prop::Magazine => return None,
    };
    (!unsafe { (*model).px }.is_null()).then_some(model)
}

/// The weapon in `owner`'s `slot`.
unsafe fn slot_weapon(owner: &Character, slot: WeaponSlot) -> Option<&WeaponBase> {
    Some(unsafe { slots::weapon(&owner.m_Inventory, slot)?.as_ref() })
}

#[cfg(test)]
mod tests {
    use jc3vr_view::controllers::cockpit::CockpitTransform;

    use super::*;
    use crate::test_support::ptr_at;

    const PLACEMENT: ModelPlacement = ModelPlacement {
        offset_m: Vec3::new(0.03, 0.01, -0.02),
        rotation_deg: Vec3::new(10.0, 20.0, 30.0),
    };

    #[test]
    fn the_left_pouch_mirrors_the_right() {
        let right = on_pouch(&PLACEMENT, Hand::Right);
        let left = on_pouch(&PLACEMENT, Hand::Left);
        let mirror = Mat4::from_scale(Vec3::new(-1.0, 1.0, 1.0));
        // Reflecting the right side's placement across the midline gives the left side's.
        let reflected = mirror * right * mirror;
        for (a, b) in reflected.to_cols_array().iter().zip(left.to_cols_array()) {
            assert!((a - b).abs() < 1e-5, "{reflected} vs {left}");
        }
    }

    #[test]
    fn the_charge_lies_flat_on_the_chest_facing_forward_on_either_side() {
        for side in Hand::BOTH {
            let on = on_pouch(&Prop::Charge.placement(), side);
            // The model's up, its face, points forward out of the chest (the girdle's -Z).
            let face = on.transform_vector3(Vec3::Y);
            assert!(face.distance(Vec3::NEG_Z) < 1e-5, "{side:?}: {face}");
            assert_eq!(on.w_axis.truncate(), Vec3::ZERO);
        }
    }

    #[test]
    fn the_detonator_stands_upright_on_the_chest_on_either_side() {
        for side in Hand::BOTH {
            let on = on_pouch(&Prop::Detonator.placement(), side);
            // The trigger model stands along its +Y, which stays up the spine.
            let up = on.transform_vector3(Vec3::Y);
            assert!(up.distance(Vec3::Y) < 1e-5, "{side:?}: {up}");
        }
    }

    #[test]
    fn a_zero_placement_sits_on_the_pouch() {
        let zero = ModelPlacement {
            offset_m: Vec3::ZERO,
            rotation_deg: Vec3::ZERO,
        };
        for side in Hand::BOTH {
            assert_eq!(on_pouch(&zero, side), Mat4::IDENTITY);
        }
    }

    #[test]
    fn the_interaction_center_matches_the_displayed_origin_at_each_world_scale() {
        let pouch = Pose {
            position: Vec3::new(0.2, 0.9, -0.1),
            orientation: Quat::from_rotation_x(0.6),
        };
        for scale in [0.7, 1.0, 1.5] {
            let frames = Frames {
                cockpit: CockpitTransform {
                    head_world: Vec3::new(20.0, 4.0, -8.0),
                    head_cockpit: Vec3::Y * 1.7,
                    body: Quat::from_rotation_y(0.8),
                    world_scale: scale,
                },
                character: Mat4::IDENTITY,
            };
            for side in Hand::BOTH {
                let shown = ShownPouch {
                    prop: Prop::Magazine,
                    pouch,
                    side,
                    weapon: Some(ptr_at(1)),
                };
                let placed = placement(Prop::Magazine, Some(&shown), Some(7), &frames, &PLACEMENT);
                let visible_origin = placed.local.unwrap().w_axis.truncate();
                let target = display_centre(pouch, &PLACEMENT, side, scale);
                assert!(
                    frames
                        .cockpit
                        .point_to_world(target)
                        .abs_diff_eq(visible_origin, 1.0e-5)
                );
            }
        }
    }

    #[test]
    fn a_pouch_follows_a_bending_bone_without_interpolating_the_posture_twice() {
        let input_bone = Mat4::from_translation(Vec3::Y);
        let pouch = Mat4::from_translation(Vec3::new(0.15, 1.0, -0.12));
        let local = input_bone.inverse() * pouch;
        let bent =
            Mat4::from_rotation_translation(Quat::from_rotation_x(0.7), Vec3::new(0.0, 0.8, -0.2));
        let character = [Mat4::IDENTITY, Mat4::from_translation(Vec3::X * 3.0)];
        for fraction in [0.0, 0.5, 1.0] {
            let shown = bone_render_matrix(character, bent, local, fraction).unwrap();
            let expected = render_character(character, fraction).unwrap() * bent * local;
            assert!(shown.abs_diff_eq(expected, 1.0e-5));
            assert!(!shown.abs_diff_eq(
                render_character(character, fraction).unwrap() * pouch,
                1.0e-4
            ));
        }
    }

    #[test]
    fn the_model_rides_the_interpolated_body() {
        let character = [
            Mat4::from_translation(Vec3::new(0.0, 0.0, 0.0)),
            Mat4::from_rotation_translation(Quat::from_rotation_y(0.4), Vec3::new(2.0, 0.0, 0.0)),
        ];
        let local = [
            Mat4::from_translation(Vec3::new(0.1, 1.2, -0.1)),
            Mat4::from_translation(Vec3::new(0.1, 1.0, -0.1)),
        ];
        let start = render_matrix(character, local, 0.0).unwrap();
        assert!((start.w_axis.truncate() - Vec3::new(0.1, 1.2, -0.1)).length() < 1e-5);
        let end = render_matrix(character, local, 1.0).unwrap();
        let expected = character[1].transform_point3(Vec3::new(0.1, 1.0, -0.1));
        assert!((end.w_axis.truncate() - expected).length() < 1e-5);
        // Halfway, the model is between the two, with the body.
        let half = render_matrix(character, local, 0.5).unwrap();
        let body = lerp_transform(character[0], character[1], 0.5);
        let expected = body.transform_point3(Vec3::new(0.1, 1.1, -0.1));
        assert!((half.w_axis.truncate() - expected).length() < 1e-5);
        // A fraction out of range or unreadable is clamped to a tick.
        assert_eq!(render_matrix(character, local, 3.0), Some(end));
        assert_eq!(render_matrix(character, local, f32::NAN), Some(end));
    }
}
