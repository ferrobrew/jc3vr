use anyhow::Context as _;
use windows::Win32::Graphics::Direct3D11::{ID3D11Device, ID3D11DeviceContext};

use crate::harness::snapshot::{
    Plane, Snapshot, SnapshotRequest, State,
    diff::{GRID, Job, Pipeline},
    dump::DumpImage,
    request::DumpPolicy,
    result::{ComparisonRecord, plane_name},
    summary,
    summary::{Kind, totals},
};

pub(super) struct Compared {
    pub(super) record: ComparisonRecord,
    pub(super) dump: Option<[DumpImage; 2]>,
}

/// Compare `snapshot` with each kept snapshot the request names, plane by plane and eye by eye.
pub(super) fn compare(
    state: &mut State,
    device: &ID3D11Device,
    context: &ID3D11DeviceContext,
    request: &SnapshotRequest,
    snapshot: &Snapshot,
) -> anyhow::Result<Vec<Compared>> {
    let mut pairs = Vec::new();
    for label in &request.compare {
        let kept = state
            .kept
            .iter()
            .find(|kept| &kept.label == label)
            .with_context(|| format!("no kept snapshot is labelled {label}"))?;
        if kept.eye_size != snapshot.eye_size {
            anyhow::bail!(
                "{label}'s {:?} eyes differ from this snapshot's {:?}",
                kept.eye_size,
                snapshot.eye_size
            );
        }
        for test in &snapshot.planes {
            if let Some(reference) = kept.planes.iter().find(|entry| {
                entry.plane == test.plane && entry.eye == test.eye && entry.size == test.size
            }) {
                pairs.push((label.as_str(), reference, test));
            }
        }
    }
    if pairs.is_empty() {
        return Ok(Vec::new());
    }
    if state.pipeline.is_none() {
        state.pipeline = Some(Pipeline::new(device)?);
    }
    let pipeline = state.pipeline.as_ref().expect("created above");
    let jobs: Vec<Job<'_>> = pairs
        .iter()
        .map(|(_, reference, test)| {
            let final_image = test.plane == Plane::Final;
            Job {
                a: &reference.texture,
                b: &test.texture,
                origin_a: reference.origin,
                origin_b: test.origin,
                size: test.size,
                threshold: if final_image {
                    request.pixel_threshold
                } else if reference.texture.format.kind == Kind::Depth {
                    request.depth_ulps as f32
                } else {
                    0.0
                },
                channels: if final_image { 3 } else { 4 },
            }
        })
        .collect();
    // SAFETY: the render thread inside the engine's context critical section; the planes are live.
    let cells = unsafe { pipeline.run(context, &jobs)? };
    let mut compared = Vec::with_capacity(pairs.len());
    for ((label, reference, test), (cells, job)) in pairs.iter().zip(cells.iter().zip(&jobs)) {
        let size = test.size;
        let pixels = u64::from(size[0]) * u64::from(size[1]);
        let totals = totals(cells, GRID, pixels);
        let failed = request.limits.exceeded(&totals);
        let wants_dump = match request.dump {
            DumpPolicy::Never => false,
            DumpPolicy::OnFailure => failed,
            DumpPolicy::Always => true,
        };
        let dump = if wants_dump {
            let region = match (request.dump_crop, totals.bbox) {
                (true, Some(bbox)) => summary::crop(bbox, DUMP_MARGIN, size[0], size[1]),
                _ => (0, 0, size[0], size[1]),
            };
            let png = test.plane == Plane::Final;
            // SAFETY: as above.
            unsafe {
                match (
                    DumpImage::read(
                        device,
                        context,
                        &reference.texture,
                        reference.origin,
                        region,
                        png,
                    ),
                    DumpImage::read(device, context, &test.texture, test.origin, region, png),
                ) {
                    (Ok(a), Ok(b)) => Some([a, b]),
                    (Err(error), _) | (_, Err(error)) => {
                        tracing::warn!("snapshot: dump readback failed: {error:#}");
                        None
                    }
                }
            }
        } else {
            None
        };
        compared.push(Compared {
            record: ComparisonRecord {
                against: (*label).to_owned(),
                plane: test.plane,
                eye: test.eye,
                kind: reference.texture.format.kind,
                threshold: job.threshold,
                failed,
                totals,
                dump: None,
            },
            dump,
        });
    }
    Ok(compared)
}

/// Read every plane of `snapshot` back whole, eye by eye, to be written by the writer thread. A
/// plane that cannot be read back is logged and left out.
pub(super) fn save_planes(
    device: &ID3D11Device,
    context: &ID3D11DeviceContext,
    snapshot: &Snapshot,
) -> Vec<(String, DumpImage)> {
    snapshot
        .planes
        .iter()
        .filter_map(|plane| {
            let stem = format!(
                "{}.{}.eye{}",
                snapshot.label,
                plane_name(plane.plane),
                plane.eye
            );
            let region = (0, 0, plane.size[0], plane.size[1]);
            // SAFETY: the render thread inside the engine's context critical section; the plane is
            // live.
            let read = unsafe {
                DumpImage::read(
                    device,
                    context,
                    &plane.texture,
                    plane.origin,
                    region,
                    plane.plane == Plane::Final,
                )
            };
            match read {
                Ok(image) => Some((stem, image)),
                Err(error) => {
                    tracing::warn!("snapshot: saving {stem} failed: {error:#}");
                    None
                }
            }
        })
        .collect()
}

/// How far a dump's crop reaches past the differing pixels' bounding box.
const DUMP_MARGIN: u32 = 16;
