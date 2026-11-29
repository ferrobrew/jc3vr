//! The shipped data tables: files under the data directory that are data rather than tuning, such
//! as the tables extracted from the game's files and the lists the directing tools offer.
//!
//! A table is declared with [`data_table!`](crate::data_table) as a static [`DataTable`] of the
//! type its file parses into, together with the function that parses the file's text. The payload
//! lists every table and hands the list to [`init`] at startup, which reads them all and refuses to
//! start when any is missing or does not parse, naming each path. There is no compiled-in copy to
//! fall back on. A table is read once: it is not watched for edits, so a change applies at the next
//! start. Tuning, whose files are watched and reloaded, is in [`crate::tuning`]; both share the
//! layout under the install root ([`crate::paths`]).

use std::{
    fmt, fs, io,
    path::{Path, PathBuf},
    sync::OnceLock,
};

use crate::tuning::Location;

/// Declares a static [`DataTable`] for a file under the data root, named by its
/// `<directory>/<file>` path, with the function that parses the file's text.
///
/// ```text
/// jc3vr_core::data_table! {
///     /// The sight table.
///     pub static SIGHTS: Vec<TableEntry> = "weapons/sights.json", parse;
/// }
/// ```
#[macro_export]
macro_rules! data_table {
    ($(#[$meta:meta])* $vis:vis static $name:ident: $ty:ty = $file:literal, $parse:path;) => {
        $(#[$meta])*
        $vis static $name: $crate::data::DataTable<$ty> = $crate::data::DataTable::new(
            $crate::tuning::Location { relative_path: $file },
            $parse,
        );
    };
}

/// One shipped data file and what it parses into.
pub struct DataTable<T: 'static> {
    location: Location,
    parse: fn(&str) -> Result<T, String>,
    value: OnceLock<T>,
}

impl<T: Send + Sync + 'static> DataTable<T> {
    /// A table with nothing loaded yet. Declared through [`crate::data_table!`].
    pub const fn new(location: Location, parse: fn(&str) -> Result<T, String>) -> Self {
        Self {
            location,
            parse,
            value: OnceLock::new(),
        }
    }

    /// The loaded table.
    ///
    /// Reading before startup loaded it is a programming error and panics, except in a build with
    /// the `test-support` feature, where the first read loads the file from the repository's
    /// `data/`.
    pub fn get(&'static self) -> &'static T {
        self.value.get_or_init(|| self.load_unloaded())
    }

    fn load_unloaded(&self) -> T {
        #[cfg(any(test, feature = "test-support"))]
        {
            let path = self.location.path(&crate::paths::test_data_dir());
            self.read(&path).unwrap_or_else(|error| panic!("{error}"))
        }
        #[cfg(not(any(test, feature = "test-support")))]
        {
            panic!("data: {}: read before startup loaded it", self.location)
        }
    }

    fn read(&self, path: &Path) -> Result<T, DataError> {
        let text = fs::read_to_string(path).map_err(|error| DataError::read(path, error))?;
        (self.parse)(&text).map_err(|message| DataError {
            path: path.to_owned(),
            cause: DataCause::Parse(message),
        })
    }
}

/// A table as [`init`] sees it, whatever it parses into.
pub trait AnyDataTable: Sync {
    /// Where the file lives under the data root.
    fn location(&self) -> &Location;

    /// Reads and parses the file under the data directory `root` and keeps the result.
    fn load(&self, root: &Path) -> Result<(), DataError>;
}

impl<T: Send + Sync + 'static> AnyDataTable for DataTable<T> {
    fn location(&self) -> &Location {
        &self.location
    }

    fn load(&self, root: &Path) -> Result<(), DataError> {
        let value = self.read(&self.location.path(root))?;
        self.value.set(value).ok();
        Ok(())
    }
}

/// Loads every table in `tables` from the data directory `root`. Every table is read before the
/// call returns, and the error lists every one that failed, so a startup that stops says
/// everything that stopped it. Called once, before anything reads a table.
pub fn init(tables: &[&dyn AnyDataTable], root: &Path) -> Result<(), StartupError> {
    let mut errors = Vec::new();
    for table in tables {
        match table.load(root) {
            Ok(()) => tracing::info!("data: loaded {}", table.location()),
            Err(error) => errors.push(error),
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(StartupError::Files(errors))
    }
}

/// Why one data file could not be used.
#[derive(Debug)]
pub struct DataError {
    path: PathBuf,
    cause: DataCause,
}

#[derive(Debug)]
enum DataCause {
    Missing,
    Read(io::Error),
    Parse(String),
}

impl DataError {
    fn read(path: &Path, error: io::Error) -> Self {
        let cause = if error.kind() == io::ErrorKind::NotFound {
            DataCause::Missing
        } else {
            DataCause::Read(error)
        };
        Self {
            path: path.to_owned(),
            cause,
        }
    }
}

impl fmt::Display for DataError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let path = self.path.display();
        match &self.cause {
            DataCause::Missing => write!(f, "data: {path}: the file is missing"),
            DataCause::Read(error) => write!(f, "data: {path}: could not read the file: {error}"),
            DataCause::Parse(message) => {
                write!(f, "data: {path}: the file does not parse: {message}")
            }
        }
    }
}

impl std::error::Error for DataError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match &self.cause {
            DataCause::Read(error) => Some(error),
            DataCause::Missing | DataCause::Parse(_) => None,
        }
    }
}

/// Why the payload's startup stopped: every data file that could not be loaded.
#[derive(Debug)]
pub enum StartupError {
    /// The injector did not hand the payload an install root.
    NoRoot,
    /// The files that could not be read or parsed.
    Files(Vec<DataError>),
}

impl fmt::Display for StartupError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let errors = match self {
            Self::NoRoot => return write!(f, "data: the injector did not pass an install root"),
            Self::Files(errors) => errors,
        };
        for (i, error) in errors.iter().enumerate() {
            if i > 0 {
                writeln!(f)?;
            }
            write!(f, "{error}")?;
        }
        Ok(())
    }
}

impl std::error::Error for StartupError {}

#[cfg(test)]
mod tests {
    use super::*;

    static NUMBERS: DataTable<Vec<u32>> = DataTable::new(
        Location {
            relative_path: "sample/numbers.txt",
        },
        parse_numbers,
    );

    fn parse_numbers(text: &str) -> Result<Vec<u32>, String> {
        text.split_whitespace()
            .map(|word| word.parse().map_err(|error| format!("{word:?}: {error}")))
            .collect()
    }

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("jc3vr-data-{name}-{}", std::process::id()));
        drop(fs::remove_dir_all(&dir));
        fs::create_dir_all(dir.join("sample")).unwrap();
        dir
    }

    #[test]
    fn a_table_loads_and_keeps_what_the_file_parses_to() {
        let root = scratch("loads");
        fs::write(root.join("sample/numbers.txt"), "1 2 3").unwrap();
        init(&[&NUMBERS], &root).unwrap();
        assert_eq!(NUMBERS.get(), &vec![1, 2, 3]);
        drop(fs::remove_dir_all(&root));
    }

    #[test]
    fn a_missing_or_invalid_file_stops_the_startup_and_names_its_path() {
        let table: &'static DataTable<Vec<u32>> =
            Box::leak(Box::new(DataTable::new(NUMBERS.location, parse_numbers)));
        let root = scratch("fails");
        let missing = init(&[table], &root).unwrap_err().to_string();
        let path = root.join("sample").join("numbers.txt");
        assert_eq!(
            missing,
            format!("data: {}: the file is missing", path.display())
        );
        fs::write(&path, "1 two").unwrap();
        let invalid = init(&[table], &root).unwrap_err().to_string();
        assert!(invalid.starts_with(&format!(
            "data: {}: the file does not parse: ",
            path.display()
        )));
        assert!(invalid.contains("\"two\""));
        drop(fs::remove_dir_all(&root));
    }
}
