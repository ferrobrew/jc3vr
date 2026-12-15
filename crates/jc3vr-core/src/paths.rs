//! Every path the payload derives from its shipped directory, in one place.
//!
//! The injector hands the payload the install root when it starts it, and the payload keeps it for
//! the rest of its life ([`set_root`]). Everything the mod ships and loads at run time is named
//! relative to it here: the tuning and the body estimator's weights under [`data_dir`], and the
//! OpenXR loader. A new shipped file gets its path function in this module, so that the install layout
//! can be read off one file (`docs/mod/tuning.md`, "Install layout").
//!
//! The player's own files (the settings, the logs, the sessions) are per-user locations and are
//! resolved by [`crate::config::paths`] and [`crate::session`], not by the install root.

use std::{
    ffi::OsString,
    os::windows::ffi::OsStringExt as _,
    path::{Path, PathBuf},
    sync::OnceLock,
};

use crate::data::Location;

/// The directory of the install root that holds the tuning, one directory per layer crate.
pub const DATA_DIR: &str = "data";

/// The OpenXR loader's file name in the install root.
pub const OPENXR_LOADER_FILE: &str = "openxr_loader.dll";

/// The body estimator's default weights under the data directory.
pub const ESTIMATOR_WEIGHTS: Location = Location {
    relative_path: "body/egoposer.safetensors",
};

/// The licence the estimator's weights ship under, beside them.
pub const ESTIMATOR_WEIGHTS_LICENSE: Location = Location {
    relative_path: "body/egoposer.LICENSE",
};

/// The longest path, in UTF-16 units, that the injector's buffer may hold.
const MAX_ROOT_UNITS: usize = 32767;

static ROOT: OnceLock<PathBuf> = OnceLock::new();

/// Records the install root, which the first call fixes for the run.
pub fn set_root(root: PathBuf) {
    ROOT.set(root).ok();
}

/// Records the install root from the injector's buffer: a NUL-terminated UTF-16 string in this
/// process. Returns whether it named a root: a null pointer, an empty string, or one longer than a
/// path can be does not.
///
/// # Safety
///
/// `buffer` is null or points at readable memory that holds a NUL-terminated string, or at least
/// [`MAX_ROOT_UNITS`] readable units.
pub unsafe fn set_root_from_buffer(buffer: *const u16) -> bool {
    if buffer.is_null() {
        return false;
    }
    let mut len = 0;
    // SAFETY: the caller promises readable units up to the NUL or the bound.
    while len <= MAX_ROOT_UNITS && unsafe { *buffer.add(len) } != 0 {
        len += 1;
    }
    if len == 0 || len > MAX_ROOT_UNITS {
        return false;
    }
    // SAFETY: the `len` units before the NUL were just read.
    let units = unsafe { std::slice::from_raw_parts(buffer, len) };
    set_root(PathBuf::from(OsString::from_wide(units)));
    true
}

/// The install root: the directory that holds `data/` and the other shipped files. `None` until the
/// startup records it.
pub fn root() -> Option<&'static Path> {
    ROOT.get().map(PathBuf::as_path)
}

/// The data directory: `<root>/data`.
pub fn data_dir() -> Option<PathBuf> {
    Some(root()?.join(DATA_DIR))
}

/// The OpenXR loader shipped in the install root.
pub fn openxr_loader() -> Option<PathBuf> {
    Some(root()?.join(OPENXR_LOADER_FILE))
}

/// The body estimator's weights shipped under the data directory.
pub fn estimator_weights() -> Option<PathBuf> {
    Some(ESTIMATOR_WEIGHTS.path(&data_dir()?))
}

/// The repository's `data/` directory, as a test binary can open it. A build made on the Linux host
/// names it by a host path, which wine maps into the Windows namespace.
#[cfg(any(test, feature = "test-support"))]
pub(crate) fn test_data_dir() -> PathBuf {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../", "data");
    if dir.starts_with('/') {
        crate::session::wine::dos_file_name(dir)
            .unwrap_or_else(|error| panic!("paths: {dir}: {error}"))
    } else {
        PathBuf::from(dir)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_root_buffer_is_read_up_to_its_nul() {
        let buffer: Vec<u16> = "C:\\mod".encode_utf16().chain([0, 0x41]).collect();
        // SAFETY: the buffer is NUL-terminated.
        assert!(unsafe { set_root_from_buffer(buffer.as_ptr()) });
        assert_eq!(root(), Some(Path::new("C:\\mod")));
        assert_eq!(data_dir(), Some(PathBuf::from("C:\\mod\\data")));
        assert_eq!(
            openxr_loader(),
            Some(PathBuf::from("C:\\mod\\openxr_loader.dll"))
        );
        assert_eq!(
            estimator_weights(),
            Some(PathBuf::from("C:\\mod\\data\\body\\egoposer.safetensors"))
        );
        // SAFETY: both are valid reads.
        unsafe {
            assert!(!set_root_from_buffer([0u16].as_ptr()));
            assert!(!set_root_from_buffer(std::ptr::null()));
        }
    }
}
