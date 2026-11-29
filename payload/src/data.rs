//! Every layer crate's data tables, which the startup loads right after the tuning
//! (`docs/mod/tuning.md`, "Data tables"). A table is listed by the crate that reads it; the test in
//! `crate::tuning` fails until every file under `data/` is listed there or here.

use jc3vr_core::{
    data::{AnyDataTable, StartupError},
    paths,
};

/// Loads every data table from the data directory under the install root.
pub(crate) fn init() -> Result<(), StartupError> {
    let data_dir = paths::data_dir().ok_or(StartupError::NoRoot)?;
    jc3vr_core::data::init(&tables(), &data_dir)
}

/// The tables of every crate that reads one.
pub(crate) fn tables() -> Vec<&'static dyn AnyDataTable> {
    [
        jc3vr_body::data::TABLES,
        jc3vr_physical::data::TABLES,
        jc3vr_tooling::data::TABLES,
        jc3vr_weapons::data::TABLES,
    ]
    .concat()
}
