mod impostor;
mod projection;
mod record;

use std::{cell::RefCell, ffi::c_void};

use anyhow::{Context, ensure};
#[cfg(feature = "profiler")]
use jc3gi::graphics_engine::render_engine::RenderBlockTypeBase;
use jc3vr_render::stereo::single_pass::shader_identity;
use jc3vr_view::stereo::{dispatch::RenderMode, draw_index};
use serde::Serialize;
use windows::{Win32::Graphics::Direct3D11::*, core::Interface};

use crate::{
    harness,
    harness::stages::{STATE, Stage, empty_stage_record, velocity::impostor::ImpostorInputs},
};

const POINTS: [[u32; 2]; 6] = [
    [249, 351],
    [213, 290],
    [248, 336],
    [233, 325],
    [250, 352],
    [248, 358],
];
const INTERVAL_POINTS: [[u32; 2]; 6] = [
    [155, 232],
    [132, 233],
    [154, 230],
    [65, 225],
    [140, 231],
    [249, 351],
];
const RESIDUAL_POINTS: [[u32; 2]; 6] = [
    [215, 292],
    [250, 355],
    [239, 320],
    [218, 299],
    [249, 354],
    [263, 358],
];
const GROUP_POINTS: [[u32; 2]; 8] = [
    [132, 321],
    [134, 314],
    [130, 323],
    [125, 332],
    [137, 337],
    [97, 303],
    [138, 329],
    [147, 320],
];
const LIMIT: usize = 512;
thread_local! { static ACTIVE: RefCell<Option<Trace>> = const {RefCell::new(None)}; }

#[derive(Clone, Debug, Serialize)]
pub(crate) struct Evidence {
    id: String,
    points: &'static [[u32; 2]],
    packed: bool,
    dither: Option<bool>,
    draws: Vec<Submission>,
}

#[derive(Clone, Debug, Serialize)]
struct Submission {
    kind: &'static str,
    local_dither: bool,
    card_atlas: Option<bool>,
    group_fade: Option<bool>,
    group_atlas_scale: bool,
    physical_atlas_scale: bool,
    left_atlas_scale: bool,
    pass: u8,
    rtv0_is_source: bool,
    depth_state: [i32; 3],
    args: [i64; 5],
    block_run: Option<&'static str>,
    dsv_is_main: bool,
    viewports: Vec<[f32; 6]>,
    vs: Option<String>,
    vs_name: Option<String>,
    ps: Option<shader_identity::IdentityResult>,
    before: Vec<u32>,
    after: Vec<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    terrain: Option<TerrainSubmission>,
    #[serde(skip_serializing_if = "Option::is_none")]
    projection: Option<BaseProjection>,
    cb: Vec<BufferPrefix>,
    #[serde(skip_serializing_if = "Option::is_none")]
    impostor: Option<ImpostorInputs>,
}

#[derive(Clone, Debug, Serialize)]
struct BaseProjection {
    applied: Option<bool>,
    eye: usize,
    hs: bool,
    ds: bool,
    gs: bool,
    generated: Option<[u32; 16]>,
    buffers: Vec<BufferPrefix>,
}

#[derive(Clone, Debug, Serialize)]
struct TerrainSubmission {
    #[serde(skip_serializing_if = "Option::is_none")]
    albedo: Option<[[u32; 2]; 2]>,
    hull_camera: Option<bool>,
    domain_camera: Option<bool>,
    camera: Option<bool>,
    ordinal: usize,
    indirect: Option<[u32; 4]>,
    gs: bool,
    hs: Option<String>,
    ds: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
struct BufferPrefix {
    stage: &'static str,
    slot: u32,
    first: u32,
    count: u32,
    range_known: bool,
    bits: Option<Vec<u32>>,
}

struct Trace {
    owner_four: bool,
    tess_writer: bool,
    base_sources: bool,
    group_sources: bool,
    terrain: bool,
    ordinal: usize,
    color: bool,
    interval: bool,
    residual_bark: bool,
    eye: usize,
    frame: i64,
    evidence: Evidence,
    resources: Option<(ID3D11Texture2D, ID3D11Texture2D)>,
    block: Option<&'static str>,
    error: Option<String>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Scope {
    Velocity,
    BarkColor,
    Interval,
    Terrain,
    Base,
}

pub(crate) fn scope(scope: Scope, draw: impl FnOnce()) {
    let base_sources = scope == Scope::Base;
    let color = scope == Scope::BarkColor;
    let interval = scope == Scope::Interval;
    let terrain = scope == Scope::Terrain;
    let selected = harness::frame_identity()
        .filter(|&frame| {
            if base_sources {
                harness::base_sources_requested(frame)
            } else if terrain {
                harness::terrain_sources_requested(frame)
            } else if interval {
                harness::interval_trace_requested(frame)
            } else if color {
                harness::bark_color_trace_requested(frame)
            } else {
                harness::velocity_trace_requested(frame)
            }
        })
        .and_then(|frame| {
            Some((
                frame,
                harness::diagnostic_capture_id()?,
                crate::testing::visual::metadata().mode?,
            ))
        });
    let Some((frame, id, mode)) = selected else {
        draw();
        return;
    };
    let packed = mode == RenderMode::SinglePass;
    let group_sources = interval && harness::group_sources_requested(frame);
    let tess_writer = terrain && harness::tess_writer_requested(frame);
    let eye = if group_sources || base_sources || tess_writer {
        if packed { 0 } else { draw_index() }
    } else {
        usize::from(!terrain && (!interval || !harness::left_interval_requested(frame)))
    };
    if !packed && draw_index() != eye {
        draw();
        return;
    }
    let residual_bark = !terrain && !interval && harness::residual_bark_requested(frame);
    let owner_four = tess_writer && harness::lake_owner_four_requested(frame);
    let previous = ACTIVE.replace(Some(Trace {
        owner_four,
        tess_writer,
        base_sources,
        group_sources,
        terrain,
        ordinal: 0,
        color,
        interval,
        residual_bark,
        eye,
        frame,
        evidence: Evidence {
            id,
            points: if base_sources {
                &[
                    [236, 103],
                    [188, 105],
                    [145, 80],
                    [99, 79],
                    [28, 46],
                    [29, 47],
                    [30, 48],
                    [144, 76],
                ]
            } else if group_sources && harness::group_residual_requested(frame) {
                &[
                    [145, 80],
                    [99, 79],
                    [268, 65],
                    [273, 63],
                    [289, 65],
                    [289, 64],
                    [97, 303],
                    [302, 65],
                ]
            } else if group_sources {
                &GROUP_POINTS
            } else if owner_four {
                &[
                    [9, 258],
                    [18, 354],
                    [3, 308],
                    [0, 282],
                    [0, 256],
                    [23, 306],
                    [186, 161],
                    [187, 162],
                ]
            } else if tess_writer {
                &[[9, 258], [18, 354], [3, 308], [0, 282], [0, 256], [23, 306]]
            } else if terrain {
                &[[204, 150], [307, 166]]
            } else if interval {
                &INTERVAL_POINTS
            } else if residual_bark {
                &RESIDUAL_POINTS
            } else {
                &POINTS
            },
            dither: if base_sources || interval || terrain {
                None
            } else if color {
                harness::color_dither(frame)
            } else {
                harness::bark_dither(frame)
            },
            packed,
            draws: Vec::new(),
        },
        resources: None,
        block: None,
        error: None,
    }));
    draw();
    if let Some(trace) = ACTIVE.replace(previous) {
        let mut record = empty_stage_record(
            trace.frame,
            trace.eye,
            if base_sources {
                Stage::BaseSources
            } else if terrain {
                Stage::TerrainSources
            } else if interval {
                Stage::IntervalTrace
            } else if color {
                Stage::BarkColorTrace
            } else {
                Stage::VelocityTrace
            },
        );
        record.error = trace.error.or_else(|| {
            trace
                .evidence
                .draws
                .is_empty()
                .then(|| "velocity trace: no observed submissions".into())
        });
        record.velocity = Some(trace.evidence);
        let mut state = STATE.lock();
        if state.frame == Some(frame) {
            state.records.push(record)
        }
    }
}

#[cfg(feature = "profiler")]
pub(crate) fn type_switch(next: Option<*mut RenderBlockTypeBase>) {
    ACTIVE.with_borrow_mut(|active| {
        if let Some(t) = active {
            t.block = next.and_then(|p| unsafe { p.as_ref()?.get_type_name_str() });
        }
    });
}

pub(crate) fn submit(
    context: *mut c_void,
    kind: &'static str,
    args: [i64; 5],
    draw: impl FnOnce(),
) {
    submit_impl(context, kind, args, None, draw);
}

pub(crate) fn submit_indirect(
    context: *mut c_void,
    buffer: *mut c_void,
    offset: u32,
    draw: impl FnOnce(),
) {
    submit_impl(
        context,
        "instanced_indirect",
        [offset.into(), 0, 0, 0, 0],
        Some(buffer),
        draw,
    );
}

fn submit_impl(
    context: *mut c_void,
    kind: &'static str,
    args: [i64; 5],
    buffer: Option<*mut c_void>,
    draw: impl FnOnce(),
) {
    harness::draw_census::on_submission(kind.ends_with("_promoted"));
    let mut draw = Some(draw);
    ACTIVE.with_borrow_mut(|active| {
        let Some(t) = active.as_mut().filter(|t| t.error.is_none()) else {
            return;
        };
        if t.group_sources && jc3vr_render::probes::state::current_pass_id()!=jc3gi::graphics_engine::render_engine::RenderPassId::RP_VEGETATIONGROUP2 as u8 {return;}
        if t.color
            && !(t.block == Some("VegetationBark")
                && kind == "indexed_instanced_indirect"
                && (matches!(args[0], 36660 | 37960 | 36860) || (t.residual_bark && jc3vr_render::probes::state::current_pass_id()==jc3gi::graphics_engine::render_engine::RenderPassId::RP_VEGETATION_OPAQUE as u8)))
        {
            return;
        }
        let result = (|| {
            ensure!(t.evidence.draws.len() < LIMIT, "submission limit exceeded");
            let ctx = unsafe { ID3D11DeviceContext::from_raw_borrowed(&context) }
                .context("missing raw context")?;
            t.record(ctx, kind, args, buffer, || draw.take().unwrap()())
        })();
        if let Err(e) = result {
            t.error = Some(format!("velocity trace: {e:#}"))
        }
    });
    if let Some(draw) = draw {
        jc3vr_render::stereo::single_pass::detour_timing::forward(draw);
    }
}
