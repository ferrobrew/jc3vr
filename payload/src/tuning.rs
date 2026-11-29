//! Every layer crate's tuning file, which the startup loads before anything reads the tuning
//! (`docs/mod/tuning.md`). A file added under `data/` is listed here; the test below fails until it
//! is.

use jc3vr_body::{
    controllers::{
        aim::tuning_file::AIM,
        body::{
            ik_body::tuning::IK_BODY, procedural::tuning::PROCEDURAL, rig::tuning::RIG,
            tuning::BODY,
        },
        fingers::tuning::FINGERS_TUNING,
        grab::tuning::GRAB,
        hands::tuning::HANDS,
        haptics::tuning::RUMBLE,
        intent::tuning::CONTROLS,
        locomotion::tuning::LOCOMOTION,
        overlay::tuning::OVERLAY,
        physics::tuning::PHYSICS as BODY_PHYSICS,
        presentation::tuning::PRESENTATION,
        roomscale::tuning::ROOMSCALE,
    },
    hooks::{
        character::tuning::CHARACTER,
        input::tuning::{INPUT_HOOKS, PARACHUTE_ALIGNMENT},
    },
    tuning::FRESHNESS,
};
pub(crate) use jc3vr_core::tuning::{shutdown, tick};
use jc3vr_core::{
    core_tuning::CORE,
    paths,
    tuning::{AnyTuningFile, StartupError, TuningError},
};
use jc3vr_gameplay::controllers::tuning::{GAMEPLAY, POINTER, SUMMARY_ROWS};
use jc3vr_grapple::{controllers::snatch::config::SNATCH, grapple::tuning::GRAPPLE};
use jc3vr_hud::hud::tuning::{EGUI_PANEL_TUNING, HAND_ANCHORED, HUD, WORLD_MARKERS};
use jc3vr_physical::controllers::{
    glass::tuning::GLASS,
    physical_hands::{
        characters::tuning::CHARACTERS, climb::tuning::CLIMB, doors::tuning::DOORS,
        human_hull::tuning::HUMAN_HULL, physics::tuning::PHYSICS, pickup::tuning::PICKUP,
        tuning::PHYSICAL_HANDS, views::VIEWS,
    },
};
use jc3vr_render::tuning::RENDER;
use jc3vr_tooling::tuning::TOOLING;
use jc3vr_ui::tuning::UI;
use jc3vr_vehicles::vehicles::tuning::{MOUNTED, PARACHUTE, VEHICLES, WINGSUIT};
use jc3vr_view::tuning::{DISPLAY, HAPTICS, PRESS, RECORDER_TUNING, VIEW};
use jc3vr_weapons::controllers::weapons::{
    c4::tuning::C4,
    grenade::tuning::GRENADE,
    handling_tuning::HANDLING,
    hold::tuning::{HOLD, HOLSTERS},
    inventory::tuning::INVENTORY,
    reload::tuning::RELOAD,
};

/// Loads every tuning file from the data directory under the install root and starts watching
/// them.
pub(crate) fn init() -> Result<(), StartupError> {
    let data_dir = paths::data_dir().ok_or_else(|| StartupError {
        errors: vec![TuningError::NoRoot],
    })?;
    jc3vr_core::tuning::init(FILES, &data_dir)
}

/// The tuning files, in no particular order: each loads on its own.
static FILES: &[&dyn AnyTuningFile] = &[
    &VEHICLES,
    &WINGSUIT,
    &PARACHUTE,
    &MOUNTED,
    &GAMEPLAY,
    &POINTER,
    &SUMMARY_ROWS,
    &UI,
    &TOOLING,
    &FRESHNESS,
    &CORE,
    &RENDER,
    &GRAPPLE,
    &SNATCH,
    &HAPTICS,
    &BODY,
    &IK_BODY,
    &HUD,
    &HAND_ANCHORED,
    &WORLD_MARKERS,
    &EGUI_PANEL_TUNING,
    &FINGERS_TUNING,
    &AIM,
    &PROCEDURAL,
    &VIEW,
    &RECORDER_TUNING,
    &DISPLAY,
    &PRESS,
    &LOCOMOTION,
    &ROOMSCALE,
    &CONTROLS,
    &RUMBLE,
    &OVERLAY,
    &CHARACTER,
    &INPUT_HOOKS,
    &PARACHUTE_ALIGNMENT,
    &HANDS,
    &RIG,
    &BODY_PHYSICS,
    &PRESENTATION,
    &GRAB,
    &PHYSICAL_HANDS,
    &PHYSICS,
    &PICKUP,
    &CHARACTERS,
    &DOORS,
    &GLASS,
    &CLIMB,
    &HUMAN_HULL,
    &VIEWS,
    &HANDLING,
    &INVENTORY,
    &RELOAD,
    &GRENADE,
    &C4,
    &HOLD,
    &HOLSTERS,
];

#[cfg(test)]
mod tests {
    use std::{collections::BTreeSet, fs, path::Path};

    use pretty_assertions::assert_eq;

    use super::*;

    /// Every `<directory>/<file>` under the data root is listed once, as a tuning file here or as a
    /// data table in `crate::data`, which is how the payload resolves each file.
    #[test]
    fn every_shipped_file_is_listed() {
        let data = Path::new(env!("CARGO_MANIFEST_DIR")).join("../data");
        let mut on_disk = BTreeSet::new();
        for entry in fs::read_dir(&data).unwrap() {
            let dir = entry.unwrap().path();
            let name = dir.file_name().unwrap().to_string_lossy().into_owned();
            for file in fs::read_dir(&dir).unwrap() {
                let file = file.unwrap().path();
                if file
                    .extension()
                    .is_some_and(|extension| extension == "toml" || extension == "json")
                {
                    let file_name = file.file_name().unwrap().to_string_lossy().into_owned();
                    on_disk.insert(format!("{name}/{file_name}"));
                }
            }
        }

        let tables = crate::data::tables();
        let listed: Vec<_> = FILES
            .iter()
            .map(|file| file.location().to_string())
            .chain(tables.iter().map(|table| table.location().to_string()))
            .collect();
        let unique: BTreeSet<_> = listed.iter().cloned().collect();
        assert_eq!(unique.len(), listed.len(), "a file is listed twice");
        assert_eq!(unique, on_disk);
    }
}
