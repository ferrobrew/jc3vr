use std::path::Path;

use anyhow::Context as _;
use jc3vr_view::stereo::dispatch::RenderMode;
use serde::Serialize;

use crate::{
    harness::{
        RequestId,
        snapshot::{
            Plane, PlaneError,
            dump::{DumpRecord, SavedRecord},
            summary::{Kind, Totals},
        },
    },
    testing::visual::VisualMetadata,
};

#[derive(Serialize)]
pub(super) struct SnapshotResult {
    pub(super) id: String,
    pub(super) state: &'static str,
    pub(super) error: Option<String>,
    pub(super) label: String,
    pub(super) mode: Option<RenderMode>,
    pub(super) frame: Option<i64>,
    pub(super) eye_width: u32,
    pub(super) eye_height: u32,
    pub(super) planes: Vec<PlaneRecord>,
    pub(super) plane_errors: Vec<PlaneError>,
    pub(super) comparisons: Vec<ComparisonRecord>,
    /// The planes written whole, when the request asked for them.
    pub(super) saved: Vec<SavedRecord>,
    /// What FSR resolved each eye with on the snapshot's frame, for the eyes it resolved.
    pub(super) fsr: Vec<jc3vr_render::fsr::DispatchRecord>,
    pub(super) kept: bool,
    pub(super) visual: Option<VisualMetadata>,
    pub(super) timing: Timing,
}

#[derive(Serialize)]
pub(super) struct PlaneRecord {
    pub(super) plane: Plane,
    pub(super) eye: usize,
    pub(super) width: u32,
    pub(super) height: u32,
    pub(super) format: i32,
    pub(super) kind: Kind,
}

#[derive(Serialize)]
pub(super) struct ComparisonRecord {
    pub(super) against: String,
    pub(super) plane: Plane,
    pub(super) eye: usize,
    pub(super) kind: Kind,
    pub(super) threshold: f32,
    /// Whether the differences exceed the request's failure limits.
    pub(super) failed: bool,
    #[serde(flatten)]
    pub(super) totals: Totals,
    pub(super) dump: Option<DumpRecord>,
}

impl ComparisonRecord {
    pub(super) fn dump_stem(&self) -> String {
        format!(
            "{}.{}.eye{}",
            self.against,
            plane_name(self.plane),
            self.eye
        )
    }
}

#[derive(Serialize)]
pub(super) struct Timing {
    /// The final-image hooks seen while the snapshot waited, including the one it was taken on.
    pub(super) frames_waited: u32,
    /// The wall-clock time from admission to the frame it was taken on.
    pub(super) wait_ms: f64,
    /// The time the copies, comparisons, and readbacks took on the render thread.
    pub(super) gpu_ms: f64,
}

#[derive(Serialize)]
pub(super) struct ReleaseResult<'a> {
    pub(super) id: &'a str,
    pub(super) state: &'static str,
    pub(super) released: usize,
}

pub(super) fn publish_failure(folder: &Path, id: &RequestId, label: &str, error: String) {
    tracing::warn!(id = id.as_str(), "{error}");
    let result = SnapshotResult {
        id: id.as_str().to_owned(),
        state: "failed",
        error: Some(error),
        label: label.to_owned(),
        mode: None,
        frame: None,
        eye_width: 0,
        eye_height: 0,
        planes: Vec::new(),
        plane_errors: Vec::new(),
        comparisons: Vec::new(),
        saved: Vec::new(),
        fsr: Vec::new(),
        kept: false,
        visual: None,
        timing: Timing {
            frames_waited: 0,
            wait_ms: 0.0,
            gpu_ms: 0.0,
        },
    };
    if let Err(error) = write_json(&folder.join(format!("{}.json", id.as_str())), &result) {
        tracing::error!("snapshot: {error:#}");
    }
}

pub(super) fn write_json(path: &Path, value: &impl Serialize) -> anyhow::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("creating {}", parent.display()))?;
    }
    let temporary = path.with_extension("json.tmp");
    let bytes = serde_json::to_vec(value).context("serializing the result")?;
    std::fs::write(&temporary, bytes)
        .with_context(|| format!("writing {}", temporary.display()))?;
    std::fs::rename(&temporary, path).with_context(|| format!("publishing {}", path.display()))
}

/// The plane's wire name.
pub(super) fn plane_name(plane: Plane) -> String {
    serde_json::to_value(plane)
        .ok()
        .and_then(|value| value.as_str().map(str::to_owned))
        .unwrap_or_default()
}
