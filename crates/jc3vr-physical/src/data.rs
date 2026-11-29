//! The physical crate's data tables, which the payload loads at startup (`jc3vr_core::data`): the
//! door handle table (`data/vehicles/door_handles.json`).

use jc3vr_core::data::AnyDataTable;

use crate::controllers::physical_hands::doors::table::DOOR_HANDLES;

/// Every data table the crate reads.
pub static TABLES: &[&dyn AnyDataTable] = &[&DOOR_HANDLES];
