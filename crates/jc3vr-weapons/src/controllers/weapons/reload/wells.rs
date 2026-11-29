//! The wells table: `data/weapons/wells.toml`, derived offline from the game's weapon models by
//! `tools/sights/extract_wells.py` and loaded at startup ([`WELLS`]). Each entry gives, in
//! the gun's model frame (+Y up, -Z toward the muzzle, metres), where a weapon takes its rounds
//! and how its action is worked.

use glam::Vec3;
use jc3vr_core::data::Data;
use serde::Deserialize;

use crate::controllers::weapons::reload::chamber::ActionKind;

/// What a weapon loads.
#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WellKind {
    Magazine,
    /// A shell at a time, through a loading port or the breech.
    Shell,
    /// A round into the muzzle: a rocket or a mortar shell.
    Rocket,
    /// A revolver's cylinder.
    Cylinder,
    /// Nothing to load.
    None,
}

impl WellKind {
    pub const fn label(self) -> &'static str {
        match self {
            WellKind::Magazine => "magazine",
            WellKind::Shell => "shell",
            WellKind::Rocket => "rocket",
            WellKind::Cylinder => "cylinder",
            WellKind::None => "none",
        }
    }
}

/// The action as the table spells it.
#[derive(Debug, Copy, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TableAction {
    Slide,
    ChargingHandle,
    Bolt,
    Pump,
    None,
}

impl From<TableAction> for ActionKind {
    fn from(action: TableAction) -> Self {
        match action {
            TableAction::Slide => ActionKind::Slide,
            TableAction::ChargingHandle => ActionKind::ChargingHandle,
            TableAction::Bolt => ActionKind::Bolt,
            TableAction::Pump => ActionKind::Pump,
            TableAction::None => ActionKind::None,
        }
    }
}

/// The tool's confidence in an entry.
#[derive(Debug, Copy, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WellGrade {
    /// From the weapon's own magazine part.
    Part,
    /// From the body mesh.
    Mesh,
    /// A class default, not measured.
    Default,
    /// Nothing was derived.
    Failed,
}

impl WellGrade {
    /// Whether the entry's geometry is used. A failed entry falls back to the configured well.
    pub const fn trusted(self) -> bool {
        !matches!(self, WellGrade::Failed)
    }

    pub const fn label(self) -> &'static str {
        match self {
            WellGrade::Part => "part",
            WellGrade::Mesh => "mesh",
            WellGrade::Default => "default",
            WellGrade::Failed => "failed",
        }
    }
}

/// One weapon's entry.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WellEntry {
    /// The weapon's internal name.
    pub weapon: String,
    /// The weapon's name hash, which identifies it in the game.
    pub weapon_hash: u32,
    /// What the weapon loads.
    pub kind: WellKind,
    /// Where a round enters the gun, on its surface: right, up, and forward from the model's
    /// origin, in metres. Absent for a weapon with nothing to load.
    pub(crate) mouth_m: Option<Vec3>,
    /// The direction a round travels into the gun, as a unit vector. Absent for a weapon with
    /// nothing to load.
    pub(crate) insert_axis: Option<Vec3>,
    /// Whether the weapon draws its magazine as a separate part of its model.
    pub(crate) magazine_part: bool,
    /// The name of the model part that is the magazine. Absent when the magazine is not a part.
    pub part_name: Option<String>,
    /// How far the top of the magazine part reaches along the direction a round travels, measured
    /// from the part's own origin, in metres.
    pub part_top_m: Option<f32>,
    /// How long the magazine is along the direction a round travels, in metres. Without a part, the
    /// visible length of a magazine that hangs below the receiver; absent for one inside the grip.
    pub(crate) part_length_m: Option<f32>,
    /// Where the top of a spare magazine sits, centred across the direction a round travels and in
    /// the spare magazine model's own space, in metres. Absent when the gun has no spare magazine
    /// model that shows the magazine a hand loads.
    pub spare_top_m: Option<Vec3>,
    /// The name of the spare magazine prop borrowed from another weapon, for a gun whose magazine
    /// is built into its body and has no prop of its own. The borrowed prop is the one whose size
    /// matches the built-in magazine best.
    pub(crate) spare_from: Option<String>,
    /// Where the borrowed magazine prop's origin sits on the gun with the magazine seated, in
    /// metres: the point a borrowed magazine falls from when it is dropped.
    pub(crate) spare_origin_m: Option<Vec3>,
    /// The stand-in for a loose round held in the hand, for a gun whose model has none. Absent for
    /// a gun that needs none.
    #[serde(default)]
    pub round: RoundEntry,
    /// How the weapon's action is worked.
    pub action: TableAction,
    /// Where the hand grabs to work the action, in metres. Absent when there is no action to work.
    pub handle_m: Option<Vec3>,
    /// How far the action travels along the barrel, in metres.
    pub travel_m: Option<f32>,
    /// How far the entry can be trusted, which decides whether it is used.
    pub grade: WellGrade,
    /// What the extraction noted about the entry: what it assumed and what it doubted.
    pub notes: Option<String>,
}

/// The stand-in for a loose round held in the hand, for a shell-fed gun or a revolver: the casing
/// the gun's ejection throws out. Every key is absent for any other gun, and for one whose casing
/// could not be found.
#[derive(Debug, Clone, PartialEq, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RoundEntry {
    /// The path of the casing's model in the game's files.
    pub(crate) round_model: Option<String>,
    /// Where the casing's feed end sits on its axis, in the model's own space, in metres.
    pub(crate) round_top_m: Option<Vec3>,
    /// The direction the round travels into the gun, in the model's own space, as a unit vector.
    pub(crate) round_axis: Option<Vec3>,
    /// The casing's radius across its axis, in metres.
    pub(crate) round_radius_m: Option<f32>,
    /// How many rounds one push loads: one shell, or a revolver's whole cylinder.
    pub(crate) round_count: Option<u32>,
    /// The radius of the ring the rounds of a group stand on, from the group's axis to each
    /// round's, in metres. Zero for a single round.
    pub(crate) round_ring_m: Option<f32>,
}

/// How each gun takes its rounds and how its action is worked, found from the game's weapon models.
/// Generated by tools/sights/extract_wells.py.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WellFile {
    /// One weapon's well.
    pub well: Vec<WellEntry>,
}

impl Data for WellFile {}

jc3vr_core::data_file! {
    /// The wells table.
    pub static WELLS: WellFile = "weapons/wells.toml";
}

/// The table's entries.
pub fn entries() -> &'static [WellEntry] {
    &WELLS.get().well
}

/// The entry for the weapon type `weapon_hash`.
pub fn lookup(weapon_hash: u32) -> Option<&'static WellEntry> {
    entries().iter().find(|e| e.weapon_hash == weapon_hash)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shipped_table_parses_with_unit_axes() {
        let entries = entries();
        assert!(!entries.is_empty());
        for e in entries.iter().filter(|e| e.kind != WellKind::None) {
            assert!(e.mouth_m.is_some(), "{}: no mouth", e.weapon);
            let axis = e.insert_axis.unwrap_or_default();
            assert!(
                (axis.length() - 1.0).abs() < 0.01,
                "{}: the insertion axis is not unit length",
                e.weapon
            );
        }
        assert!(
            entries
                .iter()
                .any(|e| e.kind == WellKind::Magazine && e.magazine_part)
        );
    }

    #[test]
    fn an_entry_reads_the_tool_line_format() {
        let text = r#"
[[well]]
weapon = "w000_test_pistol"
weapon_hash = 1
kind = "magazine"
mouth_m = [0.0, -0.1, 0.05]
insert_axis = [0.0, 1.0, 0.0]
magazine_part = false
part_length_m = 0.1
action = "slide"
handle_m = [0.0, 0.03, 0.08]
travel_m = 0.025
grade = "mesh"

[[well]]
weapon = "w001_test_launcher"
weapon_hash = 2
kind = "rocket"
mouth_m = [0.0, 0.1, -0.6]
insert_axis = [0.0, 0.0, 1.0]
magazine_part = true
part_name = "model.rpg"
part_top_m = 0.3
part_length_m = 0.6
action = "none"
grade = "default"
notes = "x"
"#;
        let entries = toml::from_str::<WellFile>(text).unwrap().well;
        assert_eq!(entries[0].kind, WellKind::Magazine);
        assert_eq!(ActionKind::from(entries[0].action), ActionKind::Slide);
        assert_eq!(entries[0].travel_m, Some(0.025));
        assert_eq!(entries[1].handle_m, None);
        assert_eq!(entries[1].grade, WellGrade::Default);
        assert_eq!(entries[1].round, RoundEntry::default());
        assert_eq!(entries[1].spare_from, None);
    }

    #[test]
    fn only_the_automat_12_borrows_a_spare_magazine_lined_up_with_its_own() {
        let entries = entries();
        let borrowers: Vec<&WellEntry> =
            entries.iter().filter(|e| e.spare_from.is_some()).collect();
        assert_eq!(borrowers.len(), 1);
        let automat = borrowers[0];
        assert_eq!(automat.weapon, "w153_shotgun_automat_12");
        // The UP-61's magazine is the closest in size to the Automat's built-in box.
        assert_eq!(
            automat.spare_from.as_deref(),
            Some("w118_assault_rifle_up_61_magazine")
        );
        let (mouth, axis) = (automat.mouth_m.unwrap(), automat.insert_axis.unwrap());
        let (origin, top) = (
            automat.spare_origin_m.unwrap(),
            automat.spare_top_m.unwrap(),
        );
        // Seated, the borrowed magazine stands on the well's axis with its base at the mouth, so
        // it lines up with the built-in magazine as it drops.
        assert!((origin - mouth).reject_from(axis).length() < 0.005);
        assert!((origin - mouth).dot(axis) > 0.0);
        assert!(top.dot(Vec3::Y) > 0.0);
    }

    #[test]
    fn the_shell_fed_guns_and_the_revolvers_name_their_ejected_casing() {
        let entries = entries();
        for e in entries {
            let round = &e.round;
            let fed = matches!(e.kind, WellKind::Shell | WellKind::Cylinder);
            assert_eq!(round.round_model.is_some(), fed, "{}", e.weapon);
            if !fed {
                continue;
            }
            let axis = round.round_axis.unwrap();
            assert!((axis.length() - 1.0).abs() < 1e-3, "{}", e.weapon);
            let top = round.round_top_m.unwrap();
            // The top lies on the casing's axis, ahead of its centre.
            assert!(top.dot(axis) > 0.01, "{}", e.weapon);
            assert!(top.reject_from(axis).length() < 1e-3, "{}", e.weapon);
            let radius = round.round_radius_m.unwrap();
            assert!((0.003..0.015).contains(&radius), "{}", e.weapon);
            let (count, ring) = (round.round_count.unwrap(), round.round_ring_m.unwrap());
            match e.kind {
                WellKind::Shell => assert_eq!((count, ring), (1, 0.0), "{}", e.weapon),
                _ => {
                    assert_eq!(count, 6, "{}", e.weapon);
                    // Six casings on the ring touch their neighbours.
                    assert!((ring - 2.0 * radius).abs() < 1e-3, "{}", e.weapon);
                }
            }
        }
    }
}
