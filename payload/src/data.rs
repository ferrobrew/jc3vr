//! Every data file of every layer crate, which the startup loads before anything reads one
//! (`docs/mod/tuning.md`). A file added under `data/` is listed here, or, if it is not a data file,
//! named in `jc3vr_core::paths`; the test below fails until it is.

use jc3vr_body::{
    controllers::{
        aim::{sights::table::SIGHTS, tuning_file::AIM},
        body::{
            ik_body::{gait::tuning::STICK_GAIT, tuning::IK_BODY},
            procedural::tuning::PROCEDURAL,
            rig::tuning::RIG,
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
pub(crate) use jc3vr_core::data::{shutdown, tick};
use jc3vr_core::{
    core_tuning::CORE,
    data::{AnyDataFile, DataError, StartupError},
    frame_timing::tuning::FRAME_TIMING,
    paths,
};
use jc3vr_gameplay::controllers::tuning::{GAMEPLAY, POINTER, SUMMARY_ROWS};
use jc3vr_grapple::{controllers::snatch::config::SNATCH, grapple::tuning::GRAPPLE};
use jc3vr_hud::hud::tuning::{EGUI_PANEL_TUNING, HAND_ANCHORED, HUD, WORLD_MARKERS};
use jc3vr_physical::controllers::{
    glass::tuning::GLASS,
    physical_hands::{
        characters::tuning::CHARACTERS,
        climb::tuning::CLIMB,
        doors::{table::DOOR_HANDLES, tuning::DOORS},
        human_hull::tuning::HUMAN_HULL,
        physics::tuning::PHYSICS,
        pickup::tuning::PICKUP,
        tuning::PHYSICAL_HANDS,
        views::VIEWS,
    },
};
use jc3vr_render::tuning::RENDER;
use jc3vr_tooling::{diagnostics::NAMES, tuning::TOOLING};
use jc3vr_ui::tuning::UI;
use jc3vr_vehicles::vehicles::{
    cabin::table::CABINS,
    driving::physical::cockpits::COCKPITS,
    tuning::{MOUNTED, PARACHUTE, VEHICLES, WINGSUIT},
};
use jc3vr_view::tuning::{DISPLAY, HAPTICS, PRESS, RECORDER_TUNING, VIEW};
use jc3vr_weapons::controllers::{
    spawn::{PRESET_TABLE, SPAWN_DEFS},
    weapons::{
        c4::tuning::C4,
        grenade::tuning::GRENADE,
        handling_tuning::HANDLING,
        hold::tuning::{HOLD, HOLSTERS},
        inventory::tuning::INVENTORY,
        reload::{MEASURED, tuning::RELOAD, wells::WELLS},
    },
};

/// Loads every tuning file from the data directory under the install root and starts watching
/// them.
pub(crate) fn init() -> Result<(), StartupError> {
    let data_dir = paths::data_dir().ok_or_else(|| StartupError {
        errors: vec![DataError::NoRoot],
    })?;
    jc3vr_core::data::init(FILES, &data_dir)
}

/// The tuning files, in no particular order: each loads on its own.
static FILES: &[&dyn AnyDataFile] = &[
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
    &FRAME_TIMING,
    &RENDER,
    &GRAPPLE,
    &SNATCH,
    &HAPTICS,
    &BODY,
    &IK_BODY,
    &STICK_GAIT,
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
    &CABINS,
    &COCKPITS,
    &SIGHTS,
    &WELLS,
    &MEASURED,
    &DOOR_HANDLES,
    &SPAWN_DEFS,
    &PRESET_TABLE,
    &NAMES,
];

#[cfg(test)]
mod tests {
    use std::{collections::BTreeSet, fs, path::Path};

    use jc3vr_core::data::Location;
    use pretty_assertions::assert_eq;

    use super::*;

    /// The files under the data root that are not data files, which `jc3vr_core::paths` names.
    const OTHER_SHIPPED: [Location; 2] =
        [paths::ESTIMATOR_WEIGHTS, paths::ESTIMATOR_WEIGHTS_LICENSE];

    /// Every `<directory>/<file>` under the data root is listed once, as a data file or as one of
    /// the other shipped files.
    #[test]
    fn every_shipped_file_is_listed() {
        let data = Path::new(env!("CARGO_MANIFEST_DIR")).join("../data");
        let mut on_disk = BTreeSet::new();
        for entry in fs::read_dir(&data).unwrap() {
            let dir = entry.unwrap().path();
            let name = dir.file_name().unwrap().to_string_lossy().into_owned();
            for file in fs::read_dir(&dir).unwrap() {
                let file = file.unwrap().path();
                let file_name = file.file_name().unwrap().to_string_lossy().into_owned();
                on_disk.insert(format!("{name}/{file_name}"));
            }
        }

        let listed: Vec<_> = FILES
            .iter()
            .map(|file| *file.location())
            .chain(OTHER_SHIPPED)
            .map(|location| location.to_string())
            .collect();
        let unique: BTreeSet<_> = listed.iter().cloned().collect();
        assert_eq!(unique.len(), listed.len(), "a file is listed twice");
        assert_eq!(unique, on_disk);
    }
}
