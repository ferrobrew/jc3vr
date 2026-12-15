//! A data file's typed root, its location, and the published snapshot a read returns.

use std::{
    fmt,
    path::{Path, PathBuf},
    ptr,
    sync::atomic::{AtomicPtr, Ordering},
};

use serde::de::DeserializeOwned;

use crate::{config::Invalid, data::error::FileCause};

/// A data file's root: the values one file holds.
///
/// The root derives `Deserialize` with `#[serde(deny_unknown_fields)]` on it and every struct
/// beneath it, and without `#[serde(default)]`, so a file that misses a key or names one the code
/// does not know fails to load rather than silently taking a value from somewhere else. A key a
/// record may leave out is an `Option`.
pub trait Data: DeserializeOwned + Send + Sync + 'static {
    /// Checks what the types admit but the code cannot use: a value out of range, two values
    /// inconsistent with each other, or a key that repeats. The message names the value by its path
    /// in the file. A file the types fully constrain accepts the default.
    fn validate(&self) -> Result<(), Invalid> {
        Ok(())
    }
}

/// Where a file lives under the data root: `<directory>/<file>.toml` for a data file. The
/// directory names the file's subject, which may span crates, so it need not match the owning
/// crate. The few shipped files that are not data files sit there too ([`crate::paths`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Location {
    /// The file's path relative to the data root, with `/` between its directory and its name.
    pub relative_path: &'static str,
}

impl Location {
    /// The file under a data root.
    pub fn path(&self, root: &Path) -> PathBuf {
        self.relative_path
            .split('/')
            .fold(root.to_path_buf(), |path, part| path.join(part))
    }
}

impl fmt::Display for Location {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.relative_path)
    }
}

/// A data file's published snapshot.
///
/// The snapshot is published by pointer: a read is one acquiring load, and a reload swaps the
/// pointer. A replaced snapshot is never freed, so the reference a read returns is valid for the
/// rest of the run whatever reloads follow; the cost is one root's size per applied edit, and edits
/// are made by hand.
pub struct DataFile<T: Data> {
    location: Location,
    /// The snapshot reads return; null until [`crate::data::init`] publishes the first.
    current: AtomicPtr<T>,
    /// A snapshot the watcher parsed and validated, waiting for the game thread's next tick.
    pending: AtomicPtr<T>,
}

impl<T: Data> DataFile<T> {
    /// A file with nothing published yet. Declared through [`crate::data_file!`].
    pub const fn new(location: Location) -> Self {
        Self {
            location,
            current: AtomicPtr::new(ptr::null_mut()),
            pending: AtomicPtr::new(ptr::null_mut()),
        }
    }

    pub const fn location(&self) -> &Location {
        &self.location
    }

    /// The current snapshot.
    ///
    /// Reading before startup published it is a programming error and panics, except in a build
    /// with the `test-support` feature, where the first read loads the file from the repository's
    /// `data/`.
    #[inline]
    pub fn get(&'static self) -> &'static T {
        let current = self.current.load(Ordering::Acquire);
        if current.is_null() {
            return self.unpublished();
        }
        // SAFETY: a published pointer came from `Box::into_raw` and is never freed.
        unsafe { &*current }
    }

    #[cold]
    #[inline(never)]
    fn unpublished(&'static self) -> &'static T {
        #[cfg(any(test, feature = "test-support"))]
        {
            self.load_for_tests()
        }
        #[cfg(not(any(test, feature = "test-support")))]
        {
            panic!(
                "data: {}: read before startup loaded the data",
                self.location
            )
        }
    }

    /// Loads the file from the repository's `data/` and publishes it, for tests, which read the
    /// data the repository holds without a startup.
    #[cfg(any(test, feature = "test-support"))]
    fn load_for_tests(&'static self) -> &'static T {
        let path = self.location.path(&crate::paths::test_data_dir());
        let text = std::fs::read_to_string(&path)
            .map_err(|error| FileCause::read(error).at(&path))
            .unwrap_or_else(|error| panic!("{error}"));
        let value = parse::<T>(&text)
            .map_err(|cause| cause.at(&path))
            .unwrap_or_else(|error| panic!("{error}"));
        let fresh = Box::into_raw(Box::new(value));
        match self.current.compare_exchange(
            ptr::null_mut(),
            fresh,
            Ordering::AcqRel,
            Ordering::Acquire,
        ) {
            // SAFETY: just published, and published pointers are never freed.
            Ok(_) => unsafe { &*fresh },
            Err(winner) => {
                // SAFETY: `fresh` was never shared; `winner` is published and never freed.
                unsafe {
                    drop(Box::from_raw(fresh));
                    &*winner
                }
            }
        }
    }
}

/// A data file whatever its root's type: what the startup and the watcher need to load one.
pub trait AnyDataFile: Sync {
    fn location(&self) -> &Location;
    /// Parses and validates `text` and holds the snapshot for the next [`AnyDataFile::commit`],
    /// replacing any snapshot still waiting.
    fn stage(&self, text: &str) -> Result<(), FileCause>;
    /// Parses and validates `text` as a load would, and stages nothing.
    fn check(&self, text: &str) -> Result<(), FileCause>;
    /// Publishes the staged snapshot, if any. Returns whether it published.
    fn commit(&self) -> bool;
}

impl<T: Data> DataFile<T> {
    /// Replaces the snapshot with `value`, once it passes validation, at the game thread's next
    /// [`crate::data::tick`], as an edit to the file would. A value that fails validation changes
    /// nothing. The file on disk is not written, and the next edit to it
    /// replaces the snapshot again.
    pub fn replace(&self, value: T) -> Result<(), Invalid> {
        value.validate()?;
        self.stage_value(value);
        Ok(())
    }

    fn stage_value(&self, value: T) {
        let staged = Box::into_raw(Box::new(value));
        let replaced = self.pending.swap(staged, Ordering::AcqRel);
        if !replaced.is_null() {
            // SAFETY: a staged pointer is only published through `commit`'s swap, which takes it
            // out of `pending` first, so the one this swap returned was never shared.
            drop(unsafe { Box::from_raw(replaced) });
        }
    }
}

impl<T: Data> AnyDataFile for DataFile<T> {
    fn location(&self) -> &Location {
        &self.location
    }

    fn stage(&self, text: &str) -> Result<(), FileCause> {
        self.stage_value(parse::<T>(text)?);
        Ok(())
    }

    fn check(&self, text: &str) -> Result<(), FileCause> {
        parse::<T>(text).map(drop)
    }

    fn commit(&self) -> bool {
        if self.pending.load(Ordering::Relaxed).is_null() {
            return false;
        }
        let staged = self.pending.swap(ptr::null_mut(), Ordering::AcqRel);
        if staged.is_null() {
            return false;
        }
        // The replaced snapshot stays allocated: readers may still hold references to it.
        self.current.store(staged, Ordering::Release);
        true
    }
}

/// Parses and validates a file's text.
pub(crate) fn parse<T: Data>(text: &str) -> Result<T, FileCause> {
    let value: T = toml::from_str(text).map_err(FileCause::Syntax)?;
    value.validate().map_err(FileCause::Invalid)?;
    Ok(value)
}
