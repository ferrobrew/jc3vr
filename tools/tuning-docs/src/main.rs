//! Keeps the comments in the shipped TOML files in `data/` equal to the Rust doc comments on the
//! structs that read them.
//!
//! The docs are read from rustdoc's JSON output (`scripts/tuning_docs.sh` generates it). Each file is
//! tied to its root struct through the `data_file!` declarations, and the walk goes down the
//! struct's fields beside the file's tables and keys. The first paragraph of a doc is the comment
//! the file carries: the file's header is the root struct's, a table's is the field's (or, without
//! one, its struct's), and a key's is its field's. `check` reports every drift and every missing
//! doc and exits nonzero on any; `write` regenerates the comments from the docs and leaves every
//! value as it is. `docs/mod/tuning.md` has the rule.

mod model;
mod report;
mod rustdoc;
mod toml_doc;

use std::{
    env, fs,
    path::{Path, PathBuf},
    process::ExitCode,
};

use crate::{
    model::{Expected, Roots},
    report::{Problem, Run},
    rustdoc::Crates,
};

fn main() -> ExitCode {
    match run() {
        Ok(code) => code,
        Err(message) => {
            eprintln!("tuning-docs: {message}");
            ExitCode::from(2)
        }
    }
}

enum Mode {
    Check,
    Write,
}

struct Args {
    mode: Mode,
    json_dir: PathBuf,
    data_dir: PathBuf,
    repo: PathBuf,
}

fn run() -> Result<ExitCode, String> {
    let args = parse_args()?;
    let crates = Crates::load(&args.json_dir)?;
    let roots = Roots::discover(&crates, &args.repo)?;
    let mut run = Run::default();
    let mut seen_files = Vec::new();
    for root in &roots.roots {
        let path = args.data_dir.join(&root.file);
        seen_files.push(root.file.clone());
        let expected = Expected::build(&crates, root, &mut run)?;
        let text = fs::read_to_string(&path)
            .map_err(|error| format!("{}: could not read the file: {error}", path.display()))?;
        let rewritten = toml_doc::sync(&root.file, &text, &expected, &mut run)
            .map_err(|error| format!("{}: {error}", path.display()))?;
        if matches!(args.mode, Mode::Write) && rewritten != text {
            fs::write(&path, rewritten).map_err(|error| {
                format!("{}: could not write the file: {error}", path.display())
            })?;
            println!("wrote {}", root.file);
        }
    }
    for file in files_on_disk(&args.data_dir)? {
        if !seen_files.contains(&file) {
            run.problem(Problem::NoRoot { file });
        }
    }
    match args.mode {
        Mode::Check => {
            run.print();
            if run.is_clean() {
                println!("tuning-docs: {} files match their docs", roots.roots.len());
                Ok(ExitCode::SUCCESS)
            } else {
                Ok(ExitCode::FAILURE)
            }
        }
        Mode::Write => {
            // What a write cannot fix: missing docs and files without a root.
            let unfixable = run.unfixable();
            for problem in &unfixable {
                eprintln!("{problem}");
            }
            if unfixable.is_empty() {
                Ok(ExitCode::SUCCESS)
            } else {
                Ok(ExitCode::FAILURE)
            }
        }
    }
}

fn parse_args() -> Result<Args, String> {
    let mut args = env::args().skip(1);
    let mode = match args.next().as_deref() {
        Some("check") => Mode::Check,
        Some("write") => Mode::Write,
        _ => return Err(usage()),
    };
    let repo = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut json_dir = repo.join("target/x86_64-pc-windows-msvc/doc");
    let mut data_dir = repo.join("data");
    while let Some(flag) = args.next() {
        let value = args.next().ok_or_else(usage)?;
        match flag.as_str() {
            "--json-dir" => json_dir = PathBuf::from(value),
            "--data-dir" => data_dir = PathBuf::from(value),
            _ => return Err(usage()),
        }
    }
    Ok(Args {
        mode,
        json_dir,
        data_dir,
        repo,
    })
}

fn usage() -> String {
    "usage: tuning-docs <check|write> [--json-dir DIR] [--data-dir DIR]".to_owned()
}

/// Every data file under the data directory, as `<directory>/<file>.toml`. The other files there
/// (the body estimator's weights and their licence) have no comments to check, and the payload's
/// own test accounts for them.
fn files_on_disk(data_dir: &Path) -> Result<Vec<String>, String> {
    let mut files = Vec::new();
    let directories = fs::read_dir(data_dir).map_err(|e| format!("{}: {e}", data_dir.display()))?;
    for directory in directories {
        let directory = directory.map_err(|e| e.to_string())?.path();
        let Some(name) = directory
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
        else {
            continue;
        };
        let Ok(entries) = fs::read_dir(&directory) else {
            continue;
        };
        for entry in entries {
            let entry = entry.map_err(|e| e.to_string())?.path();
            if entry
                .extension()
                .is_none_or(|extension| extension != "toml")
            {
                continue;
            }
            if let Some(file) = entry.file_name() {
                files.push(format!("{name}/{}", file.to_string_lossy()));
            }
        }
    }
    files.sort();
    Ok(files)
}
