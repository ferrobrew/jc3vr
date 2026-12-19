//! The `scan-body` command: its options, and the scan it runs and reports.

use std::{
    io::Write,
    path::{Path, PathBuf},
};

use tracking_synth::body_scan::{self, BodyScan, EpisodeKind, ScanConfig};

use crate::{CliError, Command, stream_map};

/// What `scan-body` was asked for.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ScanBodyRequest {
    pub(crate) path: PathBuf,
    /// The Markdown report; `body-scan.md` beside the recording by default.
    pub(crate) out: Option<PathBuf>,
    /// The JSON report; the Markdown report's path with a `.json` extension by default.
    pub(crate) json: Option<PathBuf>,
    /// A CSV of every measured sample, when asked for.
    pub(crate) samples: Option<PathBuf>,
}

/// Read `scan-body`'s options and recording from `args`.
pub(crate) fn parse(mut args: impl Iterator<Item = String>) -> Result<Command, CliError> {
    let mut out = None;
    let mut json = None;
    let mut samples = None;
    let mut paths = Vec::new();
    while let Some(arg) = args.next() {
        let mut value = |option: &'static str| {
            args.next()
                .map(PathBuf::from)
                .ok_or(CliError::MissingValue(option))
        };
        match arg.as_str() {
            "--out" => out = Some(value("--out")?),
            "--json" => json = Some(value("--json")?),
            "--samples" => samples = Some(value("--samples")?),
            option if option.starts_with('-') => {
                return Err(CliError::UnknownOption(option.to_owned()));
            }
            path => paths.push(PathBuf::from(path)),
        }
    }
    match <[PathBuf; 1]>::try_from(paths) {
        Ok([path]) => Ok(Command::ScanBody(ScanBodyRequest {
            path,
            out,
            json,
            samples,
        })),
        Err(_) => Err(CliError::ScanBodyPath),
    }
}

/// Scan the recording and write its reports.
pub(crate) fn run(request: ScanBodyRequest) -> Result<(), CliError> {
    let ScanBodyRequest {
        path,
        out,
        json,
        samples,
    } = request;
    let take = path.parent().unwrap_or(Path::new("."));
    let out = out.unwrap_or_else(|| take.join("body-scan.md"));
    let json = json.unwrap_or_else(|| out.with_extension("json"));
    let bytes = std::fs::read(&path).map_err(|error| CliError::Read {
        path: path.clone(),
        error,
    })?;
    let recording = tracking_format::decode(&bytes).map_err(|error| CliError::Decode {
        path: path.clone(),
        error,
    })?;
    drop(bytes);
    let map = stream_map(&path);
    if map.is_none() {
        tracing::warn!(
            "scan-body: the take has no frame map (frame_map.jsonl, frames.jsonl, and \
             stream.json); the episodes are not placed in the video"
        );
    }
    let scan = body_scan::scan(&recording, map.as_ref(), &ScanConfig::default());
    write_with(&out, |file| body_scan::write_markdown(&scan, &path, file))?;
    write_with(&json, |file| body_scan::write_json(&scan, &path, file))?;
    if let Some(samples) = &samples {
        write_with(samples, |file| body_scan::write_samples(&scan, file))?;
    }
    log_summary(&scan, &out);
    Ok(())
}

/// Create `path` and write it with `write`.
fn write_with(
    path: &Path,
    write: impl FnOnce(&mut std::io::BufWriter<std::fs::File>) -> std::io::Result<()>,
) -> Result<(), CliError> {
    let error = |error| CliError::Write {
        path: path.to_owned(),
        error,
    };
    let mut file = std::io::BufWriter::new(std::fs::File::create(path).map_err(error)?);
    write(&mut file).and_then(|()| file.flush()).map_err(error)
}

fn log_summary(scan: &BodyScan, out: &Path) {
    let count = |held: fn(&EpisodeKind) -> bool| {
        scan.episodes
            .iter()
            .filter(|episode| held(&episode.kind))
            .count()
    };
    tracing::info!(
        measured = scan.measured,
        flagged = scan.flagged,
        episodes = scan.episodes.len(),
        clip = count(|kind| kind.clip),
        obscure = count(|kind| kind.obscure),
        detached = count(|kind| kind.detached),
        through_head = count(|kind| kind.through_head),
        "scan-body: wrote {}",
        out.display()
    );
    for episode in scan.episodes.iter().take(SUMMARY_EPISODES) {
        tracing::info!(
            "scan-body: t {:.2} to {:.2} ({}, severity {:.2}): {} {}",
            episode.start_s,
            episode.end_s,
            episode.kind.name(),
            episode.severity,
            episode.worst.context.mode,
            episode
                .worst
                .context
                .rule_state
                .as_deref()
                .unwrap_or("no rule state"),
        );
    }
}

/// How many of the most severe episodes the log names.
const SUMMARY_EPISODES: usize = 5;
