use std::{fs, path::Path};

use pretty_assertions::assert_eq;
use serde::Deserialize;

use super::*;
use crate::config::{Invalid, positive};

#[derive(Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
struct Sample {
    radius_m: f32,
    inner: Inner,
}

#[derive(Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
struct Inner {
    gain: f32,
}

impl Data for Sample {
    fn validate(&self) -> Result<(), Invalid> {
        positive("radius_m", self.radius_m, 10.0)
    }
}

const LOCATION: Location = Location {
    relative_path: "sample/sample.toml",
};

const VALID: &str = "radius_m = 0.5\n[inner]\ngain = 2.0\n";

fn file() -> &'static DataFile<Sample> {
    Box::leak(Box::new(DataFile::new(LOCATION)))
}

fn stage_error(text: &str) -> FileCause {
    file().stage(text).unwrap_err()
}

#[test]
fn a_staged_file_is_published_only_by_the_commit() {
    let file = file();
    file.stage(VALID).unwrap();
    assert!(file.commit());
    file.stage("radius_m = 1.5\n[inner]\ngain = 2.0\n").unwrap();
    assert_eq!(file.get().radius_m, 0.5);
    assert!(file.commit());
    assert_eq!(file.get().radius_m, 1.5);
    assert!(!file.commit(), "a second commit has nothing to publish");
}

#[test]
fn a_reference_from_before_a_reload_keeps_its_values() {
    let file = file();
    file.stage(VALID).unwrap();
    file.commit();
    let before = file.get();
    file.stage("radius_m = 1.5\n[inner]\ngain = 2.0\n").unwrap();
    file.commit();
    assert_eq!((before.radius_m, file.get().radius_m), (0.5, 1.5));
}

#[test]
fn the_latest_staged_text_wins() {
    let file = file();
    file.stage(VALID).unwrap();
    file.stage("radius_m = 2.5\n[inner]\ngain = 2.0\n").unwrap();
    file.commit();
    assert_eq!(file.get().radius_m, 2.5);
}

#[test]
fn a_file_must_name_every_key_and_nothing_else() {
    for text in [
        "radius_m = 0.5\n",
        "radius_m = 0.5\nextra = 1\n[inner]\ngain = 2.0\n",
        "radius_m = 0.5\n[inner]\ngain = 2.0\nextra = 1\n",
        "radius_m = \"wide\"\n[inner]\ngain = 2.0\n",
        "radius_m = ",
    ] {
        assert!(
            matches!(stage_error(text), FileCause::Syntax(_)),
            "{text:?} loaded"
        );
    }
}

#[test]
fn a_value_out_of_range_fails_validation_and_names_the_value() {
    let cause = stage_error("radius_m = -1.0\n[inner]\ngain = 2.0\n");
    let message = cause
        .at(Path::new("C:\\mod\\data\\sample\\sample.toml"))
        .to_string();
    assert!(
        message.starts_with("data: C:\\mod\\data\\sample\\sample.toml: invalid value: radius_m"),
        "{message}"
    );
}

#[test]
fn a_rejected_edit_leaves_the_published_values() {
    let file = file();
    file.stage(VALID).unwrap();
    file.commit();
    assert!(file.stage("radius_m = 0.0\n[inner]\ngain = 2.0\n").is_err());
    assert!(!file.commit());
    assert_eq!(file.get().radius_m, 0.5);
}

#[test]
fn a_file_sits_in_its_subjects_directory_under_the_root() {
    assert_eq!(
        LOCATION.path(Path::new("C:\\mod\\data")),
        Path::new("C:\\mod\\data\\sample\\sample.toml")
    );
    assert_eq!(LOCATION.to_string(), "sample/sample.toml");
}

#[test]
fn a_missing_data_root_stops_the_startup_and_names_the_path() {
    let root = std::env::temp_dir().join(format!("jc3vr-data-no-root-{}", std::process::id()));
    let error = init(&[], &root).unwrap_err();
    assert_eq!(
        error.to_string(),
        format!("data: {}: the data directory is missing", root.display())
    );
}

#[test]
fn a_missing_file_reads_as_missing() {
    let path = std::env::temp_dir().join(format!("jc3vr-data-missing-{}.toml", std::process::id()));
    let error = fs::read_to_string(&path).unwrap_err();
    assert!(matches!(FileCause::read(error), FileCause::Missing));
}

#[test]
fn the_watcher_stages_a_changed_file_and_skips_a_rejected_one() {
    let dir = std::env::temp_dir().join(format!("jc3vr-data-watch-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("sample.toml");
    fs::write(&path, VALID).unwrap();
    let file = file();
    let mut watched = runtime::tests::watched(file, path.clone());
    file.commit();

    fs::write(&path, "radius_m = 3.0\n[inner]\ngain = 2.0\n").unwrap();
    runtime::tests::force_poll(&mut watched);
    assert!(file.commit());
    assert_eq!(file.get().radius_m, 3.0);

    fs::write(&path, "radius_m = 3.0\n[inner]\n").unwrap();
    runtime::tests::force_poll(&mut watched);
    assert!(!file.commit(), "a rejected edit stages nothing");
    assert_eq!(file.get().radius_m, 3.0);

    fs::remove_dir_all(&dir).unwrap();
}

#[derive(Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
struct Rows {
    row: Vec<Row>,
}

#[derive(Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
struct Row {
    name: String,
    note: Option<String>,
}

impl Data for Rows {
    fn validate(&self) -> Result<(), Invalid> {
        let mut names: Vec<&str> = self.row.iter().map(|row| row.name.as_str()).collect();
        names.sort_unstable();
        match names.windows(2).find(|pair| pair[0] == pair[1]) {
            Some(pair) => Err(Invalid(format!("row.name: {:?} repeats", pair[0]))),
            None => Ok(()),
        }
    }
}

#[test]
fn a_table_of_records_loads_with_its_optional_keys_left_out() {
    let file: &'static DataFile<Rows> = Box::leak(Box::new(DataFile::new(LOCATION)));
    file.stage("[[row]]\nname = \"a\"\nnote = \"first\"\n\n[[row]]\nname = \"b\"\n")
        .unwrap();
    file.commit();
    let rows = &file.get().row;
    assert_eq!(rows[0].note.as_deref(), Some("first"));
    assert_eq!(rows[1].note, None);
}

#[test]
fn a_table_the_validation_refuses_names_the_repeat() {
    let file: &'static DataFile<Rows> = Box::leak(Box::new(DataFile::new(LOCATION)));
    let cause = file
        .stage("[[row]]\nname = \"a\"\n\n[[row]]\nname = \"a\"\n")
        .unwrap_err();
    assert!(matches!(cause, FileCause::Invalid(_)));
    assert!(cause.to_string().contains("\"a\" repeats"));
}

#[test]
fn a_replacement_is_validated_and_published_at_the_next_commit() {
    let file = file();
    file.stage(VALID).unwrap();
    file.commit();
    let bad = Sample {
        radius_m: -1.0,
        inner: Inner { gain: 1.0 },
    };
    assert!(file.replace(bad).is_err());
    assert!(!file.commit(), "a refused replacement stages nothing");
    let good = Sample {
        radius_m: 4.0,
        inner: Inner { gain: 1.0 },
    };
    file.replace(good).unwrap();
    assert_eq!(file.get().radius_m, 0.5);
    assert!(file.commit());
    assert_eq!(file.get().radius_m, 4.0);
}

#[test]
fn the_watcher_records_the_text_each_load_came_from() {
    let dir = std::env::temp_dir().join(format!("jc3vr-data-record-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("sample.toml");
    fs::write(&path, VALID).unwrap();
    let location = Location {
        relative_path: "sample/recorded.toml",
    };
    let file: &'static DataFile<Sample> = Box::leak(Box::new(DataFile::new(location)));
    assert_eq!(loaded(&location), None);
    let mut watched = runtime::tests::watched(file, path.clone());
    assert_eq!(loaded(&location).unwrap().text.as_ref(), VALID);

    let edit = "radius_m = 3.0\n[inner]\ngain = 2.0\n";
    fs::write(&path, edit).unwrap();
    runtime::tests::force_poll(&mut watched);
    let record = loaded(&location).unwrap();
    assert_eq!(
        (record.path.as_path(), record.text.as_ref()),
        (path.as_path(), edit)
    );

    fs::write(&path, "radius_m = -1.0\n[inner]\ngain = 2.0\n").unwrap();
    runtime::tests::force_poll(&mut watched);
    assert_eq!(loaded(&location).unwrap().text.as_ref(), edit);

    fs::remove_dir_all(&dir).unwrap();
}
