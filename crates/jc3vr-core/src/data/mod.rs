//! The shipped data: every file under the `data/` directory that the mod reads, whether it is the
//! tuning (the numbers that set how the mod feels and behaves), a table extracted from the game's
//! own files, or a list the directing tools offer. `docs/mod/tuning.md` has the design; this module
//! is its loader.
//!
//! Every file is declared with [`data_file!`](crate::data_file) as a static [`DataFile`] of a
//! typed root that implements [`Data`], and every file is TOML. The payload lists every file and
//! hands the list to [`init`] at startup, which reads them all and refuses to start when any is
//! missing, does not parse, or is invalid, naming each one. A file is strict: it must name every
//! key of its root and nothing else, since the files are versioned with the code that reads them.
//! None of it is the player's settings. The one write path is [`save`], which edits a file's text in place and writes it back for the watcher to reload.
//!
//! The files are read from the data directory under the install root the injector hands the payload
//! at startup ([`crate::paths`]), so a checkout and a shipped package read the same layout and an
//! edit to a file applies live.
//!
//! After startup a watcher thread polls the files. A valid edit is parsed and validated on the
//! watcher and published at the game thread's next [`tick`]; an invalid one is logged and the
//! previous values stay. A read ([`DataFile::get`]) is one atomic load of the current snapshot: a
//! snapshot is published by pointer and never freed, so the reference a read returns stays valid
//! for the rest of the run, but it is the snapshot of its time, not of the latest edit. Code that
//! derives something from a file derives it from the snapshot it just read, on each read, so a
//! reload is seen by the next one.

mod error;
mod file;
mod runtime;
mod save;

/// The document model the saved edits are made on, for an editor that shows a file's tree.
pub use toml_edit;

pub use crate::data::{
    error::{DataError, FileCause, StartupError},
    file::{AnyDataFile, Data, DataFile, Location},
    runtime::{Loaded, files, init, loaded, shutdown, tick},
    save::{Edit, EditValue, Pick, SaveError, Step, preview, save},
};

/// Declares a static [`DataFile`] for a file under the data root, named by its
/// `<directory>/<file>.toml` path.
///
/// ```text
/// jc3vr_core::data_file! {
///     /// The vehicles' tuning.
///     pub static VEHICLES: VehiclesTuning = "vehicles/driving.toml";
/// }
/// ```
#[macro_export]
macro_rules! data_file {
    ($(#[$meta:meta])* $vis:vis static $name:ident: $ty:ty = $file:literal;) => {
        $(#[$meta])*
        $vis static $name: $crate::data::DataFile<$ty> =
            $crate::data::DataFile::new($crate::data::Location {
                relative_path: $file,
            });
    };
}

#[cfg(test)]
mod tests;
