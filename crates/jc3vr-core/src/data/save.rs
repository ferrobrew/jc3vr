//! The data files' one write path: a set of value edits becomes the file's new text, which is
//! validated as a load would validate it and written back over the file, comments and key order
//! intact.

use std::{fmt, fs, io, path::Path};

use toml_edit::{
    Array, ArrayOfTables, DocumentMut, InlineTable, Item, Table, TableLike, TomlError, Value,
};

use crate::{
    config::write::{self, WriteError},
    data::{
        error::FileCause,
        file::AnyDataFile,
        runtime::{self, Loaded},
    },
};

/// One step from a table or an array to a value inside it.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Step {
    /// A key of a table, or of an inline table.
    Key(String),
    /// An element of an array, or a record of an array of tables.
    Index(usize),
    /// The record of an array of tables whose keys all hold these values, for a caller that knows
    /// which record it means but not where it sits in the file.
    Match(Vec<(String, Pick)>),
    /// A new element after the last of an array, or a new record after the last of an array of
    /// tables. Only the last step of a path may be this one.
    Append,
}

/// A key's value that picks a record out of an array of tables.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Pick {
    Integer(i64),
    Text(String),
}

impl From<&str> for Step {
    fn from(key: &str) -> Self {
        Self::Key(key.to_owned())
    }
}

impl From<usize> for Step {
    fn from(index: usize) -> Self {
        Self::Index(index)
    }
}

impl fmt::Display for Step {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Key(key) => f.write_str(key),
            Self::Index(index) => write!(f, "[{index}]"),
            Self::Match(keys) => {
                write!(f, "[")?;
                for (i, (key, pick)) in keys.iter().enumerate() {
                    if i > 0 {
                        write!(f, ", ")?;
                    }
                    match pick {
                        Pick::Integer(value) => write!(f, "{key} = {value}")?,
                        Pick::Text(value) => write!(f, "{key} = {value:?}")?,
                    }
                }
                write!(f, "]")
            }
            Self::Append => write!(f, "[new]"),
        }
    }
}

/// A value a data file can be given.
#[derive(Clone, Debug, PartialEq)]
pub enum EditValue {
    Bool(bool),
    Integer(i64),
    Float(f64),
    String(String),
    /// An array, written whole.
    Array(Vec<EditValue>),
    /// A table of keys: a standalone table where a key or a record is created, an inline table
    /// where a value is replaced.
    Record(Vec<(String, EditValue)>),
}

impl EditValue {
    fn into_value(self) -> Value {
        match self {
            Self::Bool(value) => Value::from(value),
            Self::Integer(value) => Value::from(value),
            Self::Float(value) => Value::from(value),
            Self::String(value) => Value::from(value),
            Self::Array(elements) => {
                let mut array: Array = elements.into_iter().map(Self::into_value).collect();
                array.fmt();
                Value::Array(array)
            }
            Self::Record(fields) => {
                let mut table = InlineTable::new();
                for (key, value) in fields {
                    table.insert(&key, value.into_value());
                }
                Value::InlineTable(table)
            }
        }
    }

    fn into_table(fields: Vec<(String, Self)>) -> Table {
        let mut table = Table::new();
        for (key, value) in fields {
            table.insert(&key, Item::Value(value.into_value()));
        }
        table
    }
}

/// A change of one value: where it is in the file, and what it becomes. A key a table lacks is
/// created, and a record or element is added with [`Step::Append`].
#[derive(Clone, Debug, PartialEq)]
pub struct Edit {
    pub path: Vec<Step>,
    pub value: EditValue,
}

impl Edit {
    pub fn new(path: impl IntoIterator<Item = Step>, value: EditValue) -> Self {
        Self {
            path: path.into_iter().collect(),
            value,
        }
    }
}

/// Why a data file could not be saved.
#[derive(Debug)]
pub enum SaveError {
    /// The startup did not load the file, so there is no text to edit.
    NotLoaded { file: String },
    /// The file on disk could not be read.
    Read { file: String, source: io::Error },
    /// The file on disk is not the text the mod loaded: it was edited, or it was edited into
    /// something the mod rejected, since. Saving would overwrite that edit.
    ChangedOnDisk { file: String },
    /// The text the mod loaded does not parse as a document, which loading it would have refused.
    Unparsed { file: String, source: TomlError },
    /// An edit names a place the file has no value to change or room to add one at.
    NoSuchValue { file: String, path: String },
    /// The edited file would not load: a value is of the wrong type, out of range, or
    /// inconsistent with another.
    Rejected { file: String, cause: FileCause },
    /// The file could not be written.
    Write { file: String, source: WriteError },
}

impl fmt::Display for SaveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "data: save: ")?;
        match self {
            Self::NotLoaded { file } => write!(f, "{file}: the file was never loaded"),
            Self::Read { file, source } => {
                write!(f, "{file}: could not read the file to compare it: {source}")
            }
            Self::ChangedOnDisk { file } => write!(
                f,
                "{file}: the file changed on disk since it was loaded; revert to take its text, \
                 then make the edit again"
            ),
            Self::Unparsed { file, source } => write!(f, "{file}: the loaded text: {source}"),
            Self::NoSuchValue { file, path } => {
                write!(f, "{file}: there is no place to put a value at {path}")
            }
            Self::Rejected { file, cause } => write!(f, "{file}: {cause}"),
            Self::Write { file, source } => write!(f, "{file}: {source}"),
        }
    }
}

impl std::error::Error for SaveError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::NotLoaded { .. } | Self::ChangedOnDisk { .. } | Self::NoSuchValue { .. } => None,
            Self::Read { source, .. } => Some(source),
            Self::Unparsed { source, .. } => Some(source),
            Self::Rejected { cause, .. } => Some(cause),
            Self::Write { source, .. } => Some(source),
        }
    }
}

/// Applies `edits` to the text `file` last loaded, validates the result as a load would, and
/// writes it over the file, so the watcher reloads it like any other edit.
///
/// Only the edited values change: the file's comments, key order, and layout stay. The save is
/// refused when the file on disk is no longer the text the mod loaded. An edit that leaves the
/// text as it was writes nothing. Returns the text the file now holds.
pub fn save(file: &dyn AnyDataFile, edits: &[Edit]) -> Result<String, SaveError> {
    let name = file.location().to_string();
    let Loaded { path, text } = runtime::loaded(file.location())
        .ok_or_else(|| SaveError::NotLoaded { file: name.clone() })?;
    let saved = save_to(file, &path, &text, edits)?;
    runtime::record_saved(file.location(), &saved);
    Ok(saved)
}

/// The text `file` would hold after `edits` are applied to `text`, once it passes validation, for
/// an editor to show a refusal before a save.
pub fn preview(file: &dyn AnyDataFile, text: &str, edits: &[Edit]) -> Result<String, SaveError> {
    let name = file.location().to_string();
    let mut document: DocumentMut = text.parse().map_err(|source| SaveError::Unparsed {
        file: name.clone(),
        source,
    })?;
    for edit in edits {
        apply(&mut document, edit).ok_or_else(|| SaveError::NoSuchValue {
            file: name.clone(),
            path: describe(&edit.path),
        })?;
    }
    let edited = document.to_string();
    file.check(&edited)
        .map_err(|cause| SaveError::Rejected { file: name, cause })?;
    Ok(edited)
}

/// [`save`] against a file at `path` whose loaded text is `loaded`.
pub(crate) fn save_to(
    file: &dyn AnyDataFile,
    path: &Path,
    loaded: &str,
    edits: &[Edit],
) -> Result<String, SaveError> {
    let name = file.location().to_string();
    let on_disk = fs::read_to_string(path).map_err(|source| SaveError::Read {
        file: name.clone(),
        source,
    })?;
    if on_disk != loaded {
        return Err(SaveError::ChangedOnDisk { file: name });
    }
    let edited = preview(file, loaded, edits)?;
    if edited != on_disk {
        write::replace(path, edited.as_bytes()).map_err(|source| SaveError::Write {
            file: name.clone(),
            source,
        })?;
        tracing::info!(path = %path.display(), "data: saved {name}");
    }
    Ok(edited)
}

fn describe(path: &[Step]) -> String {
    let mut text = String::new();
    for step in path {
        if let Step::Key(_) = step
            && !text.is_empty()
        {
            text.push('.');
        }
        text.push_str(&step.to_string());
    }
    text
}

/// Where a walk along a path currently stands.
enum Cursor<'a> {
    Table(&'a mut dyn TableLike),
    Array(&'a mut Array),
    Records(&'a mut ArrayOfTables),
    Scalar,
}

impl<'a> Cursor<'a> {
    fn of_item(item: &'a mut Item) -> Option<Self> {
        match item {
            Item::None => None,
            Item::Table(table) => Some(Self::Table(table)),
            Item::ArrayOfTables(records) => Some(Self::Records(records)),
            Item::Value(value) => Some(Self::of_value(value)),
        }
    }

    fn of_value(value: &'a mut Value) -> Self {
        match value {
            Value::InlineTable(table) => Self::Table(table),
            Value::Array(array) => Self::Array(array),
            _ => Self::Scalar,
        }
    }

    fn step(self, step: &Step) -> Option<Self> {
        match (self, step) {
            (Self::Table(table), Step::Key(key)) => table.get_mut(key).and_then(Self::of_item),
            (Self::Array(array), Step::Index(index)) => array.get_mut(*index).map(Self::of_value),
            (Self::Records(records), Step::Index(index)) => {
                records.get_mut(*index).map(|table| Self::Table(table))
            }
            (Self::Records(records), Step::Match(keys)) => records
                .iter_mut()
                .find(|record| matches(*record, keys))
                .map(|table| Self::Table(table)),
            _ => None,
        }
    }
}

fn matches(record: &dyn TableLike, keys: &[(String, Pick)]) -> bool {
    keys.iter().all(
        |(key, pick)| match (record.get(key).and_then(Item::as_value), pick) {
            (Some(Value::Integer(value)), Pick::Integer(wanted)) => value.value() == wanted,
            (Some(Value::String(value)), Pick::Text(wanted)) => value.value() == wanted,
            _ => false,
        },
    )
}

/// Sets the value the edit's path names: replaces a value, keeping the comment and spacing around
/// the old one, creates a key a table lacks, or appends an element or a record.
pub(crate) fn apply(document: &mut DocumentMut, edit: &Edit) -> Option<()> {
    let (last, parents) = edit.path.split_last()?;
    let mut cursor = Cursor::Table(document.as_table_mut());
    for step in parents {
        cursor = cursor.step(step)?;
    }
    let value = edit.value.clone();
    match (cursor, last) {
        (Cursor::Table(table), Step::Key(key)) => match table.get_mut(key) {
            Some(Item::Value(old)) => replace(old, value),
            Some(_) => None,
            None => {
                let item = match value {
                    EditValue::Record(fields) => Item::Table(EditValue::into_table(fields)),
                    value => Item::Value(value.into_value()),
                };
                table.insert(key, item);
                Some(())
            }
        },
        (Cursor::Array(array), Step::Index(index)) => replace(array.get_mut(*index)?, value),
        (Cursor::Array(array), Step::Append) => {
            array.push(value.into_value());
            array.fmt();
            Some(())
        }
        (Cursor::Records(records), Step::Append) => {
            let EditValue::Record(fields) = value else {
                return None;
            };
            let mut table = EditValue::into_table(fields);
            if !records.is_empty() {
                table.decor_mut().set_prefix("\n");
            }
            records.push(table);
            Some(())
        }
        _ => None,
    }
}

fn replace(old: &mut Value, value: EditValue) -> Option<()> {
    let mut new = value.into_value();
    *new.decor_mut() = old.decor().clone();
    *old = new;
    Some(())
}
