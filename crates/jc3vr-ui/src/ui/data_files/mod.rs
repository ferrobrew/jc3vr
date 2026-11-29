//! The data files editor: every file under `data/` as a tree of tables and values that can be
//! edited and saved through the data write path (`docs/mod/tuning.md`).
//!
//! The tree is built from the file's own TOML document, so it needs no knowledge of the types that
//! read the file; the comment above each key, which the data files carry from the Rust docs, is its
//! tooltip. A change is held as a pending edit until the file's Save button sends them all through
//! [`jc3vr_core::data::save`], which validates the result as a load would and refuses when the file
//! changed on disk.

mod model;

use std::collections::{BTreeMap, HashMap};

use egui::{CollapsingHeader, Color32, RichText, Ui};
use jc3vr_core::data::{
    self, AnyDataFile, EditValue, Step,
    toml_edit::{Decor, Item, TableLike, Value},
};
use parking_lot::Mutex;

use crate::ui::data_files::model::{FileState, Notice, comment_above};

/// The editor's feature body: the files grouped by their directory.
pub(crate) fn feature(ui: &mut Ui) {
    let files = data::files();
    if files.is_empty() {
        ui.label("No data files are loaded.");
        return;
    }
    ui.label(
        "Every data file, edited in place. A change waits until its file's Save, which checks the \
         file as a load would and writes it; the file then reloads like any other edit.",
    );
    let mut directories: BTreeMap<&str, Vec<&dyn AnyDataFile>> = BTreeMap::new();
    for &file in files {
        let path = file.location().relative_path;
        let directory = path.split_once('/').map_or("", |(directory, _)| directory);
        directories.entry(directory).or_default().push(file);
    }
    let mut states = STATES.lock();
    for (directory, mut files) in directories {
        files.sort_by_key(|file| file.location().relative_path);
        CollapsingHeader::new(directory)
            .id_salt(("data-directory", directory))
            .show(ui, |ui| {
                for file in files {
                    file_ui(ui, file, &mut states);
                }
            });
    }
}

static STATES: Mutex<Option<HashMap<&'static str, FileState>>> = Mutex::new(None);

fn file_ui(
    ui: &mut Ui,
    file: &dyn AnyDataFile,
    states: &mut parking_lot::MutexGuard<'_, Option<HashMap<&'static str, FileState>>>,
) {
    let location = *file.location();
    let name = location
        .relative_path
        .split_once('/')
        .map_or(location.relative_path, |(_, name)| name);
    let states = states.get_or_insert_with(HashMap::new);
    let edited = states
        .get(location.relative_path)
        .is_some_and(|state| !state.pending.is_empty());
    let title = if edited {
        format!("{name} *")
    } else {
        name.to_owned()
    };
    CollapsingHeader::new(title)
        .id_salt(("data-file", location.relative_path))
        .show(ui, |ui| {
            let Some(loaded) = data::loaded(&location) else {
                ui.label("The startup did not record this file.");
                return;
            };
            let state = match states.entry(location.relative_path) {
                std::collections::hash_map::Entry::Occupied(entry) => entry.into_mut(),
                std::collections::hash_map::Entry::Vacant(entry) => {
                    match FileState::open(loaded.text.clone()) {
                        Ok(state) => entry.insert(state),
                        Err(error) => {
                            ui.colored_label(Color32::LIGHT_RED, error);
                            return;
                        }
                    }
                }
            };
            state.follow(&loaded);
            ui.label(
                RichText::new(loaded.path.display().to_string())
                    .weak()
                    .small(),
            );
            controls(ui, file, state);
            ui.separator();
            tree(ui, location.relative_path, file, state);
        });
}

/// The file's buttons and what its last save and its pending edits say.
fn controls(ui: &mut Ui, file: &dyn AnyDataFile, state: &mut FileState) {
    let edited = !state.pending.is_empty();
    ui.horizontal(|ui| {
        let can_save = edited && state.problem.is_none();
        if ui
            .add_enabled(can_save, egui::Button::new("Save"))
            .clicked()
        {
            state.save(file);
        }
        if ui
            .add_enabled(edited, egui::Button::new("Revert"))
            .clicked()
        {
            state.revert();
        }
        if edited {
            ui.label(format!("{} unsaved", state.pending.len()));
        }
    });
    if let Some(problem) = &state.problem {
        ui.colored_label(Color32::LIGHT_RED, format!("Cannot save: {problem}"));
    }
    match &state.notice {
        Some(Notice::Saved) => {
            ui.label("Saved; the file reloads on its own.");
        }
        Some(Notice::Reloaded) => {
            ui.label("The file reloaded from disk; edits made before it were dropped.");
        }
        Some(Notice::Refused(reason)) => {
            ui.colored_label(Color32::LIGHT_RED, format!("Save refused: {reason}"));
        }
        None => {}
    }
}

fn tree(ui: &mut Ui, id: &'static str, file: &dyn AnyDataFile, state: &mut FileState) {
    ui.add(
        egui::TextEdit::singleline(&mut state.filter)
            .hint_text("Filter records")
            .desired_width(160.0),
    );
    let changes = {
        let mut walk = Walk {
            pending: &state.pending,
            filter: state.filter.to_lowercase(),
            path: Vec::new(),
            changes: Vec::new(),
            id,
        };
        walk.table(ui, state.document.as_table());
        walk.changes
    };
    for change in changes {
        state.set(file, &change.path, &change.original, change.value);
    }
}

/// A value the user changed during one pass over the tree.
struct Change {
    path: Vec<Step>,
    original: EditValue,
    value: EditValue,
}

/// One pass over a file's tree, drawing it and collecting what the user changed.
struct Walk<'a> {
    pending: &'a BTreeMap<Vec<Step>, EditValue>,
    filter: String,
    path: Vec<Step>,
    changes: Vec<Change>,
    id: &'static str,
}

impl Walk<'_> {
    fn table(&mut self, ui: &mut Ui, table: &dyn TableLike) {
        for (key, item) in table.iter() {
            let tooltip = table
                .get_key_value(key)
                .and_then(|(key, _)| comment_of(key.leaf_decor()));
            self.path.push(Step::from(key));
            self.item(ui, key, item, tooltip);
            self.path.pop();
        }
    }

    fn item(&mut self, ui: &mut Ui, name: &str, item: &Item, tooltip: Option<String>) {
        match item {
            Item::None => {}
            Item::Value(value) => self.value(ui, name, value, tooltip),
            Item::Table(table) => {
                let tooltip = tooltip.or_else(|| comment_of(table.decor()));
                self.group(ui, name, tooltip, |walk, ui| walk.table(ui, table));
            }
            Item::ArrayOfTables(records) => {
                let tooltip =
                    tooltip.or_else(|| records.get(0).and_then(|t| comment_of(t.decor())));
                self.group(ui, name, tooltip, |walk, ui| {
                    for (index, record) in records.iter().enumerate() {
                        let label = record_label(record, index);
                        if !walk.filter.is_empty() && !label.to_lowercase().contains(&walk.filter) {
                            continue;
                        }
                        walk.path.push(Step::Index(index));
                        walk.group(ui, &label, None, |walk, ui| walk.table(ui, record));
                        walk.path.pop();
                    }
                });
            }
        }
    }

    fn value(&mut self, ui: &mut Ui, name: &str, value: &Value, tooltip: Option<String>) {
        match value {
            Value::InlineTable(table) => {
                self.group(ui, name, tooltip, |walk, ui| walk.table(ui, table));
            }
            Value::Array(array) if array.iter().all(is_scalar) && array.len() <= 6 => {
                ui.horizontal(|ui| {
                    self.label(ui, name, tooltip.as_deref());
                    for (index, element) in array.iter().enumerate() {
                        self.path.push(Step::Index(index));
                        self.scalar(ui, element);
                        self.path.pop();
                    }
                });
            }
            Value::Array(array) => {
                self.group(ui, name, tooltip, |walk, ui| {
                    for (index, element) in array.iter().enumerate() {
                        walk.path.push(Step::Index(index));
                        walk.value(ui, &format!("[{index}]"), element, None);
                        walk.path.pop();
                    }
                });
            }
            scalar => {
                ui.horizontal(|ui| {
                    self.label(ui, name, tooltip.as_deref());
                    self.scalar(ui, scalar);
                });
            }
        }
    }

    fn group(
        &mut self,
        ui: &mut Ui,
        name: &str,
        tooltip: Option<String>,
        body: impl FnOnce(&mut Self, &mut Ui),
    ) {
        let response = CollapsingHeader::new(name)
            .id_salt((self.id, &self.path))
            .show(ui, |ui| body(self, ui));
        if let Some(tooltip) = tooltip {
            response.header_response.on_hover_text(tooltip);
        }
    }

    fn label(&self, ui: &mut Ui, name: &str, tooltip: Option<&str>) {
        let text = if self.pending.contains_key(&self.path) {
            RichText::new(name).color(ui.visuals().warn_fg_color)
        } else {
            RichText::new(name)
        };
        let response = ui.label(text);
        if let Some(tooltip) = tooltip {
            response.on_hover_text(tooltip);
        }
    }

    /// The editor for the scalar at the current path, showing the pending value in place of the
    /// file's when there is one.
    fn scalar(&mut self, ui: &mut Ui, value: &Value) {
        let Some(original) = edit_value(value) else {
            ui.label(value.to_string());
            return;
        };
        let mut current = self
            .pending
            .get(&self.path)
            .cloned()
            .unwrap_or_else(|| original.clone());
        let changed = match &mut current {
            EditValue::Bool(value) => ui.checkbox(value, "").changed(),
            EditValue::Integer(value) => ui.add(egui::DragValue::new(value)).changed(),
            EditValue::Float(value) => {
                let speed = (value.abs() * 0.005).max(1e-4);
                let changed = ui
                    .add(egui::DragValue::new(value).speed(speed).max_decimals(7))
                    .changed();
                if changed {
                    *value = to_significant_digits(*value);
                }
                changed
            }
            EditValue::String(value) => ui
                .add(egui::TextEdit::singleline(value).desired_width(220.0))
                .changed(),
            EditValue::Array(_) | EditValue::Record(_) => false,
        };
        if changed {
            self.changes.push(Change {
                path: self.path.clone(),
                original,
                value: current,
            });
        }
    }
}

fn comment_of(decor: &Decor) -> Option<String> {
    comment_above(decor.prefix()?.as_str()?)
}

fn is_scalar(value: &Value) -> bool {
    !matches!(value, Value::Array(_) | Value::InlineTable(_))
}

fn edit_value(value: &Value) -> Option<EditValue> {
    match value {
        Value::Boolean(value) => Some(EditValue::Bool(*value.value())),
        Value::Integer(value) => Some(EditValue::Integer(*value.value())),
        Value::Float(value) => Some(EditValue::Float(*value.value())),
        Value::String(value) => Some(EditValue::String(value.value().clone())),
        _ => None,
    }
}

/// A record's header: its first two string or integer values, which name it in most tables (a
/// weapon, or a part and its seat), or its position.
fn record_label(record: &dyn TableLike, index: usize) -> String {
    let names: Vec<String> = record
        .iter()
        .filter_map(|(_, item)| match item.as_value()? {
            Value::String(value) => Some(value.value().clone()),
            Value::Integer(value) => Some(value.value().to_string()),
            _ => None,
        })
        .take(2)
        .collect();
    if names.is_empty() {
        format!("record {index}")
    } else {
        format!("{index}: {}", names.join(", "))
    }
}

/// Rounds a dragged value to seven significant digits, so a drag does not leave float noise in the
/// file and a small value keeps its magnitude.
fn to_significant_digits(value: f64) -> f64 {
    format!("{value:.6e}").parse().unwrap_or(value)
}
