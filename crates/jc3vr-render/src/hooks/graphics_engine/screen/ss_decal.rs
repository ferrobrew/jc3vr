//! The screen-space decal blocks' depth reconstruction, made per-eye under the single-pass collapse.
//!
//! A screen-space decal is a box volume rasterized over the G-buffer: its pixel shader samples the
//! scene depth under each covered pixel, reconstructs the camera-relative world position from it, and
//! keeps the pixel only if that position falls inside the decal's unit box. Two things it needs are
//! wrong under the collapse, and they are wrong in opposite directions:
//!
//! 1. **The reconstruction basis is pass state.** `CRenderBlockTypeSSDecal::Setup` builds
//!    `viewport-UV → NDC` composed with the inverse of the rotation-only view times the projection,
//!    and stages it on fragment `cb1[0..3]` **once per pass**. Under the collapse that projection is
//!    the single dispatch's -- one eye's -- so every decal in the other eye's half reconstructs
//!    against a frustum that is not its own, and the error turns with the camera.
//! 2. **The depth fetch addresses the whole double-wide target.** The same divided UV feeds both the
//!    basis rows and the depth-texture lookup. The basis wants the value normalized over *this eye's*
//!    viewport; the lookup wants it over the *double-wide* buffer, i.e. `(u + eye) · 0.5`. One value
//!    cannot be both, and the fetch is the one that is wrong: each eye reads the two-eye depth image
//!    stretched across its own half.
//!
//! So the fix is in two halves that only work together. This module re-issues the block's `Draw` once
//! per eye with that eye's half-viewport pinned, restages `cb1[0..3]` with that eye's basis, and
//! stages the horizontal offset `eye · 0.5` on a register past the ones the permutations use;
//! [`dxbc_stereo::bias_ssdecal_depth_uv`] rewrites those permutations to apply that offset to the
//! depth-fetch UV alone, leaving the basis rows reading the untouched per-viewport value. Neither half
//! is any use without the other: the rewrite with no staged offset biases nothing, and the staged
//! offset with no rewrite is read by nobody.
//!
//! The whole `Draw` is re-issued rather than just its `DrawIndexed`, because `Draw` also sets the
//! colour mask from the decal's channel flags and stages eight further fragment registers; re-issuing
//! the draw call alone would inherit whatever the last decal left behind. That is safe to do twice
//! because the pass blends with depth writes off and the two runs cover *disjoint* halves of the
//! target -- which is also why both viewport slots are pinned, so a permutation that routed to either
//! slot still lands in this eye.
//!
//! Behind [`SinglePassSwitch::SsdecalPerEye`]. The two halves are decided at different points in the
//! frame -- the rewrite when a shader is created, the staging when a decal is drawn -- so the flag
//! cannot switch them together: flipping it off leaves
//! already-rewritten permutations bound, fetching depth through an offset the draw path has stopped
//! staging. The debug UI therefore requests a shader reload when it changes, which is what actually
//! retracts (or applies) the rewrite, and [`shader_rewrite_enabled`] narrows the rewrite to the
//! configuration it can be right in. What is left is the interval between the toggle and the reload,
//! and [`neutralize_eye_bias`] holds the offset at a definite value across it.
//!
//! # The box geometry
//!
//! Those two together fix where each pixel of the decal reconstructs *from*. They do not move the box
//! itself: `Draw` bakes the instance's world-view-projection into **vertex** `cb1[0..3]` (followed by
//! the decal's view-independent box axes at `cb1[4..7]`), and the shared decal vertex program builds
//! clip with the multiply-add chain `Σ v.i · cb1[i] + cb1[3]`, so each of those four registers is a
//! *column* of the baked matrix and nothing in the collapse's per-eye machinery ever reaches them.
//! The decal therefore lands on the right surface in both eyes and at the same screen position in
//! both -- correct-looking in a screenshot, flat in a headset.
//!
//! Behind [`SinglePassSwitch::SsdecalGeometryPerEye`], the per-eye re-issue becomes
//! [`reproject_baked_cb_per_eye_staged`](crate::stereo::single_pass::reproject_baked_cb_per_eye_staged),
//! which post-multiplies that vertex upload by the eye's `M_eye` on its way through as the block
//! stages it. Only the vertex upload: the fragment restaging above is a separate constant buffer on a
//! separate stage and is left exactly as it is. The two are consistent afterwards rather than in
//! spite of each other -- the vertex program hands the pixel shader its screen UV as a projective
//! `TEXCOORD0` derived from the very clip position being reprojected, so moving the box into the
//! eye's own frustum is what makes the eye's own reconstruction basis the right one to read it with.

//!
//! # One draw for both eyes
//!
//! Behind [`SinglePassSwitch::SsdecalOnce`] the block is not re-issued at all. The decal's vertex
//! shader is reprojected at creation (`shader_policy`), so the engine's one `DrawIndexed` is
//! promoted to two instances with the viewport split and the box lands in each eye's half, and the
//! pixel permutations are rewritten by [`dxbc_stereo::localize_ssdecal`] to take their eye from the
//! pixel position. This module stages what they read: each eye's basis composed with the map from
//! a pixel position to that eye's viewport UV, in a mod-owned buffer bound for the draw
//! ([`once_rows`]). An extra view's walk draws with the same permutations, and stages its own camera
//! for every pixel ([`view_rows`]). The fragment registers the re-issue stages are left as the pass staged them;
//! the rewritten permutations no longer read them.

use std::sync::atomic::{AtomicBool, Ordering};

use detours_macro::detour;
use dxbc_stereo::{
    SSDECAL_EYES_CB_REGISTER, SSDECAL_EYES_CB_ROWS, SSDECAL_ROWS_PER_EYE, SSDECAL_TARGET_ROW,
};
use glam::Mat4;
use jc3gi::{
    graphics_engine::{
        draw::SetFragmentProgramConstants,
        graphics_engine::{GraphicsEngine, HContext_t, RenderContext},
        render_block::{RBIInfo, RenderBlockSSDecal},
    },
    types::math::{Matrix4, Vector4},
};
use jc3vr_view::{
    stereo::{
        center_transform,
        config::SinglePassSwitch,
        engine_context::EngineContext,
        extra_view::{self, ExtraView},
        layout::collapse_active,
    },
    vr::{EyeRenderParams, render_params},
};
use parking_lot::Mutex;
use re_utilities::hook_library::HookLibrary;

use crate::stereo::single_pass::{PerEyeCb, config_flags};

pub(super) fn hook_library() -> HookLibrary {
    HookLibrary::new().with_static_binder(&SS_DECAL_DRAW_BINDER)
}

/// Whether the decal permutations should be rewritten as they are created, so their depth fetch reads
/// the offset this module stages. Read by the `CreateFragmentProgram` hook, which owns every
/// fragment-shader rewrite.
///
/// Gated on the collapse as well as on the block's own flag, because the rewrite is only ever right
/// for a draw the per-eye re-issue below covers: the spliced instruction halves the depth-fetch UV
/// unconditionally, which addresses one eye's half of a *double-wide* buffer and nothing else. In any
/// other configuration -- the collapse off, or single-pass off entirely -- a rewritten permutation
/// would sample the left half of a normal-width depth buffer stretched across the decal, so leaving
/// those permutations pristine is what keeps decals correct there. Both halves of this gate are
/// sampled at shader-creation time, so a toggle only reaches the permutations at the next shader
/// reload; the debug UI requests one when the flag changes, and [`ss_decal_draw`] keeps the interval
/// in between bounded.
pub(crate) fn shader_rewrite_enabled() -> bool {
    let enabled = jc3vr_view::stereo::layout::collapse_active()
        && config_flags().has(SinglePassSwitch::SsdecalPerEye);
    if enabled {
        // Sticky, never cleared: this is the same gate `create_fragment_program` reads to decide
        // whether to splice the depth-UV offset into a permutation, so a `true` here means a
        // rewritten permutation may now exist in the pass, for the rest of the session, even past a
        // later toggle-off (the permutation itself stays bound, stale, until the reload it triggers
        // lands). [`neutralize_eye_bias`] reads this latch rather than re-deriving the condition,
        // because a live re-check would go back to `false` on toggle-off and skip the very interval
        // it exists to cover.
        EVER_REWRITTEN.store(true, Ordering::Relaxed);
    }
    enabled
}

/// Whether the decals are drawn once for both eyes: the collapse is live and both the per-eye fix
/// and its once-drawn form are switched on. Read when the decal's vertex and pixel shaders are
/// created, which is when the two rewrites the once-drawn form needs are applied.
pub(crate) fn once_enabled() -> bool {
    let flags = config_flags();
    collapse_active()
        && flags.has(SinglePassSwitch::SsdecalPerEye)
        && flags.has(SinglePassSwitch::SsdecalOnce)
}

/// Record that a decal permutation was created with the eye localisation, so [`ss_decal_draw`]
/// stages the rows it reads. The latch follows the last permutation created: a shader reload
/// re-creates all twelve under one answer.
pub(crate) fn record_localized() {
    LOCALIZED.store(true, Ordering::Relaxed);
}

/// Release the mod-owned buffer, so it does not outlive an eject.
pub(crate) fn release() {
    let mut once = ONCE.lock();
    once.rows.release();
    once.staged = None;
    LOCALIZED.store(false, Ordering::Relaxed);
}

/// Whether the decal permutations now bound read their eye from the pixel position.
static LOCALIZED: AtomicBool = AtomicBool::new(false);

/// Whether [`shader_rewrite_enabled`] has ever answered `true` this session, so a rewritten `ssdecal`
/// permutation may exist. See [`shader_rewrite_enabled`] for why this is a latch rather than a
/// re-derived condition.
static EVER_REWRITTEN: AtomicBool = AtomicBool::new(false);

#[detour(address = jc3gi::graphics_engine::render_block::RenderBlockSSDecal::Draw_ADDRESS)]
fn ss_decal_draw(this: *const RenderBlockSSDecal, rc: *mut RenderContext, info: *const RBIInfo) {
    let detour = SS_DECAL_DRAW.get().unwrap();
    if let Some(view) = extra_view::current()
        && LOCALIZED.load(Ordering::Relaxed)
    {
        // SAFETY: `rc` is the live render context the engine passed into `Draw`.
        if unsafe { bind_view_rows(rc, &view) } {
            detour.call(this, rc, info);
        }
        return;
    }
    if LOCALIZED.load(Ordering::Relaxed) && once_enabled() {
        // SAFETY: `rc` is the live render context the engine passed into `Draw`.
        if unsafe { bind_once_rows(rc) } {
            detour.call(this, rc, info);
            return;
        }
        // Without the rows the localized permutations read nothing valid; the re-issue below
        // cannot help them either, so the decal is left out of the frame.
        return;
    }
    // SAFETY: `rc` is the live render context the engine passed into `Draw`, read only for its
    // matrices and its graphics context; the closure re-invokes the original `Draw` trampoline.
    let handled = unsafe {
        per_eye(rc, || {
            detour.call(this, rc, info);
        })
    };
    if !handled {
        // This is the ordinary path -- single-pass off, the collapse off, or ordinary double-draw VR
        // all decline the per-eye re-issue and land here -- so the neutralizing write must not run
        // unconditionally: it stages into a slack row of a constant buffer pool shared with every
        // other block type in the frame (see `EYE_BIAS_REGISTER`), and it overwrites rather than
        // saves and restores whatever that row held. Gating on `EVER_REWRITTEN` confines that write
        // to sessions where a rewritten permutation could actually exist to be neutralized.
        if EVER_REWRITTEN.load(Ordering::Relaxed) {
            // SAFETY: `rc` is the live render context the engine passed into `Draw`.
            unsafe { neutralize_eye_bias(rc) };
        }
        detour.call(this, rc, info);
    }
}

/// Stage the left-half offset for a decal draw the per-eye re-issue declined, so a permutation that
/// *was* rewritten cannot read a stale value out of [`EYE_BIAS_REGISTER`].
///
/// The rewrite is decided at shader-creation time and the offset is staged at draw time, and the two
/// can disagree: the flag goes off (or the collapse does, or the VR frame the per-eye bases come from
/// is skipped) while permutations rewritten under the old answer are still bound. Those permutations
/// keep fetching depth through `cb1[13]`, and `cb1[13]` is a slack row of a pooled constant buffer
/// shared with every other block type in the frame, so with nothing staging it they read whatever the
/// last block happened to leave there -- an arbitrary offset, out of the texture as often as not, and
/// changing from draw to draw. Writing zero turns that into one definite, bounded outcome: the fetch
/// addresses the left half, which is what the unpatched pass does. It cannot be made
/// *correct* here -- the spliced `· 0.5` has no neutral value -- so the shader reload the debug UI
/// requests on the toggle is still what retracts the rewrite; this only keeps the meantime stable.
///
/// A permutation that was never rewritten is unaffected: the row sits past the registers it declares
/// and no shader in the pass reads it.
///
/// # Safety
///
/// `rc` must be the live [`RenderContext`] the detoured `Draw` received.
unsafe fn neutralize_eye_bias(rc: *mut RenderContext) {
    // SAFETY: `rc` is live per the caller contract.
    let Some(rc_ref) = (unsafe { rc.as_ref() }) else {
        return;
    };
    let ctx = rc_ref.m_Context;
    if ctx.is_null() {
        return;
    }
    // SAFETY: `ctx` is the render context's live graphics context, and the offset is one float4 row.
    unsafe { stage(ctx, EYE_BIAS_REGISTER, &eye_bias(0), 1) };
}

/// Stage and bind both eyes' rows for a decal drawn once, and report whether they are bound. The
/// rows depend only on the frame's cameras and the target's size, so they are uploaded when either
/// changes and otherwise only bound; the buffer stays bound after the draw, at a slot the mod's
/// other passes bind for themselves.
///
/// # Safety
///
/// `rc` must be the live [`RenderContext`] the detoured `Draw` received.
unsafe fn bind_once_rows(rc: *mut RenderContext) -> bool {
    // SAFETY: `rc` is live per the caller contract.
    let Some(rc_ref) = (unsafe { rc.as_ref() }) else {
        return false;
    };
    let view = rotation_only(&rc_ref.m_View);
    let (Some(left), Some(right), Some(center)) =
        (render_params(0), render_params(1), center_transform())
    else {
        return false;
    };
    let center = Mat4::from(center);
    // SAFETY: the graphics engine and its depth buffer are live on the draw thread inside a
    // dispatch.
    let size = unsafe {
        GraphicsEngine::get()
            .and_then(|ge| ge.m_MainDepthTexture.as_ref())
            .map(|depth| [f32::from(depth.m_Width), f32::from(depth.m_Height)])
    };
    let (Some([width, height]), Some(d3d)) = (size, EngineContext::get()) else {
        return false;
    };
    let inputs = Staged::Eyes(OnceInputs {
        view: view.data,
        projections: [
            left.projection_reverse_z.data,
            right.projection_reverse_z.data,
        ],
        turns: [
            left.orientation_delta.to_array(),
            right.orientation_delta.to_array(),
        ],
        offsets: [
            left.world_offset(center).to_array(),
            right.world_offset(center).to_array(),
        ],
        size: [width, height],
    });
    bind_staged(d3d, inputs, || {
        let bases = [left, right].map(|eye| eye_basis(&view, &eye, center));
        once_rows(&bases, width / 2.0, height)
    })
}

/// Stage and bind an extra view's rows for the localized permutations, and report whether they are
/// bound.
///
/// # Safety
///
/// `rc` must be the live [`RenderContext`] the detoured `Draw` received.
unsafe fn bind_view_rows(rc: *mut RenderContext, extra: &ExtraView) -> bool {
    // SAFETY: `rc` is live per the caller contract.
    let (Some(rc_ref), Some(d3d)) = (unsafe { rc.as_ref() }, EngineContext::get()) else {
        return false;
    };
    let view = rotation_only(&rc_ref.m_View);
    let projection = rc_ref.m_ProjectionF;
    let inputs = Staged::View(ViewInputs {
        view: view.data,
        projection: projection.data,
        size: extra.size,
        target: extra.target,
    });
    bind_staged(d3d, inputs, || {
        view_rows(
            &reconstruction_basis(&view, &projection),
            extra.size,
            extra.target,
        )
    })
}

/// Bind the localized permutations' buffer, first writing `rows` into it when it holds anything but
/// what `inputs` makes. Reports whether it is bound.
fn bind_staged(
    d3d: EngineContext,
    inputs: Staged,
    rows: impl FnOnce() -> [Vector4; ONCE_ROWS],
) -> bool {
    let bound = d3d.with_lock(|ctx| {
        let mut once = ONCE.lock();
        // SAFETY: the engine's immediate context, under its own mutex.
        unsafe {
            if once.staged != Some(inputs) {
                once.rows.upload(ctx, &rows())?;
                once.staged = Some(inputs);
            }
            if let Some(buffer) = once.rows.buffer() {
                OnceRows::bind_pixel(ctx, buffer);
            }
        }
        Ok::<_, windows::core::Error>(())
    });
    match bound {
        Ok(()) => true,
        Err(error) => {
            if !ONCE_WARNED.swap(true, Ordering::Relaxed) {
                tracing::warn!(
                    target: "single_pass",
                    "ssdecal: could not stage the eyes' rows ({error}); the decals are not drawn",
                );
            }
            false
        }
    }
}

/// The rows a decal drawn once reads: each eye's basis over pixel coordinates, then the target row.
///
/// The pass's basis `B` takes an eye's viewport UV and a depth as `u · B0 + v · B1 + depth · B2 +
/// B3`. A pixel at `(x, y)` of the double-wide target lies at `u = x / eye_width - eye` and
/// `v = y / height` of its eye, so over pixel coordinates the rows are `B0 / eye_width`,
/// `B1 / height`, `B2`, and `B3 - eye · B0`. The target row scales a pixel position into the UV of
/// the whole target and holds the first column of the right eye's half.
fn once_rows(bases: &[[f32; 16]; 2], eye_width: f32, height: f32) -> [Vector4; ONCE_ROWS] {
    let mut rows = [Vector4 { data: [0.0; 4] }; ONCE_ROWS];
    for (eye, basis) in bases.iter().enumerate() {
        let row = |index: usize| -> [f32; 4] {
            basis[4 * index..4 * index + 4]
                .try_into()
                .expect("four floats")
        };
        let block = eye * SSDECAL_ROWS_PER_EYE as usize;
        rows[block].data = row(0).map(|term| term / eye_width);
        rows[block + 1].data = row(1).map(|term| term / height);
        rows[block + 2].data = row(2);
        rows[block + 3].data = std::array::from_fn(|lane| row(3)[lane] - eye as f32 * row(0)[lane]);
    }
    rows[SSDECAL_TARGET_ROW as usize].data = [0.5 / eye_width, 1.0 / height, eye_width, 0.0];
    rows
}

/// The rows a decal reads in an extra view of `size` in the corner of a `target`-sized buffer: the
/// view's basis over pixel coordinates in both blocks, and a boundary no pixel reaches.
fn view_rows(basis: &[f32; 16], size: [u32; 2], target: [u32; 2]) -> [Vector4; ONCE_ROWS] {
    let [width, height] = size.map(|side| side as f32);
    let mut rows = once_rows(&[*basis; 2], width, height);
    let (left, right) = rows.split_at_mut(SSDECAL_ROWS_PER_EYE as usize);
    right[..left.len()].copy_from_slice(left);
    let [target_width, target_height] = target.map(|side| side as f32);
    rows[SSDECAL_TARGET_ROW as usize].data =
        [target_width.recip(), target_height.recip(), f32::MAX, 0.0];
    rows
}

/// What the staged rows were built from.
#[derive(Clone, Copy, PartialEq)]
enum Staged {
    Eyes(OnceInputs),
    View(ViewInputs),
}

/// What an extra view's rows are built from.
#[derive(Clone, Copy, PartialEq)]
struct ViewInputs {
    view: [f32; 16],
    projection: [f32; 16],
    size: [u32; 2],
    target: [u32; 2],
}

/// What the eyes' rows are built from.
#[derive(Clone, Copy, PartialEq)]
struct OnceInputs {
    view: [f32; 16],
    projections: [[f32; 16]; 2],
    turns: [[f32; 4]; 2],
    offsets: [[f32; 3]; 2],
    size: [f32; 2],
}

/// The size of the eyes' buffer in rows.
const ONCE_ROWS: usize = SSDECAL_EYES_CB_ROWS as usize;

type OnceRows = PerEyeCb<ONCE_ROWS, SSDECAL_EYES_CB_REGISTER>;

/// The mod-owned buffer a decal drawn once reads, with what its contents were built from.
struct Once {
    rows: OnceRows,
    staged: Option<Staged>,
}

static ONCE: Mutex<Once> = Mutex::new(Once {
    rows: OnceRows::new(),
    staged: None,
});
static ONCE_WARNED: AtomicBool = AtomicBool::new(false);

/// The fragment constant-buffer slot the decal permutations read (`cbInstanceConsts`).
const INSTANCE_CB: i32 = 1;

/// The **vertex** constant-buffer slot the shared decal vertex program reads, also `cbInstanceConsts`
/// and also slot 1 -- a different buffer on a different stage from [`INSTANCE_CB`], staged through a
/// different entry point.
const VERTEX_INSTANCE_CB: i32 = 1;

/// The first of the four vertex registers [`RenderBlockSSDecal::Draw`] bakes the box's
/// world-view-projection into (`Draw` follows them with the box's axis basis at 4..7, which is
/// view-independent and must not be reprojected).
const WORLD_VIEW_PROJECTION_REGISTER: u32 = 0;

/// The first register of the pass's depth reconstruction basis, staged by the block type's `Setup`.
const BASIS_REGISTER: u32 = 0;

/// A `CMatrix4f` as the engine stages it: 4 float4 rows, row-major.
const MATRIX4_ROWS: u32 = 4;

/// Re-issue the decal `Draw` once per eye with that eye's reconstruction basis and depth-UV offset, or
/// return `false` when the intercept must not run (the flag is off, the render context or the per-eye
/// projections are unavailable, or the collapse intercept declines), in which case the caller draws
/// normally once.
///
/// # Safety
///
/// `rc` must be the live [`RenderContext`] the detoured `Draw` received, and `draw` must invoke the
/// block's original `Draw` trampoline.
unsafe fn per_eye(rc: *mut RenderContext, mut draw: impl FnMut()) -> bool {
    if !config_flags().has(SinglePassSwitch::SsdecalPerEye) {
        return false;
    }
    // SAFETY: `rc` is live per the caller contract.
    let Some(rc_ref) = (unsafe { rc.as_ref() }) else {
        return false;
    };
    let ctx = rc_ref.m_Context;
    if ctx.is_null() {
        return false;
    }
    let view = rotation_only(&rc_ref.m_View);
    let Some(bases) = eye_bases(&view) else {
        return false;
    };

    let mut render = |eye: usize| {
        // SAFETY: `ctx` is the render context's live graphics context; the basis is four float4 rows
        // and the offset is one.
        unsafe {
            stage(ctx, BASIS_REGISTER, &bases[eye], MATRIX4_ROWS);
            stage(ctx, EYE_BIAS_REGISTER, &eye_bias(eye), 1);
        }
        draw();
    };
    let handled = if config_flags().has(SinglePassSwitch::SsdecalGeometryPerEye) {
        // SAFETY: `rc` is the live render context the detoured `Draw` received, and `render` invokes
        // the block's original `Draw` trampoline.
        unsafe {
            crate::stereo::single_pass::reproject_baked_cb_per_eye_staged(
                rc,
                VERTEX_INSTANCE_CB,
                WORLD_VIEW_PROJECTION_REGISTER,
                crate::stereo::single_pass::BoundVsGate::Checked,
                &mut render,
            )
        }
    } else {
        crate::stereo::single_pass::draw_per_eye_half("SSDecal geometry", &mut render)
    };
    if handled {
        // Put the pass's own basis back, and the offset back to the left half. The type stages the
        // basis once per pass, ahead of every decal it covers, so leaving the second eye's behind
        // would hand it to any later decal this intercept declines -- and the staging array the
        // offset register lives in is shared with every other block type in the frame.
        //
        // Not behind a drop guard: this is per-draw staging data that the next `Draw` in the
        // block-type run restages from its own `Setup` before any shader reads it, so an unwind that
        // skips the restore leaves stale rows that are overwritten before use, not persistent engine
        // state like the water render context in `water.rs`.
        // SAFETY: as above; `view` and `m_ProjectionF` are the matrices `Setup` itself composed.
        unsafe {
            stage(
                ctx,
                BASIS_REGISTER,
                &reconstruction_basis(&view, &rc_ref.m_ProjectionF),
                MATRIX4_ROWS,
            );
            stage(ctx, EYE_BIAS_REGISTER, &eye_bias(0), 1);
        }
    }
    handled
}

/// The register the rewritten permutations read their depth-UV offset from.
///
/// It is one past the thirteen registers
/// [`RenderBlockTypeSSDecal::SetupConstantBuffers`](jc3gi::graphics_engine::render_block::RenderBlockTypeSSDecal::SetupConstantBuffers)
/// declares for this pass, and staging it is still sound: the engine rounds a declared row count up
/// to the next pool size class before binding a buffer, so thirteen rows get a **sixteen**-row buffer
/// and the flush uploads all sixteen from the base row the slot was given (zero here). Registers 13,
/// 14, and 15 are that rounding's slack, none of them read by the pass's own permutations, and no
/// other slot can be reached through them -- every constant-buffer slot in the engine is declared with
/// base row zero, and in this pass fragment slots 2 and 3 are declared empty while slot 0 is a
/// directly bound globals buffer rather than a staged one. The slack rows do persist in the shared
/// staging array after the pass, which is why the restore below puts this one back.
const EYE_BIAS_REGISTER: u32 = dxbc_stereo::SSDECAL_EYE_BIAS_REGISTER;

/// The offset that maps a `[0, 1]` per-eye UV onto `eye`'s half of the double-wide depth texture,
/// paired with the `· 0.5` the rewritten instruction applies: `u' = u · 0.5 + eye · 0.5`.
fn eye_bias(eye: usize) -> [f32; 4] {
    [eye as f32 * 0.5, 0.0, 0.0, 0.0]
}

/// Stage `rows` float4 registers at `register` of the decal permutations' fragment constant buffer.
///
/// # Safety
///
/// `ctx` must be a live graphics context and `data` must hold at least `rows` float4 rows.
unsafe fn stage(ctx: *mut HContext_t, register: u32, data: &[f32], rows: u32) {
    unsafe { SetFragmentProgramConstants(ctx, INSTANCE_CB, register, data.as_ptr(), rows) };
}

/// Both eyes' reconstruction bases, or `None` when no VR frame is in flight (flatscreen, or a frame
/// the runtime asked to skip) and there is therefore no per-eye camera to build them from.
fn eye_bases(view: &Matrix4) -> Option<[[f32; 16]; 2]> {
    let center = Mat4::from(center_transform()?);
    let params = [render_params(0)?, render_params(1)?];
    Some(params.map(|eye| eye_basis(view, &eye, center)))
}

/// One eye's reconstruction basis: the one `Setup` would compose for the eye's own camera, moved so
/// the position it yields is relative to the centred render camera.
///
/// `m_ProjectionF` carries the reverse-Z remap `SetupRenderCamera` applies, so the per-eye stand-in
/// for it is the reverse-Z off-axis matrix, not the standard-depth one. The basis reconstructs a
/// position relative to the camera it was built for, which here is the eye, while `Draw` stages the
/// decal's own position relative to the render camera, which the collapse keeps centred. Each
/// basis row's `w` therefore carries the eye's offset from the centre into its position terms, so
/// the shader's divide by `w` adds the offset itself.
fn eye_basis(view: &Matrix4, eye: &EyeRenderParams, center: Mat4) -> [f32; 16] {
    let mut basis = reconstruction_basis(
        &eye_view(view, eye.orientation_delta),
        &eye.projection_reverse_z,
    );
    let offset = eye.world_offset(center).to_array();
    for row in basis.as_chunks_mut::<4>().0 {
        for lane in 0..3 {
            row[lane] += offset[lane] * row[3];
        }
    }
    basis
}

/// `eye`'s camera-relative view from the centred render camera's: the collapse keeps the render camera
/// centred, and an eye is turned from it by `orientation_delta` (the display cant), so the eye's view
/// is the centred view followed by the inverse of that turn. The identity turn on parallel panels.
fn eye_view(view: &Matrix4, orientation_delta: glam::Quat) -> Matrix4 {
    Matrix4::from(Mat4::from_quat(orientation_delta.inverse()) * Mat4::from(*view))
}

/// The basis the block type's `Setup` composes: `UV_TO_NDC · inverse(view · projection)`, in the
/// engine's row-vector row-major storage.
///
/// The engine's `CMatrix4f` is row-vector row-major and glam is column-vector column-major, so the
/// `Matrix4` bridge yields transposes and the glam product runs in the reverse order: the engine's
/// `A · B` is glam's `Bᵀ · Aᵀ`, and `inverse(A)ᵀ` is `inverse(Aᵀ)`.
fn reconstruction_basis(view: &Matrix4, projection: &Matrix4) -> [f32; 16] {
    let clip_to_view = (Mat4::from(*projection) * Mat4::from(*view)).inverse();
    Matrix4::from(clip_to_view * Mat4::from_cols_array(&UV_TO_NDC)).data
}

/// The view matrix with its translation row replaced by `(0, 0, 0, 1)`, which is what `Setup` composes
/// with: the decal reconstructs a *camera-relative* position, so the view's translation is dropped.
fn rotation_only(view: &Matrix4) -> Matrix4 {
    let mut rows = view.data;
    rows[12..16].copy_from_slice(&[0.0, 0.0, 0.0, 1.0]);
    Matrix4 { data: rows }
}

/// The viewport-UV → NDC map `Setup` composes on the left: `Scaling(2, -2, 1)` with the translation
/// row `(-1, 1, 0, 1)`, so `(u, v)` in `[0, 1]` becomes `(2u - 1, 1 - 2v)`. Row-major, row-vector
/// convention (the translation is the last row).
#[rustfmt::skip]
const UV_TO_NDC: [f32; 16] = [
     2.0,  0.0, 0.0, 0.0,
     0.0, -2.0, 0.0, 0.0,
     0.0,  0.0, 1.0, 0.0,
    -1.0,  1.0, 0.0, 1.0,
];

#[cfg(test)]
mod tests {
    use jc3gi::camera::camera::Camera;
    use jc3vr_view::vr::projection::{Fov, OffAxisProjection};

    use super::*;

    fn asymmetric() -> Matrix4 {
        OffAxisProjection::new(
            Fov {
                left: -40.0_f32.to_radians(),
                right: 25.0_f32.to_radians(),
                up: 35.0_f32.to_radians(),
                down: -45.0_f32.to_radians(),
            },
            Camera::DEFAULT_NEAR_PLANE,
            Camera::DEFAULT_FAR_PLANE,
        )
        .reverse_z
    }

    /// A yawed, pitched, and translated view, to catch a basis that only happens to work at identity.
    fn view() -> Matrix4 {
        Matrix4::from(
            Mat4::from_rotation_y(0.7)
                * Mat4::from_rotation_x(-0.2)
                * Mat4::from_translation(glam::Vec3::new(120.0, -30.0, 4000.0)),
        )
    }

    /// A canted eye's view is the inverse of the eye's own camera rotation, the centred camera's
    /// followed by the cant, which is what the eye's render camera holds when it is drawn on its own.
    #[test]
    fn a_canted_eye_view_is_the_inverse_of_its_camera() {
        let centred = rotation_only(&view());
        let cant = glam::Quat::from_rotation_y(5.0_f32.to_radians());
        let eye_camera = Mat4::from(centred).inverse() * Mat4::from_quat(cant);
        let expected = eye_camera.inverse();
        let actual = Mat4::from(eye_view(&centred, cant));
        assert!(
            actual.abs_diff_eq(expected, 1e-5),
            "{actual:?} vs {expected:?}"
        );
        assert!(
            Mat4::from(eye_view(&centred, glam::Quat::IDENTITY))
                .abs_diff_eq(Mat4::from(centred), 1e-6)
        );
    }

    /// The basis must be the exact inverse of the pipeline that produced the pixel: project a
    /// camera-relative point, take the viewport UV and depth the rasterizer would hand the shader, run
    /// them back through the basis, and land on the point again. That round trip is the whole contract
    /// of the reconstruction, and it is what a transposed factor or a reversed product would break.
    #[test]
    fn the_basis_inverts_the_projection_the_shader_sees() {
        let projection = asymmetric();
        let rotation = rotation_only(&view());
        let basis = Matrix4 {
            data: reconstruction_basis(&rotation, &projection),
        };
        // Row-vector `p · view · projection`, done in glam's reverse order over the bridged transposes.
        let world_to_clip = Mat4::from(projection) * Mat4::from(rotation);
        let to_basis = Mat4::from(basis);

        for point in [
            glam::Vec3::new(3.0, 1.0, 40.0),
            glam::Vec3::new(-25.0, 12.0, 300.0),
            glam::Vec3::new(60.0, -8.0, 1500.0),
        ] {
            let clip = world_to_clip * point.extend(1.0);
            let ndc = clip / clip.w;
            // What the rasterizer hands the pixel shader: the viewport UV and the depth-buffer value.
            let uv = glam::Vec2::new(ndc.x * 0.5 + 0.5, 0.5 - ndc.y * 0.5);
            let reconstructed = to_basis * glam::Vec4::new(uv.x, uv.y, ndc.z, 1.0);
            let reconstructed = reconstructed.truncate() / reconstructed.w;
            assert!(
                (reconstructed - point).length() <= 1e-3 * point.length().max(1.0),
                "{point:?} reconstructed as {reconstructed:?}",
            );
        }
    }

    /// The two eyes must get *different* bases -- an off-axis pair whose shear is mirror-opposite
    /// cannot share one, and a bug that read the same eye twice would look exactly like the un-split
    /// pass while reporting that it had split.
    #[test]
    fn the_two_eyes_bases_differ_by_the_off_axis_shear() {
        let rotation = rotation_only(&view());
        let left = OffAxisProjection::new(
            Fov {
                left: -45.0_f32.to_radians(),
                right: 35.0_f32.to_radians(),
                up: 40.0_f32.to_radians(),
                down: -40.0_f32.to_radians(),
            },
            Camera::DEFAULT_NEAR_PLANE,
            Camera::DEFAULT_FAR_PLANE,
        )
        .reverse_z;
        let right = OffAxisProjection::new(
            Fov {
                left: -35.0_f32.to_radians(),
                right: 45.0_f32.to_radians(),
                up: 40.0_f32.to_radians(),
                down: -40.0_f32.to_radians(),
            },
            Camera::DEFAULT_NEAR_PLANE,
            Camera::DEFAULT_FAR_PLANE,
        )
        .reverse_z;

        let a = reconstruction_basis(&rotation, &left);
        let b = reconstruction_basis(&rotation, &right);
        assert!(
            a.iter().zip(b.iter()).any(|(x, y)| (x - y).abs() > 1e-4),
            "the two eyes' bases are identical: {a:?}",
        );
    }

    /// The staged offset and the `· 0.5` the rewritten instruction applies must together map a per-eye
    /// UV onto that eye's half of the double-wide depth texture, with the two halves disjoint and
    /// covering it exactly.
    #[test]
    fn the_eye_bias_maps_each_eye_onto_its_half() {
        for eye in 0..2 {
            let bias = eye_bias(eye)[0];
            for (u, expected) in [(0.0, 0.5 * eye as f32), (1.0, 0.5 * eye as f32 + 0.5)] {
                let biased = u * 0.5 + bias;
                assert!(
                    (biased - expected).abs() < 1e-6,
                    "eye {eye}: u {u} biased to {biased}, expected {expected}",
                );
            }
        }
    }

    /// A basis built for an eye must yield positions relative to the centred camera, since that is
    /// what the decal's own staged position is relative to: project a point through the eye's
    /// camera, sitting off the centre, and the basis hands back the point's offset from the centre.
    #[test]
    fn an_eye_basis_reconstructs_relative_to_the_centre() {
        let centred = rotation_only(&view());
        // The centred camera's world transform is the inverse of its view; the eye sits to its side.
        let center = Mat4::from(centred).inverse();
        let eye = EyeRenderParams {
            projection_standard: asymmetric(),
            projection_reverse_z: asymmetric(),
            local_offset: glam::Vec3::new(0.032, 0.0, 0.0),
            orientation_delta: glam::Quat::from_rotation_y(3.0_f32.to_radians()),
            jitter: None,
        };
        let offset = eye.world_offset(center);
        let basis = Mat4::from(Matrix4 {
            data: eye_basis(&centred, &eye, center),
        });
        let eye_view = Mat4::from(eye_view(&centred, eye.orientation_delta));
        let world_to_clip = Mat4::from(eye.projection_reverse_z) * eye_view;
        for from_center in [
            glam::Vec3::new(0.4, -0.2, 3.0),
            glam::Vec3::new(-6.0, 1.5, 40.0),
        ] {
            let from_center = Mat4::from(centred).inverse().transform_vector3(from_center);
            let clip = world_to_clip * (from_center - offset).extend(1.0);
            let ndc = clip / clip.w;
            let uv = glam::Vec2::new(ndc.x * 0.5 + 0.5, 0.5 - ndc.y * 0.5);
            let reconstructed = basis * glam::Vec4::new(uv.x, uv.y, ndc.z, 1.0);
            let reconstructed = reconstructed.truncate() / reconstructed.w;
            assert!(
                (reconstructed - from_center).length() <= 1e-3 * from_center.length().max(1.0),
                "{from_center:?} reconstructed as {reconstructed:?}",
            );
        }
    }

    /// The rows a decal drawn once reads must give each pixel what its eye's basis gives the
    /// pixel's viewport UV in that eye, and the target row must turn the pixel into the UV over the
    /// whole target.
    #[test]
    fn the_once_rows_read_a_pixel_as_its_eyes_viewport_uv() {
        let rotation = rotation_only(&view());
        let bases = [
            reconstruction_basis(&rotation, &asymmetric()),
            reconstruction_basis(
                &eye_view(&rotation, glam::Quat::from_rotation_y(0.05)),
                &asymmetric(),
            ),
        ];
        let (eye_width, height) = (3584.0, 3561.0);
        let rows = once_rows(&bases, eye_width, height);
        let through = |rows: &[[f32; 4]], x: f32, y: f32, depth: f32| -> [f32; 4] {
            std::array::from_fn(|lane| {
                x * rows[0][lane] + y * rows[1][lane] + depth * rows[2][lane] + rows[3][lane]
            })
        };
        for eye in 0..2 {
            let basis: Vec<[f32; 4]> = bases[eye].as_chunks::<4>().0.to_vec();
            let block: Vec<[f32; 4]> = rows[eye * 4..eye * 4 + 4]
                .iter()
                .map(|row| row.data)
                .collect();
            for (x, y) in [(0.5, 0.5), (1200.5, 3000.5), (3583.5, 17.5)] {
                let pixel = (x + eye as f32 * eye_width, y);
                let expected = through(&basis, x / eye_width, y / height, 0.25);
                let actual = through(&block, pixel.0, pixel.1, 0.25);
                for lane in 0..4 {
                    assert!(
                        (actual[lane] - expected[lane]).abs()
                            <= 2e-4 * expected[lane].abs().max(1.0),
                        "eye {eye} pixel {pixel:?}: {actual:?} vs {expected:?}",
                    );
                }
            }
        }
        let target = rows[SSDECAL_TARGET_ROW as usize].data;
        assert_eq!(target[2], eye_width);
        assert!((7167.5 * target[0] - 7167.5 / 7168.0).abs() < 1e-6);
        assert!((3560.5 * target[1] - 3560.5 / 3561.0).abs() < 1e-6);
    }

    /// An extra view's rows give a pixel of its corner what the view's basis gives the pixel's UV in
    /// the corner, in both blocks, and turn the pixel into the UV over the whole target.
    #[test]
    fn the_view_rows_read_a_pixel_as_the_corners_uv() {
        let basis = reconstruction_basis(&rotation_only(&view()), &asymmetric());
        let rows = view_rows(&basis, [1024, 512], [7168, 3561]);
        let (x, y, depth) = (700.5_f32, 100.5_f32, 0.25_f32);
        for block in 0..2 {
            let row = |index: usize| rows[block * SSDECAL_ROWS_PER_EYE as usize + index].data;
            for lane in 0..4 {
                let expected = x / 1024.0 * basis[lane]
                    + y / 512.0 * basis[4 + lane]
                    + depth * basis[8 + lane]
                    + basis[12 + lane];
                let actual =
                    x * row(0)[lane] + y * row(1)[lane] + depth * row(2)[lane] + row(3)[lane];
                assert!((actual - expected).abs() <= 2e-4 * expected.abs().max(1.0));
            }
        }
        let target = rows[SSDECAL_TARGET_ROW as usize].data;
        assert!((x * target[0] - x / 7168.0).abs() < 1e-6);
        assert!((y * target[1] - y / 3561.0).abs() < 1e-6);
        assert!(target[2] > 7168.0, "no pixel reads the second block");
    }

    /// The rotation-only view must keep the whole 3x3 basis and drop only the translation -- keeping it
    /// would reconstruct absolute world positions, which the decal box test is not expressed in.
    #[test]
    fn rotation_only_drops_the_translation_and_nothing_else() {
        let full = view();
        let stripped = rotation_only(&full);
        assert_eq!(stripped.data[..12], full.data[..12]);
        assert_eq!(stripped.data[12..], [0.0, 0.0, 0.0, 1.0]);
    }
}
