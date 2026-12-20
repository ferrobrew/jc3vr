//! The `gait-eval` command: its options, and the evaluation it runs and reports.

use std::{
    fmt,
    io::Write,
    path::{Path, PathBuf},
};

use body_rig::stick_gait::{BackwardCap, GaitTuning};
use tracking_synth::gait_eval::{self, GaitEval, GaitEvalOptions, report};

use crate::{CliError, Command};

/// What `gait-eval` was asked for.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct GaitEvalRequest {
    pub(crate) path: PathBuf,
    /// The Markdown report; `gait-eval.md` beside the recording by default.
    pub(crate) out: Option<PathBuf>,
    /// A CSV of every replayed frame, when asked for.
    pub(crate) samples: Option<PathBuf>,
    /// The gait's tuning as JSON, any field left out at its default.
    pub(crate) tuning: Option<String>,
    /// A Rerun recording of a replayed stretch, when asked for.
    pub(crate) rerun: Option<PathBuf>,
    /// Leave the travel as the take moved, without the backward cap.
    pub(crate) no_cap: bool,
    /// The backward cap as JSON, any field left out at its default.
    pub(crate) cap: Option<String>,
    pub(crate) from_s: Option<f64>,
    pub(crate) to_s: Option<f64>,
}

/// Why `gait-eval` could not run.
#[derive(Debug)]
pub(crate) enum GaitEvalError {
    /// Not exactly one recording.
    Path,
    /// A `--from` or `--to` that is not seconds.
    BadTime(String),
    /// `--rerun` without the stretch.
    RerunRange,
    /// Tuning or a backward cap that does not parse.
    BadTuning(serde_json::Error),
    /// A build without the `rerun` feature asked for a Rerun recording.
    #[cfg_attr(feature = "rerun", allow(dead_code))]
    NoRerun,
    #[cfg(feature = "rerun")]
    Export(gait_eval::export::ExportError),
}

impl fmt::Display for GaitEvalError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            GaitEvalError::Path => write!(f, "gait-eval: name exactly one recording"),
            GaitEvalError::BadTime(value) => {
                write!(f, "gait-eval: the time `{value}` is not seconds")
            }
            GaitEvalError::RerunRange => write!(
                f,
                "gait-eval: `--rerun` needs the stretch to write, with `--from` and `--to`"
            ),
            GaitEvalError::BadTuning(error) => {
                write!(
                    f,
                    "gait-eval: the tuning or the backward cap does not parse: {error}"
                )
            }
            GaitEvalError::NoRerun => write!(
                f,
                "gait-eval: this build has no `rerun` feature; build with `--features rerun`"
            ),
            #[cfg(feature = "rerun")]
            GaitEvalError::Export(error) => write!(f, "{error}"),
        }
    }
}

impl std::error::Error for GaitEvalError {}

/// Read `gait-eval`'s options and recording from `args`.
pub(crate) fn parse(mut args: impl Iterator<Item = String>) -> Result<Command, CliError> {
    let mut request = GaitEvalRequest {
        path: PathBuf::new(),
        out: None,
        samples: None,
        tuning: None,
        rerun: None,
        no_cap: false,
        cap: None,
        from_s: None,
        to_s: None,
    };
    let mut paths = Vec::new();
    while let Some(arg) = args.next() {
        let mut value = |option: &'static str| args.next().ok_or(CliError::MissingValue(option));
        let seconds = |value: String| {
            value
                .parse::<f64>()
                .map_err(|_| CliError::GaitEval(GaitEvalError::BadTime(value)))
        };
        match arg.as_str() {
            "--out" => request.out = Some(PathBuf::from(value("--out")?)),
            "--samples" => request.samples = Some(PathBuf::from(value("--samples")?)),
            "--tuning" => request.tuning = Some(value("--tuning")?),
            "--rerun" => request.rerun = Some(PathBuf::from(value("--rerun")?)),
            "--no-backward-cap" => request.no_cap = true,
            "--backward-cap" => request.cap = Some(value("--backward-cap")?),
            "--from" => request.from_s = Some(seconds(value("--from")?)?),
            "--to" => request.to_s = Some(seconds(value("--to")?)?),
            option if option.starts_with('-') => {
                return Err(CliError::UnknownOption(option.to_owned()));
            }
            path => paths.push(PathBuf::from(path)),
        }
    }
    let [path] =
        <[PathBuf; 1]>::try_from(paths).map_err(|_| CliError::GaitEval(GaitEvalError::Path))?;
    request.path = path;
    if request.rerun.is_some() && (request.from_s.is_none() || request.to_s.is_none()) {
        return Err(CliError::GaitEval(GaitEvalError::RerunRange));
    }
    Ok(Command::GaitEval(request))
}

/// Evaluate the recording and write the report and whatever else was asked for.
pub(crate) fn run(request: GaitEvalRequest) -> Result<(), CliError> {
    let bad = |error| CliError::GaitEval(GaitEvalError::BadTuning(error));
    let tuning = match &request.tuning {
        Some(json) => overlay(GaitTuning::new(), json).map_err(bad)?,
        None => GaitTuning::new(),
    };
    let cap = match (&request.cap, request.no_cap) {
        (_, true) => None,
        (Some(json), false) => Some(overlay(BackwardCap::new(), json).map_err(bad)?),
        (None, false) => Some(BackwardCap::new()),
    };
    let bytes = std::fs::read(&request.path).map_err(|error| CliError::Read {
        path: request.path.clone(),
        error,
    })?;
    let recording = tracking_format::decode(&bytes).map_err(|error| CliError::Decode {
        path: request.path.clone(),
        error,
    })?;
    drop(bytes);
    let eval = gait_eval::evaluate(
        &recording,
        GaitEvalOptions {
            tuning,
            cap,
            ..GaitEvalOptions::default()
        },
    );
    drop(recording);

    let out = request.out.clone().unwrap_or_else(|| {
        request
            .path
            .parent()
            .unwrap_or(Path::new("."))
            .join("gait-eval.md")
    });
    write_with(&out, |file| {
        report::write_markdown(&eval, &request.path, file)
    })?;
    if let Some(samples) = &request.samples {
        write_with(samples, |file| report::write_samples(&eval, file))?;
    }
    if let Some(rerun) = &request.rerun {
        export(&eval, &request, rerun)?;
    }
    log_summary(&eval, &out);
    Ok(())
}

/// `base` with the fields `json` gives replaced, recursively.
fn overlay<T: serde::Serialize + serde::de::DeserializeOwned>(
    base: T,
    json: &str,
) -> Result<T, serde_json::Error> {
    let over: serde_json::Value = serde_json::from_str(json)?;
    let mut base = serde_json::to_value(base)?;
    merge(&mut base, over);
    serde_json::from_value(base)
}

fn merge(base: &mut serde_json::Value, over: serde_json::Value) {
    match (base, over) {
        (serde_json::Value::Object(base), serde_json::Value::Object(over)) => {
            for (key, value) in over {
                match base.get_mut(&key) {
                    Some(slot) => merge(slot, value),
                    None => {
                        base.insert(key, value);
                    }
                }
            }
        }
        (base, over) => *base = over,
    }
}

#[cfg(feature = "rerun")]
fn export(eval: &GaitEval, request: &GaitEvalRequest, out: &Path) -> Result<(), CliError> {
    let (Some(from_s), Some(to_s)) = (request.from_s, request.to_s) else {
        return Err(CliError::GaitEval(GaitEvalError::RerunRange));
    };
    gait_eval::export::export(eval, from_s, to_s, out)
        .map_err(|error| CliError::GaitEval(GaitEvalError::Export(error)))?;
    tracing::info!("gait-eval: wrote {}", out.display());
    Ok(())
}

#[cfg(not(feature = "rerun"))]
fn export(_eval: &GaitEval, _request: &GaitEvalRequest, _out: &Path) -> Result<(), CliError> {
    Err(CliError::GaitEval(GaitEvalError::NoRerun))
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

fn log_summary(eval: &GaitEval, out: &Path) {
    let all = eval.take.overall();
    let total: f64 = all.held_s.iter().sum();
    tracing::info!(
        windows = eval.replays.len(),
        seconds = format!("{:.1}", all.seconds),
        stepper_share = format!(
            "{:.2}",
            if total > 0.0 {
                (all.held_s[1] + all.held_s[2]) / total
            } else {
                0.0
            }
        ),
        engaged = eval.take.continuity.engaged,
        leashed = all.leashed,
        "gait-eval: wrote {}",
        out.display()
    );
}
