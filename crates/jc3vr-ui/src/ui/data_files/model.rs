//! The data files editor's state for one file: the text it was opened from, the edits waiting to be
//! saved, and what validating them says. Pure, so it is tested without a window.

use std::{collections::BTreeMap, sync::Arc};

use jc3vr_core::data::{
    AnyDataFile, Edit, EditValue, Loaded, SaveError, Step, preview, save, toml_edit::DocumentMut,
};

/// One data file as the editor holds it.
pub(crate) struct FileState {
    /// The text the file held when the editor last took it, which every pending edit is against.
    base: Arc<str>,
    /// `base` parsed, for walking the tree.
    pub(crate) document: DocumentMut,
    /// The values changed and not yet saved, by their place in the file.
    pub(crate) pending: BTreeMap<Vec<Step>, EditValue>,
    /// What the pending edits would do if saved: the first reason the file would refuse them.
    pub(crate) problem: Option<String>,
    /// The outcome of the last save or reload, to show beside the buttons.
    pub(crate) notice: Option<Notice>,
    /// Narrows the file's records to those whose label contains this text.
    pub(crate) filter: String,
}

/// A line the editor shows about the file's last save or reload.
pub(crate) enum Notice {
    Saved,
    Reloaded,
    Refused(String),
}

impl FileState {
    /// The editor's view of a file whose loaded text is `text`.
    pub(crate) fn open(text: Arc<str>) -> Result<Self, String> {
        let document = text.parse().map_err(|error| format!("{error}"))?;
        Ok(Self {
            base: text,
            document,
            pending: BTreeMap::new(),
            problem: None,
            notice: None,
            filter: String::new(),
        })
    }

    /// Takes the file's text again when the mod loaded something new, which drops the pending
    /// edits because they were made against the old text. Returns whether it did.
    pub(crate) fn follow(&mut self, loaded: &Loaded) -> bool {
        if loaded.text == self.base {
            return false;
        }
        let Ok(reopened) = Self::open(loaded.text.clone()) else {
            return false;
        };
        let filter = std::mem::take(&mut self.filter);
        *self = reopened;
        self.filter = filter;
        self.notice = Some(Notice::Reloaded);
        true
    }

    /// Sets a value, or takes the edit back when it sets the value the file holds, `original`.
    pub(crate) fn set(
        &mut self,
        file: &dyn AnyDataFile,
        path: &[Step],
        original: &EditValue,
        value: EditValue,
    ) {
        if &value == original {
            self.pending.remove(path);
        } else {
            self.pending.insert(path.to_vec(), value);
        }
        self.notice = None;
        self.revalidate(file);
    }

    /// Takes every pending edit back.
    pub(crate) fn revert(&mut self) {
        self.pending.clear();
        self.problem = None;
        self.notice = None;
    }

    /// Saves the pending edits through the data write path.
    pub(crate) fn save(&mut self, file: &dyn AnyDataFile) {
        match save(file, &self.edits()) {
            Ok(_) => {
                self.pending.clear();
                self.problem = None;
                self.notice = Some(Notice::Saved);
            }
            Err(error) => self.notice = Some(Notice::Refused(refusal(&error))),
        }
    }

    pub(crate) fn edits(&self) -> Vec<Edit> {
        self.pending
            .iter()
            .map(|(path, value)| Edit::new(path.iter().cloned(), value.clone()))
            .collect()
    }

    fn revalidate(&mut self, file: &dyn AnyDataFile) {
        self.problem = match preview(file, &self.base, &self.edits()) {
            Ok(_) => None,
            Err(error) => Some(refusal(&error)),
        };
    }
}

/// An error without the `data: save:` prefix the log carries, for the line beside the buttons.
fn refusal(error: &SaveError) -> String {
    let text = error.to_string();
    text.strip_prefix("data: save: ")
        .unwrap_or(&text)
        .to_owned()
}

/// The comment block directly above an item, which the data files carry from the Rust docs, as one
/// line of text for a tooltip. A header comment above it, set off by a blank line, is left out.
pub(crate) fn comment_above(prefix: &str) -> Option<String> {
    let mut lines: Vec<&str> = prefix
        .lines()
        .rev()
        .map(str::trim)
        .take_while(|line| line.starts_with('#'))
        .map(|line| line.trim_start_matches('#').trim())
        .collect();
    lines.reverse();
    let text = lines.join(" ");
    (!text.is_empty()).then_some(text)
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use jc3vr_core::core_tuning::CORE;

    use super::*;

    fn core_text() -> Arc<str> {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/core/lifecycle.toml");
        Arc::from(std::fs::read_to_string(path).unwrap())
    }

    #[test]
    fn the_comment_nearest_an_item_is_its_tooltip() {
        assert_eq!(
            comment_above("# The file.\n\n# How wide.\n# In meters.\n").as_deref(),
            Some("How wide. In meters.")
        );
        assert_eq!(comment_above("\n\n"), None);
        assert_eq!(comment_above("# Header.\n\n"), None);
    }

    #[test]
    fn an_edit_that_restores_the_file_value_is_taken_back() {
        let mut state = FileState::open(core_text()).unwrap();
        let path = [Step::from("settings_save"), Step::from("quiet_ms")];
        let original = EditValue::Integer(1000);
        state.set(&CORE, &path, &original, EditValue::Integer(2000));
        assert_eq!(state.pending.len(), 1);
        state.set(&CORE, &path, &original, original.clone());
        assert!(state.pending.is_empty());
    }

    #[test]
    fn a_pending_value_the_file_would_refuse_shows_its_reason() {
        let mut state = FileState::open(core_text()).unwrap();
        let path = [Step::from("settings_save"), Step::from("quiet_ms")];
        state.set(
            &CORE,
            &path,
            &EditValue::Integer(1000),
            EditValue::String("soon".into()),
        );
        assert!(state.problem.is_some());
        state.revert();
        assert!(state.problem.is_none() && state.pending.is_empty());
    }

    #[test]
    fn a_reloaded_file_drops_the_edits_made_against_the_old_text() {
        let mut state = FileState::open(core_text()).unwrap();
        state.pending.insert(
            vec![Step::from("settings_save"), Step::from("quiet_ms")],
            EditValue::Integer(2000),
        );
        let same = Loaded {
            path: "lifecycle.toml".into(),
            text: core_text(),
        };
        assert!(!state.follow(&same));
        assert_eq!(state.pending.len(), 1);

        let changed = Loaded {
            text: Arc::from(format!("{}\n# edited\n", core_text())),
            ..same
        };
        assert!(state.follow(&changed));
        assert!(state.pending.is_empty());
    }
}
