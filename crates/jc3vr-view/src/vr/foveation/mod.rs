//! Static foveated rendering (issue #29): drop a dithered fraction of the peripheral pixels before the
//! expensive scene shading passes run, then reconstruct them, so the GPU shades fewer fragments where the
//! HMD's optics blur detail anyway.
//!
//! Three cooperating pieces, driven from `jc3vr_render::hooks::graphics_engine::render_pass`:
//!
//! 1. **Mask-write** ([`mask_write`]): a full-screen pass over the main depth-stencil surface that tags a
//!    radial, dithered set of peripheral pixels with a free stencil bit (the mask bit), via a
//!    REPLACE-on-pass depth-stencil state. `foveation_mask_ps.hlsl` `discard`s the pixels to keep at full
//!    resolution, so only the dropped ones receive the bit. Runs once per eye, after the depth prepass has
//!    cleared stencil and before the foveated shading range.
//! 2. **Force-test** ([`apply_force_test`]): while the foveated shading passes run, the game's own
//!    `SetupRenderStates` is intercepted to inject a stencil *test* into each draw's packed depth-stencil
//!    index (`EQUAL 0` against the mask bit), so the GPU skips the tagged peripheral fragments. Only draws
//!    that don't already use stencil are touched, and only their stencil sub-index is rewritten, leaving
//!    their depth test intact.
//! 3. **Fill-in** ([`fill_in`]): a full-screen pass over the main colour buffer that reconstructs each
//!    dropped pixel from the average of its kept neighbours (`foveation_fill_ps.hlsl`), reading a copy of
//!    the colour buffer taken just before, and clears the mask bit on the dropped pixels so no later pass,
//!    the damage effect included, sees the dropped set. Runs once per eye, after the last foveated pass
//!    ([`FoveatedPasses::fill_before`]).
//!
//! [`FoveatedPasses`] names the passes the test is forced through: always the models, the vegetation,
//! and the creatures, and by default the G-buffer and lighting passes that write only their own pixels
//! and the terrain's detail passes, whose depth a second draw gives the dropped pixels
//! ([`FoveatedPasses::fills_depth`]). The mask never drops a cell the ambient occlusion reads a
//! normal from ([`FoveationParams::occlusion_size`]).
//!
//! The packed-index bit layout is documented on `jc3gi`'s `HContext_t::m_DepthStencilStateIndex`. The two
//! D3D passes borrow the engine's immediate context under `Context::m_Mutex`, the same discipline as
//! [`crate::vr::blit`] and [`crate::vr::mirror`]. On by default, but still experimental;
//! disabling it skips the two passes and the per-draw index rewrite; see
//! [`crate::vr::FoveationConfig`].

mod d3d;
mod pipeline;
#[cfg(test)]
mod tests;

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use jc3gi::graphics_engine::{graphics_engine::HContext_t, render_engine::RenderPassId};

pub(crate) use crate::vr::foveation::d3d::{capture_state, restore_state};
use crate::vr::foveation::pipeline::{FOVEATION, Foveation, with_context};

/// Raised by the render-pass hook for exactly the foveated shading range, so [`apply_force_test`] injects
/// the peripheral stencil test only into those draws.
pub static FORCE_STENCIL_TEST: AtomicBool = AtomicBool::new(false);

/// Raised with [`FORCE_STENCIL_TEST`] to force the opposite test: only the pixels the mask tagged
/// pass. For the depth-only draw of a pass whose depth the dropped pixels must still take.
pub static FORCE_STENCIL_COMPLEMENT: AtomicBool = AtomicBool::new(false);

/// The precomputed stencil-test bits to OR into a draw's packed depth-stencil index while
/// [`FORCE_STENCIL_TEST`] is set, or `0` when foveation is inactive. Published once per frame by the hook
/// so the hot per-draw path is two atomic loads, not a config-mutex acquire.
pub static STENCIL_TEST_BITS: AtomicU64 = AtomicU64::new(0);

/// The bits of a packed depth-stencil index that the stencil test occupies (`StencilEnable` through
/// `StencilPassOp`). Cleared before OR-ing in [`STENCIL_TEST_BITS`] so the injected test fully replaces
/// any prior stencil config while leaving the depth bits untouched.
const STENCIL_INDEX_MASK: u64 = 0x0000_00FF_7FFF_FFC0;

/// The `StencilEnable` bit of a packed depth-stencil index; a draw that already has it set uses
/// stencil for its own purpose and is left alone.
const STENCIL_ENABLE_BIT: u64 = 1 << 6;

/// The stencil bit the mask tags dropped pixels with. The engine's own stencil use leaves this bit
/// free: the damage effect's masked dynamic pass marks its models with the top bit, SMAA with its
/// edge mask, and the model, skin, road, water, screen-space reflection, outline, and ambient
/// occlusion passes the remaining bits.
pub const MASK_BIT: u32 = 0x04;

/// Parameters for the mask-write and fill-in passes, in surface-independent units; the passes
/// convert them to pixels against the live main-buffer size.
#[derive(Clone, Copy)]
pub struct FoveationParams {
    /// How the eyes are laid out on the target the passes run over.
    pub layout: EyeLayout,
    /// Foveal radius as a fraction of an eye's half-diagonal: inside it nothing is dropped.
    pub inner_fraction: f32,
    /// Radius (fraction of the half-diagonal) at which the drop reaches [`max_drop`](Self::max_drop).
    pub outer_fraction: f32,
    /// Maximum fraction of peripheral pixels dropped.
    pub max_drop: f32,
    /// The free stencil bit tagged on dropped pixels.
    pub mask_bit: u32,
    /// Diagnostic: the fill-in pass paints the dropped set magenta instead of reconstructing it.
    pub debug_show_mask: bool,
    /// The side of a drop cell in pixels: 1 drops single pixels, 2 drops whole 2 by 2 pixel quads.
    pub cell_px: u32,
    /// The size of the ambient occlusion's target over one eye, or `None` when it is not known. The
    /// occlusion reads one normal per texel, so when a texel spans more than one drop cell the
    /// cell holding that normal is never dropped, and the occlusion is computed from shaded normals
    /// alone.
    pub occlusion_size: Option<[u32; 2]>,
}

/// Where the eyes lie on the target a foveation pass runs over, each with its foveal centre as a UV in
/// `[0, 1]` of the eye's own region (the eye's principal point; `(0.5, 0.5)` is the region's centre).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum EyeLayout {
    /// The target holds one eye.
    Single { center_uv: glam::Vec2 },
    /// The target holds both eyes side by side, eye 0 in the left half (the single-pass collapse's
    /// double-wide target): each half is masked and filled as an eye-sized target would be.
    SideBySide { center_uv: [glam::Vec2; 2] },
}

/// The pass constants for `params` on a `width` x `height` target, matching the shaders'
/// `FoveationParams`: both eyes' centres in eye-local pixels, the inner and outer radii in pixels
/// (fractions of an eye's half-diagonal), the maximum drop, the debug flag, the first column of eye 1's
/// half (past the target when it holds one eye), the drop cell's side, padding, and the side of an
/// ambient-occlusion texel in pixels with its reciprocal. With a kept grid
/// ([`FoveationParams::occlusion_size`]) the maximum drop is scaled up by the cells the grid takes
/// out; without one the texel's side is negative and its reciprocal zero.
pub(crate) fn pass_constants(params: &FoveationParams, width: u32, height: u32) -> [f32; 16] {
    let (eye_width, centers, split) = match params.layout {
        EyeLayout::Single { center_uv } => (width, [center_uv; 2], width as f32 + 1.0),
        EyeLayout::SideBySide { center_uv } => (width / 2, center_uv, (width / 2) as f32),
    };
    let (eye_width, height) = (eye_width as f32, height as f32);
    // An occlusion texel larger than a drop cell holds cells the mask must keep, one in `kept`.
    let cell_px = params.cell_px as f32;
    let grid = params
        .occlusion_size
        .filter(|size| size.iter().all(|&side| side > 0))
        .map(|[w, h]| [eye_width / w as f32, height / h as f32])
        .filter(|texel_px| texel_px.iter().all(|&side| side > cell_px));
    let (occlusion_px, occlusion_per_px, drop_scale) = match grid {
        Some([w, h]) => {
            let kept = cell_px * cell_px / (w * h);
            ([w, h], [1.0 / w, 1.0 / h], 1.0 / (1.0 - kept))
        }
        None => ([-1.0; 2], [0.0; 2], 1.0),
    };
    let half_diag = 0.5 * (eye_width.powi(2) + height.powi(2)).sqrt();
    [
        centers[0].x * eye_width,
        centers[0].y * height,
        centers[1].x * eye_width,
        centers[1].y * height,
        params.inner_fraction * half_diag,
        params.outer_fraction * half_diag,
        params.max_drop * drop_scale,
        if params.debug_show_mask { 1.0 } else { 0.0 },
        split,
        cell_px,
        0.0,
        0.0,
        occlusion_px[0],
        occlusion_px[1],
        occlusion_per_px[0],
        occlusion_per_px[1],
    ]
}

/// Which render passes the peripheral stencil test is forced through.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FoveatedPasses {
    /// Add the terrain's detail passes, each drawn a second time without a pixel shader over the
    /// dropped pixels so they keep the depth the passes write
    /// (`single_pass.foveation_terrain_detail`).
    pub terrain_detail: bool,
    /// Add the G-buffer passes that write only their own pixels and leave depth to the prepasses:
    /// the terrain's apply passes, the road junctions, and the decals
    /// (`single_pass.foveation_gbuffer`).
    pub gbuffer: bool,
    /// Add the lighting passes that write only their own pixels, from the deferred lights through
    /// the fog gradient, and move the fill-in to just after them (`single_pass.foveation_lighting`).
    pub lighting: bool,
}

impl FoveatedPasses {
    /// Whether the peripheral stencil test is forced through `pass`.
    #[inline]
    pub fn contains(self, pass: i32) -> bool {
        let within =
            |&(lo, hi): &(RenderPassId, RenderPassId)| (lo as i32..=hi as i32).contains(&pass);
        within(&BASE_FOVEATED_PASSES)
            || (self.terrain_detail && within(&DEPTH_FILLED_FOVEATED_PASSES))
            || (self.gbuffer && GBUFFER_FOVEATED_PASSES.iter().any(within))
            || (self.lighting && LIGHTING_FOVEATED_PASSES.iter().any(within))
    }

    /// Whether `pass` writes depth the prepasses do not, so that after its foveated draw it is
    /// drawn again without a pixel shader under the opposite test.
    #[inline]
    pub fn fills_depth(self, pass: i32) -> bool {
        let (lo, hi) = DEPTH_FILLED_FOVEATED_PASSES;
        self.terrain_detail && (lo as i32..=hi as i32).contains(&pass)
    }

    /// The first pass the test is forced through: the mask-write runs just before it.
    #[inline]
    pub fn first(self) -> i32 {
        (0..RenderPassId::RP_RENDERPASS_COUNT as i32)
            .find(|&pass| self.contains(pass))
            .expect("the base passes are always foveated")
    }

    /// The pass the fill-in runs just before, or `None` when it runs at the start of the post
    /// effects.
    pub fn fill_before(self) -> Option<i32> {
        self.lighting
            .then_some(RenderPassId::RP_FOG_GRADIENT as i32 + 1)
    }
}

/// The passes the test is always forced through (inclusive): the models, the vegetation, and the
/// creatures.
const BASE_FOVEATED_PASSES: (RenderPassId, RenderPassId) =
    (RenderPassId::RP_MODELS_DYNAMIC, RenderPassId::RP_CREATURES);

/// The passes [`FoveatedPasses::terrain_detail`] adds (inclusive): the terrain's detail passes,
/// which write depth the prepasses do not.
const DEPTH_FILLED_FOVEATED_PASSES: (RenderPassId, RenderPassId) = (
    RenderPassId::RP_TERRAINPATCH_DETAIL_MID,
    RenderPassId::RP_TERRAINPATCH_DETAIL_LOW,
);

/// The G-buffer passes [`FoveatedPasses::gbuffer`] adds (inclusive ranges). Each writes the G-buffer
/// at its own pixels and no depth the prepasses have not already written, so a dropped pixel keeps
/// its depth for every later reader (the SSAO, the depth downsample, the fog, the water's depth test,
/// and FSR). The terrain's detail and base-mesh passes are left out: they write depth the prepasses
/// do not, and a dropped pixel without it changes the kept pixels that read its neighbourhood.
const GBUFFER_FOVEATED_PASSES: [(RenderPassId, RenderPassId); 3] = [
    (
        RenderPassId::RP_TERRAIN_APPLY_NEAR_DETAILED,
        RenderPassId::RP_TERRAIN_APPLY_FAR,
    ),
    (
        RenderPassId::RP_ROAD_JUNCTION,
        RenderPassId::RP_ROAD_JUNCTION_OPAQUE,
    ),
    (
        RenderPassId::RP_DECALS,
        RenderPassId::RP_SCREEN_SPACE_ROAD_DECALS,
    ),
];

/// The lighting passes [`FoveatedPasses::lighting`] adds (inclusive ranges). Each writes the lit
/// colour at its own pixels from that pixel's inputs alone, and nothing reads the lit colour's
/// neighbourhood until the fill-in has run after the last of them. The occlusion queries between
/// them stay out: a dropped pixel would no longer count towards a query's visible samples.
const LIGHTING_FOVEATED_PASSES: [(RenderPassId, RenderPassId); 4] = [
    (
        RenderPassId::RP_DEFERRED_LIGHTS,
        RenderPassId::RP_DEFERRED_LIGHTS,
    ),
    (RenderPassId::RP_BILLBOARD, RenderPassId::RP_BILLBOARD),
    (RenderPassId::RP_STARS, RenderPassId::RP_SKY_GRADIENT),
    (RenderPassId::RP_FOG_GRADIENT, RenderPassId::RP_FOG_GRADIENT),
];

/// Compute the packed stencil-*test* bits for `mask_bit`: `StencilEnable`, `StencilFunc = EQUAL` against a
/// zero reference through the mask bit, all ops `KEEP` (the test never writes). OR this into a draw's
/// packed index (after clearing [`STENCIL_INDEX_MASK`]) with a zero stencil reference so the tagged
/// peripheral pixels -- whose masked bits are non-zero -- fail the `0 == masked` test and are skipped.
pub fn packed_stencil_test(mask_bit: u32) -> u64 {
    const COMPARISON_EQUAL: u64 = 3; // D3D11_COMPARISON_EQUAL
    packed_stencil_comparison(mask_bit, COMPARISON_EQUAL)
}

/// The packed stencil-test bits of the opposite test to [`packed_stencil_test`]'s: `NOT_EQUAL`
/// against the same zero reference, so only the tagged peripheral pixels pass.
pub fn packed_stencil_complement(mask_bit: u32) -> u64 {
    const COMPARISON_NOT_EQUAL: u64 = 6; // D3D11_COMPARISON_NOT_EQUAL
    packed_stencil_comparison(mask_bit, COMPARISON_NOT_EQUAL)
}

fn packed_stencil_comparison(mask_bit: u32, comparison: u64) -> u64 {
    const STENCIL_OP_KEEP: u64 = 1; // D3D11_STENCIL_OP_KEEP
    let read_mask = u64::from(mask_bit) & 0xFF;
    STENCIL_ENABLE_BIT
        | (comparison << 7)              // StencilFunc.
        | (read_mask << 11)              // StencilReadMask.
        // StencilWriteMask left 0: the test must not write.
        | (STENCIL_OP_KEEP << 27)        // StencilFailOp.
        | (STENCIL_OP_KEEP << 32)        // StencilDepthFailOp.
        | (STENCIL_OP_KEEP << 36) // StencilPassOp.
}

/// Inject the peripheral stencil test into `ctx`'s staged depth-stencil index, if foveation is forcing it
/// and this draw doesn't already use stencil. Called from the `SetupRenderStates` detour before the
/// original flushes the index to D3D. A no-op unless [`FORCE_STENCIL_TEST`] is set and
/// [`STENCIL_TEST_BITS`] is non-zero, so the common (non-foveated) path costs two relaxed atomic loads.
///
/// # Safety
///
/// `ctx` must be the live render context `SetupRenderStates` was called with.
pub unsafe fn apply_force_test(ctx: *mut HContext_t) {
    if !FORCE_STENCIL_TEST.load(Ordering::Relaxed) {
        return;
    }
    let bits = STENCIL_TEST_BITS.load(Ordering::Relaxed);
    if bits == 0 {
        return;
    }
    let bits = if FORCE_STENCIL_COMPLEMENT.load(Ordering::Relaxed) {
        packed_stencil_complement(MASK_BIT)
    } else {
        bits
    };
    let Some(ctx) = (unsafe { ctx.as_mut() }) else {
        return;
    };
    // Draws that already drive stencil (their own masking) are left untouched.
    if ctx.m_DepthStencilStateIndex & STENCIL_ENABLE_BIT != 0 {
        return;
    }
    ctx.m_DepthStencilStateIndex = (ctx.m_DepthStencilStateIndex & !STENCIL_INDEX_MASK) | bits;
    ctx.m_StencilRef = 0;
}

/// Run the mask-write pass for one eye: tag the dropped peripheral pixels in the main depth-stencil
/// surface's stencil with the mask bit. Acquires the engine context internally under its mutex.
pub fn mask_write(params: FoveationParams) -> anyhow::Result<()> {
    with_context(|device, context| {
        let mut guard = FOVEATION.lock();
        if guard.is_none() {
            *guard = Some(Foveation::new(device)?);
        }
        let fov = guard
            .as_mut()
            .expect("the foveation pipeline was just ensured");
        // SAFETY: `context` is the live engine immediate context, held under its mutex by `with_context`.
        unsafe { fov.mask_write(device, context, params) }
    })
}

/// Run the fill-in pass for one eye: reconstruct the dropped peripheral pixels in the main colour buffer
/// from their kept neighbours, drawing every pixel (the kept ones pass through), and clear the mask
/// bit on the dropped pixels. For a point in the frame where the mask bit may no longer be in the
/// stencil. Acquires the engine context internally under its mutex.
#[inline]
pub fn fill_in(params: FoveationParams) -> anyhow::Result<()> {
    fill_in_with(params, false)
}

/// Run the fill-in pass for one eye under a stencil test against the mask bit, so only the dropped
/// pixels run the pixel shader, and clear the mask bit on them so no later pass sees the dropped
/// set. The mask bit must still be in the main depth surface's stencil. Acquires the engine context
/// internally under its mutex.
#[inline]
pub fn fill_in_dropped(params: FoveationParams) -> anyhow::Result<()> {
    fill_in_with(params, true)
}

fn fill_in_with(params: FoveationParams, stenciled: bool) -> anyhow::Result<()> {
    with_context(|device, context| {
        let mut guard = FOVEATION.lock();
        if guard.is_none() {
            *guard = Some(Foveation::new(device)?);
        }
        let fov = guard
            .as_mut()
            .expect("the foveation pipeline was just ensured");
        // SAFETY: `context` is the live engine immediate context, held under its mutex by `with_context`.
        unsafe { fov.fill_in(device, context, params, stenciled) }
    })
}

/// Tear down the foveation pipeline (COM release). Called from the VR runtime cleanup.
pub fn teardown() {
    *FOVEATION.lock() = None;
    FORCE_STENCIL_TEST.store(false, Ordering::Relaxed);
    FORCE_STENCIL_COMPLEMENT.store(false, Ordering::Relaxed);
    STENCIL_TEST_BITS.store(0, Ordering::Relaxed);
}
