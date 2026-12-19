//! A capture-gated census of the draw calls one frame issues.
//!
//! For every draw call the engine makes inside a render pass on the diagnostic frame, it records the
//! pass, the render-block type that issued it, the bound vertex and pixel shaders, the device-context
//! entry point, and how the stereo draw path submitted it: promoted to an instance-doubled draw,
//! re-issued once per eye, forwarded once, or not submitted at all. Calls that agree on all of that
//! are folded into one entry with a count, so a frame's census stays a few hundred rows.
//!
//! The record names what draws in a pass range and how each family is treated under the collapse,
//! which is the starting point for chasing a defect to its drawer and for the draw-call census. It
//! observes only: nothing here changes a draw. The draw-path detours it hangs off are the stereo
//! draw path's, so a mode that does not install them records no calls.
//!
//! In the sun-shadow passes, and for a car's paint in every pass, the census also reads back the
//! vertex constants and the target of the first calls of each entry ([`DrawSample`]): the global
//! constants (the camera row and the light matrix the dynamic casters project through), the
//! instance constants the static casters' premultiplied matrix arrives in, a model's world matrix,
//! and the bound viewport and depth target. In a shadow pass they say where a caster lands in its
//! atlas slice, to set against where the lookup reads it; in the other passes, where the same car is
//! drawn on screen. For a car's paint in a shadow pass, once the pass has drawn, the census also
//! reads back the slice's depths in a window around the texel the car's origin projects to
//! ([`AtlasWindow`]), which says where the car actually landed.

use std::{
    cell::RefCell,
    collections::BTreeMap,
    ffi::c_void,
    sync::atomic::{AtomicBool, Ordering},
};

#[cfg(feature = "profiler")]
use jc3gi::graphics_engine::render_engine::RenderBlockTypeBase;
use jc3gi::graphics_engine::render_engine::RenderPassId;
use jc3vr_render::{
    probes::{
        RawDrawKind,
        state::{
            bound_vertex_shader_patched, current_pass_id, per_eye_reissue_eye, split_run_eye,
            vertex_identity_lookup,
        },
    },
    readback::{read_mapped, staging_texture},
    stereo::single_pass::{shader_identity, shader_identity::IdentityResult},
};
use jc3vr_view::stereo::draw_index;
use parking_lot::Mutex;
use serde::Serialize;
use windows::{
    Win32::Graphics::{
        Direct3D11::{
            D3D11_DEPTH_STENCIL_VIEW_DESC, D3D11_DSV_DIMENSION_TEXTURE2D,
            D3D11_DSV_DIMENSION_TEXTURE2DARRAY, D3D11_TEXTURE2D_DESC, D3D11_VIEWPORT,
            ID3D11DepthStencilView, ID3D11DeviceContext, ID3D11PixelShader, ID3D11Texture2D,
            ID3D11VertexShader,
        },
        Dxgi::Common::{DXGI_FORMAT_D16_UNORM, DXGI_FORMAT_R16_TYPELESS, DXGI_FORMAT_R16_UNORM},
    },
    core::Interface,
};

use crate::harness::bound_buffer::{ShaderStage, read_bound_constant_buffer};

/// The census of one frame, as the capture metadata carries it.
#[derive(Clone, Debug, Serialize)]
pub(crate) struct DrawCensus {
    pub(crate) frame: i64,
    pub(crate) calls: u64,
    pub(crate) submissions: u64,
    pub(crate) entries: Vec<CensusEntry>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) error: Option<String>,
}

/// One group of draw calls that agree on everything the census distinguishes.
#[derive(Clone, Debug, Serialize)]
pub(crate) struct CensusEntry {
    /// The engine dispatch the call belongs to: one under the collapse, one per eye otherwise.
    pub(crate) dispatch: usize,
    pub(crate) pass: u8,
    pub(crate) pass_name: String,
    /// The render-block type running when the call was made, when the type switch is observed.
    pub(crate) block: Option<&'static str>,
    pub(crate) vertex_shader: ShaderName,
    /// Whether the bound vertex shader is one the single-pass rewrite patched.
    pub(crate) vertex_patched: bool,
    pub(crate) pixel_shader: ShaderName,
    pub(crate) entry: &'static str,
    /// The eye of the per-eye render-block re-issue the call was made inside, if any.
    pub(crate) reissue_eye: Option<usize>,
    /// The eye of the split fullscreen pass run the call was made inside, if any. A split pass runs
    /// its whole draw sequence once per eye, so the second run's calls are the collapse's own.
    pub(crate) split_eye: Option<usize>,
    pub(crate) treatment: Treatment,
    pub(crate) calls: u32,
    pub(crate) submissions: u32,
    /// The vertex constants and target of the entry's first calls, in a sun-shadow pass or for a
    /// car's paint.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(crate) samples: Vec<DrawSample>,
}

/// The vertex constants and the target one sampled draw was made with. Each constant buffer is the
/// floats of its bound range up to the rows the casters read, or `None` when the slot was unbound
/// or the readback failed.
#[derive(Clone, Debug, Serialize)]
pub(crate) struct DrawSample {
    /// Constant buffer 0, the global constants.
    pub(crate) globals: Option<Vec<f32>>,
    /// Constant buffer 1, the instance constants.
    pub(crate) instance: Option<Vec<f32>>,
    /// Constant buffer 6, a model's render-block instance constants (its world matrix first).
    pub(crate) model: Option<Vec<f32>>,
    /// The first bound viewport: the top-left corner, the size, and the depth range.
    pub(crate) viewport: Option<[f32; 6]>,
    /// The bound depth target, when one is.
    pub(crate) depth_target: Option<DepthTarget>,
    /// For a car's paint in a shadow pass, the target's depths around the car once the pass drew.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) atlas_window: Option<AtlasWindow>,
}

/// A square of a shadow slice's depths read back after its pass drew, around the texel a car's
/// shadow draw projects the car's origin to.
#[derive(Clone, Debug, Serialize)]
pub(crate) struct AtlasWindow {
    /// The texel the car's origin projects to, through the draw's own constants and viewport.
    pub(crate) center: [i32; 2],
    /// The window's top-left texel.
    pub(crate) origin: [i32; 2],
    /// The window's side in texels.
    pub(crate) size: u32,
    /// The 16-bit depths, row by row; a texel outside the slice reads as the far plane.
    pub(crate) depths: Vec<u16>,
}

/// The depth-stencil view a sampled draw writes and the texture behind it.
#[derive(Clone, Debug, Serialize)]
pub(crate) struct DepthTarget {
    /// The texture's width, height, and array size.
    pub(crate) texture: [u32; 3],
    /// The view's first array slice and slice count, for a view of a texture array.
    pub(crate) slices: Option<[u32; 2]>,
}

/// What the shader registries know about a bound shader.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub(crate) enum ShaderName {
    Unbound,
    /// The program name the engine created the shader under.
    Named {
        name: String,
    },
    /// The SHA-256 of the engine's own bytecode, for a shader created without a name.
    Pristine {
        sha256: String,
    },
    /// The registry was not armed or had no record of the shader.
    Unknown {
        reason: &'static str,
    },
}

/// How the draw path submitted a call.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Treatment {
    /// Not submitted: a treatment consumed the call without drawing it.
    Suppressed,
    /// Submitted once, unchanged.
    Once,
    /// Promoted to one draw carrying both eyes as instances.
    InstanceDoubled,
    /// Submitted once per eye.
    PerEye,
    /// Submitted more than twice.
    Repeated,
}

impl Treatment {
    fn classify(submissions: u32, promoted: bool) -> Self {
        match (submissions, promoted) {
            (_, true) => Self::InstanceDoubled,
            (0, false) => Self::Suppressed,
            (1, false) => Self::Once,
            (2, false) => Self::PerEye,
            _ => Self::Repeated,
        }
    }
}

/// Start or stop recording at a render pass's draw, for the frame the capture chose. Recording is
/// limited to the passes the request covers by the caller asking at each pass.
pub(crate) fn begin_pass() {
    let frame = crate::harness::draw_census_frame();
    let mut recorder = RECORDER.lock();
    recorder.close_open();
    match frame {
        Some(frame) => {
            if recorder.frame != Some(frame) {
                recorder.reset(frame);
            }
            RECORDING.store(true, Ordering::Release);
        }
        None => RECORDING.store(false, Ordering::Release),
    }
}

/// Close the pass's last call, so a submission after the pass cannot be attributed to it, and read
/// back the atlas windows the pass's car shadows asked for.
pub(crate) fn end_pass() {
    if RECORDING.swap(false, Ordering::AcqRel) {
        let windows = read_atlas_windows();
        let mut recorder = RECORDER.lock();
        recorder.close_open();
        for (key, index, window) in windows {
            if let Some(sample) = recorder
                .samples
                .get_mut(&key)
                .and_then(|samples| samples.get_mut(index))
            {
                sample.atlas_window = Some(window);
            }
        }
    } else {
        PENDING_WINDOWS.with_borrow_mut(Vec::clear);
    }
}

/// Note the render-block type the pass switches to, for the calls that follow.
#[cfg(feature = "profiler")]
pub(crate) fn type_switch(next: Option<*mut RenderBlockTypeBase>) {
    if !RECORDING.load(Ordering::Acquire) {
        return;
    }
    // SAFETY: the engine passes either null or a live render-block type whose type name is a static
    // string in the module image.
    let name = next.and_then(|p| unsafe { p.as_ref()?.get_type_name_str() });
    RECORDER.lock().block = name;
}

/// Record a draw call arriving at a device-context entry point.
///
/// # Safety
///
/// `context` must be the live immediate context the detoured entry was called on.
pub(crate) unsafe fn on_call(kind: RawDrawKind, context: *mut c_void) {
    if !RECORDING.load(Ordering::Acquire) {
        return;
    }
    // SAFETY: per this function's contract, the pointer is the live COM interface pointer; the
    // borrowed reference ends with this call and takes no reference count.
    let Some(ctx) = (unsafe { <ID3D11DeviceContext as Interface>::from_raw_borrowed(&context) })
    else {
        return;
    };
    let mut vs: Option<ID3D11VertexShader> = None;
    let mut ps: Option<ID3D11PixelShader> = None;
    // SAFETY: `ctx` is the live immediate context; the getters only read bound state.
    unsafe {
        ctx.VSGetShader(&mut vs, None, None);
        ctx.PSGetShader(&mut ps, None, None);
    }
    let key = CallKey {
        dispatch: draw_index(),
        pass: current_pass_id(),
        block: None,
        vertex_shader: vertex_name(vs.as_ref()),
        vertex_patched: bound_vertex_shader_patched(),
        pixel_shader: pixel_name(ps.as_ref()),
        entry: kind.name(),
        reissue_eye: per_eye_reissue_eye(),
        split_eye: split_run_eye(),
    };
    let mut recorder = RECORDER.lock();
    recorder.close_open();
    let key = CallKey {
        block: recorder.block,
        ..key
    };
    if (is_shadow_pass(key.pass) || is_car_paint(&key)) && recorder.wants_sample(&key) {
        let sample = draw_sample(ctx);
        let frame = recorder.frame;
        let samples = recorder.samples.entry(key.clone()).or_default();
        if is_shadow_pass(key.pass)
            && is_car_paint(&key)
            && let Some(frame) = frame
        {
            queue_atlas_window(ctx, &key, samples.len(), &sample, frame);
        }
        samples.push(sample);
    }
    recorder.open = Some(OpenCall {
        key,
        submissions: 0,
        promoted: false,
    });
    recorder.calls += 1;
}

/// Record one submission the draw path made for the open call. `promoted` marks the instance-doubled
/// promotion of a single-instance draw.
pub(crate) fn on_submission(promoted: bool) {
    if !RECORDING.load(Ordering::Acquire) {
        return;
    }
    let mut recorder = RECORDER.lock();
    recorder.submissions += 1;
    if let Some(open) = recorder.open.as_mut() {
        open.submissions += 1;
        open.promoted |= promoted;
    }
}

/// Take the census recorded for `frame`, or a census carrying the reason there is none.
pub(crate) fn take(frame: i64) -> DrawCensus {
    RECORDING.store(false, Ordering::Release);
    let mut recorder = RECORDER.lock();
    recorder.close_open();
    let recorded = recorder.frame == Some(frame);
    let census = DrawCensus {
        frame,
        calls: if recorded { recorder.calls } else { 0 },
        submissions: if recorded { recorder.submissions } else { 0 },
        entries: if recorded {
            recorder
                .tallies
                .iter()
                .map(|(key, tally)| {
                    let mut entry = key.entry(tally);
                    if let Some(samples) = recorder.samples.get(&key.call) {
                        entry.samples = samples.clone();
                    }
                    entry
                })
                .collect()
        } else {
            Vec::new()
        },
        error: if !recorded {
            Some("draw census: the requested frame was not recorded".into())
        } else if recorder.overflow {
            Some("draw census: entry limit exceeded".into())
        } else if recorder.tallies.is_empty() {
            Some("draw census: no draw calls observed".into())
        } else {
            None
        },
    };
    recorder.reset_empty();
    census
}

const MAX_ENTRIES: usize = 8192;
/// The calls of one entry whose constants are read back: every car body for a car's paint, which
/// draws each car through its own call, and the first few otherwise.
const CAR_SAMPLES: usize = 12;
const SHADOW_SAMPLES: usize = 2;
/// The most samples one frame reads back; each is a synchronous readback.
const MAX_SAMPLES: usize = 240;
/// The rows of the global constants the dynamic casters' shadow shaders read: the camera position
/// and the light matrix after it.
const SHADOW_GLOBAL_ROWS: u32 = 33;
/// The rows of the instance constants and of a model's constants that hold a matrix.
const SHADOW_MATRIX_ROWS: u32 = 4;

static RECORDING: AtomicBool = AtomicBool::new(false);
static RECORDER: Mutex<Recorder> = Mutex::new(Recorder {
    frame: None,
    block: None,
    open: None,
    tallies: BTreeMap::new(),
    calls: 0,
    submissions: 0,
    overflow: false,
    samples: BTreeMap::new(),
    sample_count: 0,
});

struct Recorder {
    frame: Option<i64>,
    block: Option<&'static str>,
    open: Option<OpenCall>,
    tallies: BTreeMap<TallyKey, Tally>,
    calls: u64,
    submissions: u64,
    overflow: bool,
    samples: BTreeMap<CallKey, Vec<DrawSample>>,
    sample_count: usize,
}

impl Recorder {
    /// Whether the next call of `key` is read back, counting it if so.
    fn wants_sample(&mut self, key: &CallKey) -> bool {
        let limit = if is_car_paint(key) {
            CAR_SAMPLES
        } else {
            SHADOW_SAMPLES
        };
        let taken = self.samples.get(key).map_or(0, Vec::len);
        if taken >= limit || self.sample_count >= MAX_SAMPLES {
            return false;
        }
        self.sample_count += 1;
        true
    }

    fn reset(&mut self, frame: i64) {
        self.reset_empty();
        self.frame = Some(frame);
    }

    fn reset_empty(&mut self) {
        self.frame = None;
        self.block = None;
        self.open = None;
        self.tallies.clear();
        self.calls = 0;
        self.submissions = 0;
        self.overflow = false;
        self.samples.clear();
        self.sample_count = 0;
    }

    fn close_open(&mut self) {
        let Some(open) = self.open.take() else {
            return;
        };
        let key = TallyKey {
            call: open.key,
            treatment: Treatment::classify(open.submissions, open.promoted),
        };
        if !self.tallies.contains_key(&key) && self.tallies.len() >= MAX_ENTRIES {
            self.overflow = true;
            return;
        }
        let tally = self.tallies.entry(key).or_default();
        tally.calls += 1;
        tally.submissions += open.submissions;
    }
}

struct OpenCall {
    key: CallKey,
    submissions: u32,
    promoted: bool,
}

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
struct CallKey {
    dispatch: usize,
    pass: u8,
    block: Option<&'static str>,
    vertex_shader: ShaderName,
    vertex_patched: bool,
    pixel_shader: ShaderName,
    entry: &'static str,
    reissue_eye: Option<usize>,
    split_eye: Option<usize>,
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct TallyKey {
    call: CallKey,
    treatment: Treatment,
}

impl TallyKey {
    fn entry(&self, tally: &Tally) -> CensusEntry {
        let call = &self.call;
        CensusEntry {
            dispatch: call.dispatch,
            pass: call.pass,
            pass_name: pass_name(call.pass),
            block: call.block,
            vertex_shader: call.vertex_shader.clone(),
            vertex_patched: call.vertex_patched,
            pixel_shader: call.pixel_shader.clone(),
            entry: call.entry,
            reissue_eye: call.reissue_eye,
            split_eye: call.split_eye,
            treatment: self.treatment,
            calls: tally.calls,
            submissions: tally.submissions,
            samples: Vec::new(),
        }
    }
}

/// Whether `pass` draws a sun-shadow cascade's static or dynamic atlas slice.
fn is_shadow_pass(pass: u8) -> bool {
    let pass = i32::from(pass);
    (RenderPassId::PRE_RP_STATIC_SHADOW_0 as i32..=RenderPassId::PRE_RP_SHADOW_7 as i32)
        .contains(&pass)
}

/// Whether `key` is a car's paint, which draws each car through its own call with the car's world
/// matrix; in a shadow pass, its shader projects that matrix through the global constants' light
/// matrix. The shaders arrive unnamed, so the render-block type identifies it.
fn is_car_paint(key: &CallKey) -> bool {
    key.block == Some(CAR_PAINT_BLOCK)
        || matches!(&key.vertex_shader, ShaderName::Named { name } if name.starts_with("carpaint"))
}

/// The render-block type that draws a car's paint.
const CAR_PAINT_BLOCK: &str = "CarPaintMM";

/// Read back the vertex constants and the target a draw is about to run with.
fn draw_sample(ctx: &ID3D11DeviceContext) -> DrawSample {
    let read = |slot, rows| {
        read_bound_constant_buffer(ctx, ShaderStage::Vertex, slot, rows)
            .ok()
            .and_then(|readback| readback.values)
    };
    DrawSample {
        globals: read(0, SHADOW_GLOBAL_ROWS),
        instance: read(1, SHADOW_MATRIX_ROWS),
        model: read(6, SHADOW_MATRIX_ROWS),
        viewport: bound_viewport(ctx),
        depth_target: bound_depth_target(ctx).map(|bound| bound.target),
        atlas_window: None,
    }
}

fn bound_viewport(ctx: &ID3D11DeviceContext) -> Option<[f32; 6]> {
    let mut viewport = D3D11_VIEWPORT::default();
    let mut count = 1u32;
    // SAFETY: `ctx` is the live immediate context; the getter writes at most `count` viewports.
    unsafe { ctx.RSGetViewports(&mut count, Some(&mut viewport)) };
    (count > 0).then_some([
        viewport.TopLeftX,
        viewport.TopLeftY,
        viewport.Width,
        viewport.Height,
        viewport.MinDepth,
        viewport.MaxDepth,
    ])
}

/// The bound depth target, with the texture behind it and the subresource the view writes.
struct BoundDepthTarget {
    target: DepthTarget,
    texture: ID3D11Texture2D,
    desc: D3D11_TEXTURE2D_DESC,
    subresource: Option<u32>,
}

fn bound_depth_target(ctx: &ID3D11DeviceContext) -> Option<BoundDepthTarget> {
    let mut view: Option<ID3D11DepthStencilView> = None;
    // SAFETY: `ctx` is the live immediate context; the getter only reads bound state.
    unsafe { ctx.OMGetRenderTargets(None, Some(&mut view)) };
    let view = view?;
    let mut view_desc = D3D11_DEPTH_STENCIL_VIEW_DESC::default();
    let mut desc = D3D11_TEXTURE2D_DESC::default();
    // SAFETY: `view` is a live view the context returned with a reference; the getters only read.
    let texture = unsafe {
        view.GetDesc(&mut view_desc);
        view.GetResource().ok()?.cast::<ID3D11Texture2D>().ok()?
    };
    // SAFETY: `texture` is the view's live texture.
    unsafe { texture.GetDesc(&mut desc) };
    let (slices, subresource) = if view_desc.ViewDimension == D3D11_DSV_DIMENSION_TEXTURE2DARRAY {
        // SAFETY: the view dimension names the union member.
        let array = unsafe { view_desc.Anonymous.Texture2DArray };
        let single = array.ArraySize == 1;
        (
            Some([array.FirstArraySlice, array.ArraySize]),
            single.then(|| array.MipSlice + array.FirstArraySlice * desc.MipLevels),
        )
    } else if view_desc.ViewDimension == D3D11_DSV_DIMENSION_TEXTURE2D {
        // SAFETY: the view dimension names the union member.
        (
            None,
            Some(unsafe { view_desc.Anonymous.Texture2D }.MipSlice),
        )
    } else {
        (None, None)
    };
    Some(BoundDepthTarget {
        target: DepthTarget {
            texture: [desc.Width, desc.Height, desc.ArraySize],
            slices,
        },
        texture,
        desc,
        subresource,
    })
}

/// The side of an atlas window in texels.
const ATLAS_WINDOW: i32 = 96;
/// The most atlas windows one pass reads back, so every cascade gets its share.
const MAX_ATLAS_WINDOWS: usize = 16;

/// An atlas window a car's shadow draw asked for, read back when its pass ends. The draw thread
/// that issues a pass's draws also ends it, so the queue is that thread's.
struct PendingWindow {
    key: CallKey,
    index: usize,
    ctx: ID3D11DeviceContext,
    texture: ID3D11Texture2D,
    desc: D3D11_TEXTURE2D_DESC,
    subresource: u32,
    center: [i32; 2],
}

thread_local! {
    static PENDING_WINDOWS: RefCell<Vec<PendingWindow>> = const { RefCell::new(Vec::new()) };
    static ATLAS_WINDOWS_TAKEN: RefCell<(i64, BTreeMap<u8, usize>)> =
        const { RefCell::new((i64::MIN, BTreeMap::new())) };
}

/// Queue the read-back of the depths around where `sample`'s car shadow draw puts the car's origin,
/// when its target is a single 16-bit depth slice and the pass's budget allows.
fn queue_atlas_window(
    ctx: &ID3D11DeviceContext,
    key: &CallKey,
    index: usize,
    sample: &DrawSample,
    frame: i64,
) {
    let within_budget = ATLAS_WINDOWS_TAKEN.with_borrow_mut(|(taken_frame, taken)| {
        if *taken_frame != frame {
            *taken_frame = frame;
            taken.clear();
        }
        let count = taken.entry(key.pass).or_default();
        *count += 1;
        *count <= MAX_ATLAS_WINDOWS
    });
    if !within_budget {
        return;
    }
    let (Some(center), Some(bound)) = (car_origin_texel(sample), bound_depth_target(ctx)) else {
        return;
    };
    let Some(subresource) = bound.subresource else {
        return;
    };
    if ![
        DXGI_FORMAT_R16_TYPELESS,
        DXGI_FORMAT_R16_UNORM,
        DXGI_FORMAT_D16_UNORM,
    ]
    .contains(&bound.desc.Format)
    {
        return;
    }
    PENDING_WINDOWS.with_borrow_mut(|pending| {
        pending.push(PendingWindow {
            key: key.clone(),
            index,
            ctx: ctx.clone(),
            texture: bound.texture,
            desc: bound.desc,
            subresource,
            center,
        })
    });
}

/// The texel a car's shadow draw projects the car's origin to: the world matrix's translation less
/// the global constants' camera row, through their light matrix, into the viewport.
fn car_origin_texel(sample: &DrawSample) -> Option<[i32; 2]> {
    let globals = sample.globals.as_deref()?;
    let model = sample.model.as_deref()?;
    let viewport = sample.viewport?;
    if globals.len() < 4 * SHADOW_GLOBAL_ROWS as usize || model.len() < 16 {
        return None;
    }
    let row = |r: usize| &globals[4 * r..4 * r + 4];
    let relative = [
        model[12] - row(4)[0],
        model[13] - row(4)[1],
        model[14] - row(4)[2],
        1.0,
    ];
    let clip: [f32; 4] =
        std::array::from_fn(|c| (0..4).map(|j| relative[j] * row(29 + j)[c]).sum());
    if clip[3].abs() < f32::EPSILON {
        return None;
    }
    let u = 0.5 * clip[0] / clip[3] + 0.5;
    let v = 0.5 - 0.5 * clip[1] / clip[3];
    let x = viewport[0] + u * viewport[2];
    let y = viewport[1] + v * viewport[3];
    (x.is_finite() && y.is_finite()).then(|| [x.floor() as i32, y.floor() as i32])
}

/// Read back this thread's queued atlas windows: each subresource once, then every window in it.
fn read_atlas_windows() -> Vec<(CallKey, usize, AtlasWindow)> {
    let pending = PENDING_WINDOWS.with_borrow_mut(std::mem::take);
    let mut windows = Vec::new();
    let mut done = vec![false; pending.len()];
    for first in 0..pending.len() {
        if done[first] {
            continue;
        }
        let head = &pending[first];
        let group: Vec<usize> = (first..pending.len())
            .filter(|&i| {
                pending[i].texture == head.texture && pending[i].subresource == head.subresource
            })
            .collect();
        for &i in &group {
            done[i] = true;
        }
        match read_slice_windows(head, group.iter().map(|&i| &pending[i])) {
            Ok(read) => windows.extend(
                group
                    .iter()
                    .zip(read)
                    .map(|(&i, window)| (pending[i].key.clone(), pending[i].index, window)),
            ),
            Err(error) => tracing::warn!("draw census: atlas window readback: {error:#}"),
        }
    }
    windows
}

fn read_slice_windows<'a>(
    head: &PendingWindow,
    group: impl Iterator<Item = &'a PendingWindow>,
) -> anyhow::Result<Vec<AtlasWindow>> {
    let ctx = &head.ctx;
    let desc = D3D11_TEXTURE2D_DESC {
        MipLevels: 1,
        ArraySize: 1,
        ..head.desc
    };
    // SAFETY: the census runs on the render thread with the live immediate context, and the copy
    // is a whole subresource of matching size and format, as depth-stencil copies must be.
    let staging = unsafe {
        let device = ctx.GetDevice()?;
        let staging = staging_texture(&device, &desc)?;
        ctx.CopySubresourceRegion(&staging, 0, 0, 0, 0, &head.texture, head.subresource, None);
        staging
    };
    let (width, height) = (desc.Width as i32, desc.Height as i32);
    let centers: Vec<[i32; 2]> = group.map(|pending| pending.center).collect();
    // SAFETY: the staging texture is `height` rows of `width` 16-bit texels, copied on `ctx`.
    unsafe {
        read_mapped(ctx, &staging, |mapped| {
            centers
                .iter()
                .map(|&center| {
                    let origin = [center[0] - ATLAS_WINDOW / 2, center[1] - ATLAS_WINDOW / 2];
                    let mut depths = Vec::with_capacity((ATLAS_WINDOW * ATLAS_WINDOW) as usize);
                    for y in origin[1]..origin[1] + ATLAS_WINDOW {
                        for x in origin[0]..origin[0] + ATLAS_WINDOW {
                            depths.push(if (0..width).contains(&x) && (0..height).contains(&y) {
                                let row = mapped.row(y as usize, width as usize * 2);
                                u16::from_le_bytes([row[2 * x as usize], row[2 * x as usize + 1]])
                            } else {
                                u16::MAX
                            });
                        }
                    }
                    AtlasWindow {
                        center,
                        origin,
                        size: ATLAS_WINDOW as u32,
                        depths,
                    }
                })
                .collect()
        })
    }
}

#[derive(Default)]
struct Tally {
    calls: u32,
    submissions: u32,
}

fn vertex_name(shader: Option<&ID3D11VertexShader>) -> ShaderName {
    let Some(shader) = shader else {
        return ShaderName::Unbound;
    };
    match vertex_identity_lookup(shader.as_raw() as usize) {
        Ok(Some(identity)) => match identity.name {
            Some(name) => ShaderName::Named { name },
            None => ShaderName::Pristine {
                sha256: hex(&identity.actual_sha256),
            },
        },
        Ok(None) => ShaderName::Unknown { reason: "unmapped" },
        Err(reason) => ShaderName::Unknown { reason },
    }
}

fn pixel_name(shader: Option<&ID3D11PixelShader>) -> ShaderName {
    let Some(shader) = shader else {
        return ShaderName::Unbound;
    };
    match shader_identity::lookup(shader) {
        IdentityResult::Mapped { identity } => ShaderName::Pristine {
            sha256: identity.pristine_sha256,
        },
        IdentityResult::Unarmed => ShaderName::Unknown { reason: "unarmed" },
        IdentityResult::Unmapped => ShaderName::Unknown { reason: "unmapped" },
        IdentityResult::Incomplete => ShaderName::Unknown {
            reason: "incomplete",
        },
        IdentityResult::InstallFailed => ShaderName::Unknown {
            reason: "install_failed",
        },
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn pass_name(pass: u8) -> String {
    if i32::from(pass) >= RenderPassId::RP_RENDERPASS_COUNT as i32 {
        return format!("unknown pass {pass}");
    }
    // SAFETY: `RenderPassId` is a contiguous `i32` enum starting at zero, and the id was checked to
    // lie below its count.
    let id = unsafe { std::mem::transmute::<i32, RenderPassId>(i32::from(pass)) };
    format!("{id:?}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_promotion_classifies_as_instance_doubled_whatever_the_count() {
        assert_eq!(Treatment::classify(1, true), Treatment::InstanceDoubled);
        assert_eq!(Treatment::classify(2, true), Treatment::InstanceDoubled);
    }

    #[test]
    fn the_submission_count_classifies_an_unpromoted_call() {
        assert_eq!(Treatment::classify(0, false), Treatment::Suppressed);
        assert_eq!(Treatment::classify(1, false), Treatment::Once);
        assert_eq!(Treatment::classify(2, false), Treatment::PerEye);
        assert_eq!(Treatment::classify(4, false), Treatment::Repeated);
    }

    #[test]
    fn calls_that_agree_fold_into_one_entry_split_by_treatment() {
        let mut recorder = Recorder {
            frame: Some(1),
            block: None,
            open: None,
            tallies: BTreeMap::new(),
            calls: 0,
            submissions: 0,
            overflow: false,
            samples: BTreeMap::new(),
            sample_count: 0,
        };
        let key = CallKey {
            dispatch: 0,
            pass: 3,
            block: Some("Block"),
            vertex_shader: ShaderName::Unbound,
            vertex_patched: false,
            pixel_shader: ShaderName::Unbound,
            entry: "indexed",
            reissue_eye: None,
            split_eye: None,
        };
        for submissions in [2, 2, 1] {
            recorder.open = Some(OpenCall {
                key: key.clone(),
                submissions,
                promoted: false,
            });
            recorder.close_open();
        }
        let entries: Vec<_> = recorder
            .tallies
            .iter()
            .map(|(key, tally)| key.entry(tally))
            .collect();
        assert_eq!(entries.len(), 2);
        assert_eq!(
            (
                entries[0].treatment,
                entries[0].calls,
                entries[0].submissions
            ),
            (Treatment::Once, 1, 1)
        );
        assert_eq!(
            (
                entries[1].treatment,
                entries[1].calls,
                entries[1].submissions
            ),
            (Treatment::PerEye, 2, 4)
        );
    }
}
