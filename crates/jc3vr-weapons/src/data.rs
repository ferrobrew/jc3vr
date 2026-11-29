//! The weapons crate's data tables, which the payload loads at startup (`jc3vr_core::data`): the
//! spawn definitions and presets (`data/spawn/`), and the weapons' reload wells and guide shapes
//! (`data/weapons/`).

use jc3vr_core::data::AnyDataTable;

use crate::controllers::{
    spawn::{PRESET_TABLE, SPAWN_DEFS},
    weapons::reload::{MEASURED, wells::WELLS},
};

/// Every data table the crate reads.
pub static TABLES: &[&dyn AnyDataTable] = &[&SPAWN_DEFS, &PRESET_TABLE, &WELLS, &MEASURED];
