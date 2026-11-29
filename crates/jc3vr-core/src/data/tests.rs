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

const COMMENTED: &str = "\
# The sample's header.

# How wide it is.
radius_m = 0.5 # trailing note

[inner]
# How strongly it pulls.
gain = 2.0
";

fn saved_in(dir_name: &str, edits: &[Edit]) -> (Result<String, SaveError>, String) {
    let dir = std::env::temp_dir().join(format!("{dir_name}-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("sample.toml");
    fs::write(&path, COMMENTED).unwrap();
    let result = save::save_to(file(), &path, COMMENTED, edits);
    let on_disk = fs::read_to_string(&path).unwrap();
    fs::remove_dir_all(&dir).unwrap();
    (result, on_disk)
}

#[test]
fn a_save_changes_only_the_edited_values() {
    let edits = [
        Edit::new([Step::from("radius_m")], EditValue::Float(1.25)),
        Edit::new(
            [Step::from("inner"), Step::from("gain")],
            EditValue::Float(3.5),
        ),
    ];
    let (result, on_disk) = saved_in("jc3vr-data-save", &edits);
    let expected = COMMENTED.replace("0.5", "1.25").replace("2.0", "3.5");
    assert_eq!(result.unwrap(), expected);
    assert_eq!(on_disk, expected);
}

#[test]
fn a_save_that_fails_validation_writes_nothing() {
    let edits = [Edit::new([Step::from("radius_m")], EditValue::Float(-1.0))];
    let (result, on_disk) = saved_in("jc3vr-data-save-invalid", &edits);
    let error = result.unwrap_err();
    assert!(
        matches!(error, SaveError::Rejected { .. }) && error.to_string().contains("radius_m"),
        "{error}"
    );
    assert_eq!(on_disk, COMMENTED);
}

#[test]
fn a_value_of_the_wrong_type_is_refused() {
    let edits = [Edit::new(
        [Step::from("radius_m")],
        EditValue::String("wide".into()),
    )];
    let (result, on_disk) = saved_in("jc3vr-data-save-type", &edits);
    assert!(matches!(
        result,
        Err(SaveError::Rejected {
            cause: FileCause::Syntax(_),
            ..
        })
    ));
    assert_eq!(on_disk, COMMENTED);
}

#[test]
fn an_edit_of_a_place_with_no_value_is_refused() {
    for path in [
        vec![Step::from("inner")],
        vec![Step::from("missing"), Step::from("deeper")],
        vec![Step::from("radius_m"), Step::Index(0)],
    ] {
        let (result, _) = saved_in(
            "jc3vr-data-save-place",
            &[Edit::new(path, EditValue::Float(1.0))],
        );
        assert!(matches!(result, Err(SaveError::NoSuchValue { .. })));
    }
}

#[test]
fn a_key_the_root_does_not_read_is_created_and_then_refused() {
    let edits = [Edit::new([Step::from("missing")], EditValue::Float(1.0))];
    let (result, on_disk) = saved_in("jc3vr-data-save-unknown", &edits);
    assert!(matches!(
        result,
        Err(SaveError::Rejected {
            cause: FileCause::Syntax(_),
            ..
        })
    ));
    assert_eq!(on_disk, COMMENTED);
}

#[test]
fn a_file_that_changed_on_disk_is_not_overwritten() {
    let dir = std::env::temp_dir().join(format!("jc3vr-data-save-stale-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("sample.toml");
    let edited_by_hand = COMMENTED.replace("0.5", "0.75");
    fs::write(&path, &edited_by_hand).unwrap();

    let edits = [Edit::new([Step::from("radius_m")], EditValue::Float(1.0))];
    let error = save::save_to(file(), &path, COMMENTED, &edits).unwrap_err();
    assert!(matches!(error, SaveError::ChangedOnDisk { .. }));
    assert!(error.to_string().contains("changed on disk"), "{error}");
    assert_eq!(fs::read_to_string(&path).unwrap(), edited_by_hand);

    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_save_that_changes_nothing_leaves_the_file_alone() {
    let edits = [Edit::new([Step::from("radius_m")], EditValue::Float(0.5))];
    let (result, on_disk) = saved_in("jc3vr-data-save-same", &edits);
    assert_eq!(result.unwrap(), COMMENTED);
    assert_eq!(on_disk, COMMENTED);
}

#[test]
fn records_and_array_elements_are_edited_by_index() {
    let file: &'static DataFile<Rows> = Box::leak(Box::new(DataFile::new(LOCATION)));
    let text = "[[row]]\nname = \"a\"\n\n[[row]]\nname = \"b\"\nnote = \"x\"\n";
    let edited = preview(
        file,
        text,
        &[Edit::new(
            [Step::from("row"), Step::Index(1), Step::from("note")],
            EditValue::String("y".into()),
        )],
    )
    .unwrap();
    assert_eq!(edited, text.replace("\"x\"", "\"y\""));

    let error = preview(
        file,
        text,
        &[Edit::new(
            [Step::from("row"), Step::Index(0), Step::from("name")],
            EditValue::String("b".into()),
        )],
    )
    .unwrap_err();
    assert!(error.to_string().contains("repeats"), "{error}");
}

#[test]
fn a_record_is_picked_by_its_keys_and_a_missing_key_is_created() {
    let file: &'static DataFile<Rows> = Box::leak(Box::new(DataFile::new(LOCATION)));
    let text = "# The rows.\n\n[[row]]\nname = \"a\"\n\n[[row]]\nname = \"b\"\n";
    let pick = Step::Match(vec![("name".into(), Pick::Text("b".into()))]);
    let edited = preview(
        file,
        text,
        &[Edit::new(
            [Step::from("row"), pick.clone(), Step::from("note")],
            EditValue::String("y".into()),
        )],
    )
    .unwrap();
    assert_eq!(edited, format!("{text}note = \"y\"\n"));

    let missing = Step::Match(vec![("name".into(), Pick::Text("c".into()))]);
    let error = preview(
        file,
        text,
        &[Edit::new(
            [Step::from("row"), missing, Step::from("note")],
            EditValue::String("y".into()),
        )],
    )
    .unwrap_err();
    assert!(matches!(error, SaveError::NoSuchValue { .. }));
}

#[test]
fn a_record_is_appended_and_an_array_is_replaced_whole() {
    let file: &'static DataFile<Rows> = Box::leak(Box::new(DataFile::new(LOCATION)));
    let text = "[[row]]\nname = \"a\"\n";
    let edited = preview(
        file,
        text,
        &[Edit::new(
            [Step::from("row"), Step::Append],
            EditValue::Record(vec![
                ("name".into(), EditValue::String("b".into())),
                ("note".into(), EditValue::String("new".into())),
            ]),
        )],
    )
    .unwrap();
    assert_eq!(
        edited,
        "[[row]]\nname = \"a\"\n\n[[row]]\nname = \"b\"\nnote = \"new\"\n"
    );

    let rewritten = EditValue::Array(vec![EditValue::Float(0.25), EditValue::Float(-1.5)]);
    let mut document: toml_edit::DocumentMut = "pair = [0.0, 0.0] # note\n".parse().unwrap();
    save::apply(&mut document, &Edit::new([Step::from("pair")], rewritten)).unwrap();
    assert_eq!(document.to_string(), "pair = [0.25, -1.5] # note\n");
}

#[test]
fn a_table_is_created_under_a_record() {
    let text = "[[row]]\nname = \"a\"\n\n[[row]]\nname = \"b\"\n";
    let mut document: toml_edit::DocumentMut = text.parse().unwrap();
    let pick = Step::Match(vec![("name".into(), Pick::Text("a".into()))]);
    save::apply(
        &mut document,
        &Edit::new(
            [Step::from("row"), pick, Step::from("extra")],
            EditValue::Record(vec![("gain".into(), EditValue::Float(1.5))]),
        ),
    )
    .unwrap();
    let edited = document.to_string();
    assert!(edited.contains("[row.extra]\ngain = 1.5\n"), "{edited}");
    assert!(edited.find("[row.extra]").unwrap() < edited.find("name = \"b\"").unwrap());
}
