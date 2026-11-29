//! The body crate's data tables, which the payload loads at startup (`jc3vr_core::data`): the sight
//! table (`data/weapons/sights.json`).

use jc3vr_core::data::AnyDataTable;

use crate::controllers::aim::sights::table::SIGHTS;

/// Every data table the crate reads.
pub static TABLES: &[&dyn AnyDataTable] = &[&SIGHTS];
