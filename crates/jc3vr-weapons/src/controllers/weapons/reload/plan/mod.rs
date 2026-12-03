//! Which weapons the true reload reloads, and how: what each loads, where, and how its action is
//! worked. Pure.
//!
//! A weapon is reloaded by hand when it is wielded in the hands, has a magazine limit, is not one
//! of the game's untimed reloads, and is of a class with something to load: the pistols, SMGs,
//! rifles, shotguns, sniper rifles, grenade and rocket launchers, the mortar, and the revolvers.
//! The minigun, the mounted guns, and the special weapons keep the game's reload. The wells table
//! ([`crate::controllers::weapons::reload::wells`]) says what a weapon loads, where its well is
//! in the gun's model frame, and how its action is worked; a weapon it lacks takes its class's
//! defaults and a well at the configured offset from the holding wrist.

use glam::{Quat, Vec3};
use jc3gi::equipment::weapon::WeaponClass;
use jc3vr_core::hash::hashlittle;

use crate::controllers::weapons::reload::{
    chamber::ActionKind,
    wells::{RoundEntry, WellEntry, WellKind},
};

/// The most rounds a hand holds at once: a revolver's cylinder.
pub(crate) const MAX_HELD_ROUNDS: usize = 6;

/// What a weapon loads.
#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash)]
pub enum LoadKind {
    /// A magazine, ejected and replaced whole.
    Magazine,
    /// One shell per load.
    Shell,
    /// A round into the muzzle.
    Rocket,
    /// A revolver's cylinder, loaded whole.
    Cylinder,
}

impl LoadKind {
    pub const fn label(self) -> &'static str {
        match self {
            LoadKind::Magazine => "magazine",
            LoadKind::Shell => "shell",
            LoadKind::Rocket => "rocket",
            LoadKind::Cylinder => "cylinder",
        }
    }

    /// Whether the load can be ejected: a magazine. A revolver has no magazine prop to drop, and a
    /// speedloader loads its cylinder over the rounds in it.
    pub const fn ejects(self) -> bool {
        matches!(self, LoadKind::Magazine)
    }

    /// Whether the well of a gun of this kind, its magazine `out` or not, is occupied: a magazine
    /// still in the gun, which has to leave before a fresh one can seat.
    pub(crate) const fn well_occupied(self, out: bool) -> bool {
        self.ejects() && !out
    }

    /// Whether the gun shows its round part on its own once no round is in the hand: a magazine
    /// while it is in the gun, and a rocket while the launcher holds one, which the launcher's own
    /// update shows and hides with its magazine.
    pub(crate) const fn part_shown(self, out: bool, magazine: i32) -> bool {
        match self {
            LoadKind::Rocket => magazine > 0,
            LoadKind::Magazine | LoadKind::Shell | LoadKind::Cylinder => !out,
        }
    }
}

/// Where a gun takes its rounds, in the gun's model frame, or in the holding wrist's frame for a
/// weapon with no table entry.
#[derive(Debug, Copy, Clone, PartialEq)]
pub enum WellFrame {
    Gun {
        mouth: Vec3,
        axis: Vec3,
    },
    /// The configured offset from the wrist, the axis up through the hand.
    Wrist {
        offset: Vec3,
    },
}

/// How a weapon is reloaded.
#[derive(Debug, Copy, Clone, PartialEq)]
pub struct ReloadPlan {
    pub load: LoadKind,
    pub action: ActionKind,
    pub well: WellFrame,
    /// The action's handle in the gun's model frame, when known.
    pub handle: Option<Vec3>,
    pub travel_m: f32,
    /// For a weapon whose round is a separate model part (a magazine, the UPU-210's cartridge,
    /// the Hydra's pod, or a launcher's rocket), the top of the part from its origin along
    /// [`part_axis`](Self::part_axis), metres.
    pub part_top_m: Option<f32>,
    /// The direction the round part travels into the gun, in the part's own frame, which is the
    /// gun's model frame for the round parts the table measures: the well's insertion axis, or
    /// +Y without one.
    pub part_axis: Vec3,
    /// For a magazine whose gun has a spare magazine model that depicts it, the top of that model
    /// centred across it, in the model's own frame, metres: what the magazine in the hand is
    /// drawn with.
    pub spare_top_m: Option<Vec3>,
    /// For a shell or a cylinder, which the game has no model of a loose round for, the stand-in
    /// model the round in the hand is drawn with.
    pub round: Option<RoundModel>,
    /// A launcher: a grenade launcher, a rocket launcher, or the mortar. Its round is caught by
    /// the well at the launcher capture radius and angle, since a launcher's well is large and
    /// awkward to reach with the other hand.
    pub launcher: bool,
    /// A launcher of one round (the UPU-210's cartridge, the Hydra's pod, a rocket launcher, or
    /// the mortar), whose spent round does not hold the well: a fresh one seats in its place. A
    /// launcher with a magazine of several rounds, the Bildt Negotiator, has its empty magazine
    /// knocked out, ejected, or pulled first, as a gun's is, which is how the game's own reload of
    /// it swaps its magazine.
    pub spent_round_replaced: bool,
}

impl ReloadPlan {
    /// The model a round taken from the pouch is drawn with in the hand, and how it lies: the
    /// gun's spare magazine model for a magazine that has one, the stand-in round model for a
    /// shell or a cylinder, or `None`, which leaves the round to the gun's own part, if any.
    pub(crate) fn hand_round(&self) -> Option<HandRound> {
        match (self.spare_top_m, self.round) {
            (Some(top), _) => Some(HandRound {
                model: HandModel::Spare,
                top,
                axis: self.part_axis,
                in_gun: Quat::IDENTITY,
            }),
            (None, Some(round)) => Some(HandRound {
                model: HandModel::Round(round),
                top: round.top,
                axis: round.axis,
                in_gun: Quat::from_rotation_arc(round.axis, self.part_axis),
            }),
            (None, None) => None,
        }
    }

    /// The plan with no action worked by hand: every action is [`ActionKind::None`], so the gun
    /// chambers its first round as its magazine seats, as a launcher or a revolver does, and
    /// nothing waits on a slide, a charging handle, a bolt, or a pump.
    pub(crate) fn cocked(self) -> Self {
        Self {
            action: ActionKind::None,
            ..self
        }
    }

    /// The plan as the hand-worked action switch has it: unchanged when the hand works the
    /// action, [cocked](Self::cocked) otherwise.
    pub(crate) fn with_action_switch(self, hand_worked: bool) -> Self {
        if hand_worked { self } else { self.cocked() }
    }
}

/// The stand-in model of a loose round, from the wells table ([`RoundEntry`]): a casing, or a
/// ring of them for a revolver's cylinder.
#[derive(Debug, Copy, Clone, PartialEq)]
pub struct RoundModel {
    /// The compiled-name hash the game's model cache holds the model under.
    pub name_hash: u32,
    /// The round's feed end, centred across it, in the model's own frame, metres.
    pub top: Vec3,
    /// The direction the round travels into the gun, in the model's own frame, unit length.
    pub axis: Vec3,
    pub radius_m: f32,
    /// How many rounds the hand holds, `1..=MAX_HELD_ROUNDS`.
    pub count: usize,
    /// The ring the rounds stand on around the group's axis, metres; zero for one round.
    pub(crate) ring_m: f32,
}

impl RoundModel {
    /// The model from a table entry, or `None` when the entry has no complete, finite model.
    pub(crate) fn from_entry(entry: &RoundEntry) -> Option<Self> {
        let axis = entry.round_axis?.try_normalize()?;
        let top = entry.round_top_m.filter(|t| t.is_finite())?;
        let radius_m = entry.round_radius_m.filter(|r| r.is_finite() && *r > 0.0)?;
        let ring_m = entry.round_ring_m.filter(|r| r.is_finite() && *r >= 0.0)?;
        let count = usize::try_from(entry.round_count?).ok()?;
        Some(Self {
            name_hash: hashlittle(entry.round_model.as_ref()?.as_bytes()),
            top,
            axis,
            radius_m,
            count: count.clamp(1, MAX_HELD_ROUNDS),
            ring_m,
        })
    }

    /// How far the group reaches from its axis: from the palm to the group's axis, for a group
    /// whose side lies in the palm.
    pub fn half_width_m(&self) -> f32 {
        self.ring_m + self.radius_m
    }

    /// Each round's offset from the group's axis, in the model's own frame: evenly round the ring,
    /// square to the axis.
    pub fn offsets(&self) -> impl Iterator<Item = Vec3> + use<> {
        let across = self.axis.any_orthonormal_vector();
        let (axis, ring, count) = (self.axis, self.ring_m, self.count);
        (0..count).map(move |i| {
            let turn = std::f32::consts::TAU * i as f32 / count as f32;
            Quat::from_axis_angle(axis, turn) * across * ring
        })
    }
}

/// What draws a round in the hand.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(crate) enum HandModel {
    /// The gun's spare magazine model.
    Spare,
    /// The stand-in round model.
    Round(RoundModel),
}

/// A round in the hand drawn by an instance of a model separate from the gun.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(crate) struct HandRound {
    pub model: HandModel,
    /// The round's feed end, centred across it, in the model's own frame, metres.
    pub top: Vec3,
    /// The direction the round travels into the gun, in the model's own frame, unit length.
    pub axis: Vec3,
    /// The model's turn into the gun's model frame as it lies in the well: none for a spare
    /// magazine, whose frame is the gun's magazine part's, and for a stand-in round, its axis onto
    /// the well's.
    pub(crate) in_gun: Quat,
}

/// The facts about a weapon the plan is made from.
#[derive(Debug, Copy, Clone, PartialEq)]
pub struct WeaponFacts {
    /// The weapon's class, as its raw value.
    pub class: i32,
    /// The magazine size; negative means no limit.
    pub capacity: i32,
    /// The weapon has unlimited magazines or an untimed reload.
    pub exempt: bool,
}

/// The plan for a weapon, or `None` for one that keeps the game's reload.
pub fn plan(
    facts: WeaponFacts,
    entry: Option<&WellEntry>,
    fallback_well: Vec3,
    default_travel_m: f32,
) -> Option<ReloadPlan> {
    if facts.exempt || facts.capacity <= 0 {
        return None;
    }
    let (class_load, class_action) = class_defaults(facts.class)?;
    let entry = entry.filter(|e| e.grade.trusted());
    let load = match entry.map(|e| e.kind) {
        Some(WellKind::None) => return None,
        Some(WellKind::Magazine) => LoadKind::Magazine,
        Some(WellKind::Shell) => LoadKind::Shell,
        Some(WellKind::Rocket) => LoadKind::Rocket,
        Some(WellKind::Cylinder) => LoadKind::Cylinder,
        None => class_load,
    };
    let action = entry.map_or(class_action, |e| e.action.into());
    let well = match entry {
        Some(e) => match (e.mouth_m, e.insert_axis.and_then(Vec3::try_normalize)) {
            (Some(mouth), Some(axis)) if mouth.is_finite() => WellFrame::Gun { mouth, axis },
            _ => WellFrame::Wrist {
                offset: fallback_well,
            },
        },
        None => WellFrame::Wrist {
            offset: fallback_well,
        },
    };
    Some(ReloadPlan {
        load,
        action,
        well,
        handle: entry.and_then(|e| e.handle_m).filter(|h| h.is_finite()),
        travel_m: entry
            .and_then(|e| e.travel_m)
            .filter(|t| t.is_finite() && *t > 0.0)
            .unwrap_or(default_travel_m),
        part_top_m: entry
            .filter(|e| e.magazine_part && matches!(load, LoadKind::Magazine | LoadKind::Rocket))
            .and_then(|e| e.part_top_m)
            .filter(|t| t.is_finite()),
        part_axis: match well {
            WellFrame::Gun { axis, .. } => axis,
            WellFrame::Wrist { .. } => Vec3::Y,
        },
        spare_top_m: entry
            .filter(|_| load == LoadKind::Magazine)
            .and_then(|e| e.spare_top_m)
            .filter(|t| t.is_finite()),
        round: entry
            .filter(|_| matches!(load, LoadKind::Shell | LoadKind::Cylinder))
            .and_then(|e| RoundModel::from_entry(&e.round)),
        launcher: is_launcher(facts.class),
        spent_round_replaced: is_launcher(facts.class) && facts.capacity == 1,
    })
}

/// Whether the class is a launcher's: a grenade launcher, a rocket launcher, or the mortar.
fn is_launcher(class: i32) -> bool {
    [
        WeaponClass::E_WEAPON_CLASS_GRENADE_LAUNCHER,
        WeaponClass::E_WEAPON_CLASS_RPG,
        WeaponClass::E_WEAPON_CLASS_MORTAR,
    ]
    .into_iter()
    .any(|c| c as i32 == class)
}

/// The load and action of a class, or `None` for a class that keeps the game's reload.
fn class_defaults(class: i32) -> Option<(LoadKind, ActionKind)> {
    let defaults = [
        (
            WeaponClass::E_WEAPON_CLASS_PISTOL,
            LoadKind::Magazine,
            ActionKind::Slide,
        ),
        (
            WeaponClass::E_WEAPON_CLASS_SMG,
            LoadKind::Magazine,
            ActionKind::ChargingHandle,
        ),
        (
            WeaponClass::E_WEAPON_CLASS_ASSAULT_RIFLE,
            LoadKind::Magazine,
            ActionKind::ChargingHandle,
        ),
        (
            WeaponClass::E_WEAPON_CLASS_SHOTGUN,
            LoadKind::Shell,
            ActionKind::None,
        ),
        (
            WeaponClass::E_WEAPON_CLASS_SNIPER,
            LoadKind::Magazine,
            ActionKind::Bolt,
        ),
        (
            WeaponClass::E_WEAPON_CLASS_GRENADE_LAUNCHER,
            LoadKind::Magazine,
            ActionKind::None,
        ),
        (
            WeaponClass::E_WEAPON_CLASS_RPG,
            LoadKind::Rocket,
            ActionKind::None,
        ),
        (
            WeaponClass::E_WEAPON_CLASS_MORTAR,
            LoadKind::Rocket,
            ActionKind::None,
        ),
        (
            WeaponClass::E_WEAPON_CLASS_REVOLVER,
            LoadKind::Cylinder,
            ActionKind::None,
        ),
    ];
    defaults
        .into_iter()
        .find(|(c, ..)| *c as i32 == class)
        .map(|(_, load, action)| (load, action))
}

#[cfg(test)]
mod tests;
