//! The tooling crate's data tables, which the payload loads at startup (`jc3vr_core::data`): the
//! rule state names (`data/tooling/rule_state_names.toml`).

use jc3vr_core::data::AnyDataTable;

use crate::diagnostics::NAMES;

/// Every data table the crate reads.
pub static TABLES: &[&dyn AnyDataTable] = &[&NAMES];
