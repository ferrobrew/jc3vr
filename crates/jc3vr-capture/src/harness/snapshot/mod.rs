//! GPU snapshots for the capture harness's fast comparison: a `snapshot` request keeps the next
//! eligible frame's final image and geometry planes as GPU textures, compares them on the GPU with
//! snapshots kept earlier in the schedule (`snapshot_diff_cs`), and acknowledges with a summary per
//! eye and plane: the differing pixel count, the mean difference, the bounding box, and a heat
//! map. Nothing larger than the summary is read back unless the dump policy asks for the compared
//! pixels, which are then cropped to the differing region and written compressed off the render
//! thread. See `docs/mod/testing/fast-comparison.md`.
//!
//! The snapshot reuses the screenshot harness's readiness: it is taken on a frame that renders in
//! gameplay with both of the mode's eyes fresh, after the visual configuration is ready, and under
//! a motion configuration at the requested phase after a full cycle.

mod compare;
mod diff;
mod dump;
mod hooks;
mod request;
mod result;
mod store;
mod summary;

use std::{
    path::PathBuf,
    sync::Arc,
    thread::JoinHandle,
    time::{Duration, Instant},
};

use anyhow::Context as _;
use jc3vr_render::{
    probes::{Arming, arm},
    screenshot::CaptureSource,
};
use jc3vr_view::{
    stereo::{dispatch, dispatch::RenderMode},
    views,
};
use parking_lot::Mutex;
pub use request::{Plane, SnapshotError, SnapshotRequest, SnapshotTable};
use serde::Serialize;
use windows::{
    Win32::Graphics::Direct3D11::{ID3D11Device, ID3D11DeviceContext, ID3D11Resource},
    core::Interface as _,
};

pub(crate) use crate::harness::snapshot::hooks::{
    ambient_occlusion_block, ambient_occlusion_draw_hook, ambient_occlusion_hook, eye_plane_hook,
    stage_hook,
};
use crate::harness::{
    RequestId,
    snapshot::{
        compare::{compare, save_planes},
        diff::Pipeline,
        result::{PlaneRecord, ReleaseResult, SnapshotResult, Timing, publish_failure, write_json},
        store::PlaneTexture,
    },
};

/// Admit a snapshot request. Game thread. A request that cannot start is acknowledged as failed.
pub fn request(request: SnapshotRequest) {
    arm(Arming::Capture);
    let Some(folder) = captures_folder() else {
        tracing::error!("snapshot: no configuration directory");
        return;
    };
    if folder
        .join(format!("{}.json", request.id.as_str()))
        .exists()
    {
        tracing::warn!(
            id = request.id.as_str(),
            "snapshot: the id already has a result"
        );
        return;
    }
    let mut state = STATE.lock();
    if let Some(pending) = state.pending.as_ref() {
        let error = format!("snapshot: {} is still pending", pending.request.id.as_str());
        publish_failure(&folder, &request.id, &request.label, error);
        return;
    }
    if request.phase.is_some() && crate::testing::visual::motion_period().is_none() {
        publish_failure(
            &folder,
            &request.id,
            &request.label,
            "snapshot: a motion phase requires an active visual motion".to_owned(),
        );
        return;
    }
    state.pending = Some(Pending {
        after: crate::harness::frame_identity(),
        started: Instant::now(),
        frames_seen: 0,
        folder,
        request,
    });
}

/// Release every kept snapshot's textures, and acknowledge with how many there were. Game thread.
pub fn release(id: RequestId) {
    let Some(folder) = captures_folder() else {
        tracing::error!("snapshot: no configuration directory");
        return;
    };
    let released = std::mem::take(&mut STATE.lock().kept).len();
    let result = ReleaseResult {
        id: id.as_str(),
        state: "released",
        released,
    };
    if let Err(error) = write_json(&folder.join(format!("{}.json", id.as_str())), &result) {
        tracing::error!("snapshot: {error:#}");
    }
}

/// Whether a snapshot waits for this frame's eyes: the eye captures must be kept fresh for it.
pub(crate) fn wants_eyes() -> bool {
    let phase = {
        let state = STATE.lock();
        match state.pending.as_ref() {
            None => return false,
            Some(pending) => pending.request.phase,
        }
    };
    phase.is_none_or(crate::testing::visual::capture_phase_due)
}

/// Take a pending snapshot from this frame, if it is eligible, run its comparisons, and hand the
/// acknowledgement (and any dumps) to a writer thread. Render thread, inside the engine's context
/// critical section, on the frame's last near dispatch.
pub(crate) fn capture(
    device: &ID3D11Device,
    context: &ID3D11DeviceContext,
    source: &CaptureSource<'_>,
) {
    let Some(frame) = crate::harness::frame_identity() else {
        return;
    };
    let mode = dispatch::mode();
    let selected = mode.selected_eye();
    let mut state = STATE.lock();
    let Some(pending) = state.pending.as_mut() else {
        return;
    };
    pending.frames_seen += 1;
    let visual = match pending.request.phase {
        Some(phase) => {
            if !crate::testing::visual::capture_phase_due(phase) {
                return;
            }
            let visual = crate::testing::visual::capture_metadata(frame);
            if let Err(error) = crate::harness::motion_capture_gate(&visual, phase, frame) {
                let pending = state.pending.take().expect("checked above");
                publish_failure(
                    &pending.folder,
                    &pending.request.id,
                    &pending.request.label,
                    error,
                );
                return;
            }
            visual
        }
        None => {
            let visual = crate::testing::visual::metadata();
            if !visual.ready || visual.mode != Some(mode) {
                return;
            }
            visual
        }
    };
    // At a still camera, a snapshot that names a jitter index waits for a frame at it, so every
    // configuration's snapshot takes the same sub-pixel offset whatever its warm-up's length.
    let jitter_phase = jc3vr_view::vr::render_params(0).and_then(|params| params.jitter);
    if let (Some(wanted), Some(jitter)) = (pending.request.jitter_phase, jitter_phase)
        && pending.request.phase.is_none()
        && jitter.phase != wanted % jitter.phase_count.max(1)
    {
        return;
    }
    if !jc3vr_view::vr::is_running_published()
        || !jc3vr_core::hooks::in_gameplay()
        || !jc3vr_view::stereo::active()
        || pending.after == Some(frame)
        || !crate::harness::eyes_fresh(frame, selected)
    {
        return;
    }
    let pending = state.pending.take().expect("checked above");
    let started = Instant::now();
    let outcome = take(&mut state, device, context, source, frame, mode, &pending);
    let snapshot = match outcome {
        Ok(snapshot) => snapshot,
        Err(error) => {
            publish_failure(
                &pending.folder,
                &pending.request.id,
                &pending.request.label,
                format!("snapshot: {error:#}"),
            );
            return;
        }
    };
    let compared = compare(&mut state, device, context, &pending.request, &snapshot);
    let saves = if pending.request.save {
        save_planes(device, context, &snapshot)
    } else {
        Vec::new()
    };
    let gpu_ms = started.elapsed().as_secs_f64() * 1000.0;
    let mut result = SnapshotResult {
        id: pending.request.id.as_str().to_owned(),
        state: "completed",
        error: None,
        label: pending.request.label.clone(),
        mode: Some(mode),
        frame: Some(frame),
        eye_width: snapshot.eye_size[0],
        eye_height: snapshot.eye_size[1],
        planes: snapshot
            .planes
            .iter()
            .map(|plane| PlaneRecord {
                plane: plane.plane,
                eye: plane.eye,
                width: plane.texture.width,
                height: plane.texture.height,
                format: plane.texture.format.storage.0,
                kind: plane.texture.format.kind,
            })
            .collect(),
        plane_errors: snapshot.errors.clone(),
        comparisons: Vec::new(),
        saved: Vec::new(),
        fsr: jc3vr_render::fsr::dispatch_records(frame),
        kept: pending.request.keep,
        visual: Some(visual),
        timing: Timing {
            frames_waited: pending.frames_seen,
            wait_ms: pending.started.elapsed().as_secs_f64() * 1000.0 - gpu_ms,
            gpu_ms,
        },
    };
    let mut dumps = Vec::new();
    match compared {
        Ok(comparisons) => {
            for comparison in comparisons {
                let record = comparison.record;
                if let Some(images) = comparison.dump {
                    dumps.push((record.dump_stem(), images));
                }
                result.comparisons.push(record);
            }
        }
        Err(error) => {
            result.state = "failed";
            result.error = Some(format!("snapshot: {error:#}"));
        }
    }
    if !result.plane_errors.is_empty() && result.error.is_none() {
        result.state = "failed";
        result.error = Some("snapshot: a requested plane was not captured".to_owned());
    }
    if pending.request.keep {
        state.kept.retain(|kept| kept.label != snapshot.label);
        state.kept.push(snapshot);
    }
    let path = pending
        .folder
        .join(format!("{}.json", pending.request.id.as_str()));
    let dump_folder = pending
        .folder
        .join(format!("{}.dump", pending.request.id.as_str()));
    state.writers.retain(|writer| !writer.is_finished());
    let spawned = std::thread::Builder::new()
        .name("jc3vr-snapshot-writer".to_owned())
        .spawn(move || {
            if !saves.is_empty() {
                result.saved = dump::write_saved(&dump_folder, saves);
            }
            if !dumps.is_empty() {
                let records = dump::write(&dump_folder, dumps);
                for comparison in &mut result.comparisons {
                    comparison.dump = records
                        .iter()
                        .find(|record| record.stem == comparison.dump_stem())
                        .cloned();
                }
            }
            if let Err(error) = write_json(&path, &result) {
                tracing::error!("snapshot: {error:#}");
            }
        });
    match spawned {
        Ok(handle) => state.writers.push(handle),
        Err(error) => tracing::error!("snapshot: could not start the writer: {error}"),
    }
}

/// Fail a snapshot that waited too long for an eligible frame. Game thread.
pub(crate) fn tick() {
    let mut state = STATE.lock();
    if state
        .pending
        .as_ref()
        .is_some_and(|pending| pending.started.elapsed() > TIMEOUT)
    {
        let pending = state.pending.take().expect("checked above");
        publish_failure(
            &pending.folder,
            &pending.request.id,
            &pending.request.label,
            format!(
                "snapshot: no eligible frame within {}s ({} frames seen)",
                TIMEOUT.as_secs(),
                pending.frames_seen
            ),
        );
    }
}

/// Release the snapshots and wait for the writers, for eject. Returns whether every writer
/// finished.
#[must_use = "a writer that did not finish means the payload must stay mapped"]
pub fn shutdown() -> bool {
    let writers = {
        let mut state = STATE.lock();
        if let Some(pending) = state.pending.take() {
            publish_failure(
                &pending.folder,
                &pending.request.id,
                &pending.request.label,
                "snapshot: the payload is shutting down".to_owned(),
            );
        }
        state.kept.clear();
        state.stash = Stash::default();
        state.pipeline = None;
        std::mem::take(&mut state.writers)
    };
    writers.into_iter().all(|writer| writer.join().is_ok())
}

const TIMEOUT: Duration = Duration::from_secs(30);

static STATE: Mutex<State> = Mutex::new(State {
    pending: None,
    kept: Vec::new(),
    stash: Stash {
        frame: None,
        planes: Vec::new(),
        spare: Vec::new(),
        errors: Vec::new(),
    },
    pipeline: None,
    writers: Vec::new(),
});

struct State {
    pending: Option<Pending>,
    kept: Vec<Snapshot>,
    stash: Stash,
    pipeline: Option<Pipeline>,
    writers: Vec<JoinHandle<()>>,
}

// SAFETY: the Direct3D objects in the state are free-threaded for reference counting, and are only
// used for rendering on the render thread with the engine's immediate context locked.
unsafe impl Send for State {}

struct Pending {
    request: SnapshotRequest,
    folder: PathBuf,
    after: Option<i64>,
    started: Instant,
    frames_seen: u32,
}

/// The geometry planes copied so far on the frame a snapshot may be taken on.
#[derive(Default)]
struct Stash {
    frame: Option<i64>,
    planes: Vec<StashEntry>,
    /// Copies from an earlier frame, reused when the next frame's source matches.
    spare: Vec<PlaneTexture>,
    errors: Vec<(Plane, String)>,
}

struct StashEntry {
    plane: Plane,
    /// The eye the stage hook recorded: the eye being drawn (eye 0 for the single-pass walk).
    eye: usize,
    /// Whether the texture holds `eye` alone in every mode, rather than both eyes side by side
    /// under single-pass.
    one_eye: bool,
    texture: PlaneTexture,
}

struct Snapshot {
    label: String,
    eye_size: [u32; 2],
    planes: Vec<SnapshotPlane>,
    errors: Vec<PlaneError>,
}

struct SnapshotPlane {
    plane: Plane,
    eye: usize,
    origin: [u32; 2],
    /// The compared region's size: the eye's, or a reduced-resolution plane's own share of it.
    size: [u32; 2],
    texture: Arc<PlaneTexture>,
}

#[derive(Debug, Clone, Serialize)]
struct PlaneError {
    plane: Plane,
    error: String,
}

/// Copy the final image, and gather it with this frame's stashed planes into a snapshot.
fn take(
    state: &mut State,
    device: &ID3D11Device,
    context: &ID3D11DeviceContext,
    source: &CaptureSource<'_>,
    frame: i64,
    mode: RenderMode,
    pending: &Pending,
) -> anyhow::Result<Snapshot> {
    let selected = mode.selected_eye();
    let mut finals: Vec<(Option<usize>, PlaneTexture)> = Vec::new();
    {
        // SAFETY: the render thread inside the engine's context critical section; the sources are
        // the frame's finished eye images.
        unsafe {
            match source {
                CaptureSource::Full(resource) => {
                    finals.push((None, PlaneTexture::copy(device, context, resource, None)?));
                }
                CaptureSource::Eyes(eyes) => {
                    for (eye, texture) in eyes.iter().enumerate() {
                        let resource: ID3D11Resource = texture.cast()?;
                        finals.push((
                            Some(eye),
                            PlaneTexture::copy(device, context, &resource, None)?,
                        ));
                    }
                }
            }
        }
    }
    let eye_size = match (source, finals.first()) {
        (CaptureSource::Full(_), Some((_, texture))) if selected.is_none() => {
            [texture.width / 2, texture.height]
        }
        (_, Some((_, texture))) => [texture.width, texture.height],
        (_, None) => anyhow::bail!("the final image was not captured"),
    };
    let mut snapshot = Snapshot {
        label: pending.request.label.clone(),
        eye_size,
        planes: Vec::new(),
        errors: Vec::new(),
    };
    for (eye, texture) in finals {
        add_plane(&mut snapshot, Plane::Final, eye.or(selected), texture);
    }
    let stash = &mut state.stash;
    let stashed = if stash.frame == Some(frame) {
        stash.frame = None;
        std::mem::take(&mut stash.planes)
    } else {
        Vec::new()
    };
    for (plane, error) in stash.errors.drain(..) {
        snapshot.errors.push(PlaneError { plane, error });
    }
    for entry in stashed {
        // An isolated eye records the eye it draws; the single-pass walk records eye 0 for a
        // double-wide plane that holds both.
        let eye = if mode == RenderMode::SinglePass && !entry.one_eye {
            None
        } else {
            Some(entry.eye)
        };
        add_plane(&mut snapshot, entry.plane, eye, entry.texture);
    }
    if pending.request.planes.contains(&Plane::View) {
        match view_plane(device, context) {
            Ok(texture) => add_plane(&mut snapshot, Plane::View, Some(0), texture),
            Err(error) => snapshot.errors.push(PlaneError {
                plane: Plane::View,
                error: format!("{error:#}"),
            }),
        }
    }
    for plane in &pending.request.planes {
        if !snapshot.planes.iter().any(|entry| entry.plane == *plane)
            && !snapshot.errors.iter().any(|error| error.plane == *plane)
        {
            snapshot.errors.push(PlaneError {
                plane: *plane,
                error: "the plane was not captured on the snapshot's frame".to_owned(),
            });
        }
    }
    Ok(snapshot)
}

/// Copy the image of the extra view drawn last, while one is being drawn.
fn view_plane(
    device: &ID3D11Device,
    context: &ID3D11DeviceContext,
) -> anyhow::Result<PlaneTexture> {
    views::requests().context("no extra view is asked for on the snapshot's frame")?;
    let image = views::newest_image().context("no extra view has been drawn")?;
    // SAFETY: the render thread inside the engine's context critical section; the image is live.
    unsafe { PlaneTexture::copy(device, context, &image.texture.cast()?, None) }
}

/// Add `texture` to `snapshot` as `eye`'s plane, or as both eyes' when `eye` is `None` and the
/// texture holds them side by side.
fn add_plane(snapshot: &mut Snapshot, plane: Plane, eye: Option<usize>, texture: PlaneTexture) {
    let [mut width, mut height] = snapshot.eye_size;
    let texture = Arc::new(texture);
    if plane.may_be_reduced() {
        // A reduced-resolution plane is compared at its own size: the whole texture for one eye, or
        // each half of a double-wide one.
        width = if eye.is_some() {
            texture.width
        } else {
            texture.width / 2
        };
        height = texture.height;
    }
    if texture.height < height {
        snapshot.errors.push(PlaneError {
            plane,
            error: format!(
                "the {}x{} plane is smaller than the {width}x{height} eye",
                texture.width, texture.height
            ),
        });
        return;
    }
    let eyes: Vec<(usize, u32)> = match eye {
        Some(eye) if texture.width >= width => vec![(eye, 0)],
        None if texture.width >= 2 * width => vec![(0, 0), (1, width)],
        _ => {
            snapshot.errors.push(PlaneError {
                plane,
                error: format!(
                    "the {}-pixel-wide plane does not hold the {width}-pixel eye{}",
                    texture.width,
                    if eye.is_none() { "s" } else { "" }
                ),
            });
            return;
        }
    };
    for (eye, x) in eyes {
        snapshot.planes.push(SnapshotPlane {
            plane,
            eye,
            origin: [x, 0],
            size: [width, height],
            texture: Arc::clone(&texture),
        });
    }
}

fn captures_folder() -> Option<PathBuf> {
    jc3vr_core::config::paths::dir().map(|dir| dir.join("captures"))
}
