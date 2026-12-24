//! Profiler-only detours (issue #34), compiled under the `profiler` feature.
//!
//! These hooks exist purely to instrument the game; they add no behaviour of their own beyond
//! opening puffin CPU scopes and GPU timestamp brackets, plus the capture probes' block-type
//! notifications. The frame phases and render seams that the mod hooks for other reasons are
//! instrumented inline in those hooks (also under the feature), as are the sim tick and its phases
//! (`jc3vr_gameplay::hooks::sim`, which the frame breakdown times in every build); this module covers
//! the seams that are otherwise untouched:
//!
//! - `RenderEngine::DrawGBuffer` and `RenderEngine::Draw` — the two scene seams between `PreDraw`
//!   and `DrawPosteffects`, bracketed on the GPU timeline and timed on the CPU.
//! - `CRenderPass::ChangeRenderBlockType` — counts the outgoing type run's blocks while scope
//!   collection is on, and, when the per-draw scopes are also enabled, opens a per-render-block-type CPU scope named by the
//!   type, closed by the next switch or by the pass draw's tail (see `render_pass::do_draw`).
//!
//! The engine's own scope-marker calls (`Graphics::BeginScopeMarker` / `EndScopeMarker`, §1.5 of
//! `docs/engine/performance/profiling.md`) are *not* detoured: they are three-byte `ret` stubs, too small to
//! hook without risking the shared trampoline, and a failed detour would abort the whole hook
//! library. The per-render-block-type names they would have carried are recovered from
//! `ChangeRenderBlockType` above instead.

use detours_macro::detour;
use jc3gi::graphics_engine::{
    graphics_engine::{HContext_t, HTexture_t, RenderContext},
    render_engine::{RenderBlockTypeBase, RenderEngine},
    render_pass::RenderPass,
};
use jc3vr_core::profiler::{self, type_scope};
use jc3vr_view::stereo::extra_view;
use re_utilities::hook_library::HookLibrary;

use crate::{
    probes::armed_for_benchmark,
    profiler::gpu::{self, GpuSeam},
};

pub fn hook_library() -> HookLibrary {
    HookLibrary::new()
        .with_static_binder(&DRAW_GBUFFER_BINDER)
        .with_static_binder(&RENDER_ENGINE_DRAW_BINDER)
        .with_static_binder(&CHANGE_RENDER_BLOCK_TYPE_BINDER)
}

// RenderEngine::DrawGBuffer -- the GBuffer fill (depth/velocity prefix, models, decals). The first
// scene seam after PreDraw; bracketed on the GPU timeline, but for an extra view's walk, whose own seam
// holds all of it.
#[detour(address = jc3gi::graphics_engine::render_engine::RenderEngine::DrawGBuffer_ADDRESS)]
fn draw_gbuffer(this: *mut RenderEngine, ctx: *mut HContext_t, a3: i64, a4: *mut HTexture_t) {
    puffin::profile_scope!("DrawGBuffer");
    // SAFETY: `ctx` is the live immediate context for this dispatch.
    let _gpu = (!extra_view::drawing()).then(|| unsafe { gpu::seam(ctx, GpuSeam::GBuffer) });
    DRAW_GBUFFER.get().unwrap().call(this, ctx, a3, a4);
}

// RenderEngine::Draw -- lighting, reflections, opaque, environment, water, transparency. The second
// scene seam; bracketed on the GPU timeline as the first is.
#[detour(address = jc3gi::graphics_engine::render_engine::RenderEngine::Draw_ADDRESS)]
fn render_engine_draw(this: *mut RenderEngine, ctx: *mut HContext_t) -> u64 {
    puffin::profile_scope!("Draw (scene)");
    // SAFETY: `ctx` is the live immediate context for this dispatch.
    let _gpu = (!extra_view::drawing()).then(|| unsafe { gpu::seam(ctx, GpuSeam::Scene) });
    RENDER_ENGINE_DRAW.get().unwrap().call(this, ctx)
}

// CRenderPass::ChangeRenderBlockType -- switches the active render-block type between type runs in
// a pass draw. Mirror it into a per-thread type scope: closing `prev`'s scope and opening `next`'s,
// named by the type. The final run's scope is closed by `render_pass::do_draw` at the pass tail.
#[detour(address = jc3gi::graphics_engine::render_pass::RenderPass::ChangeRenderBlockType_ADDRESS)]
fn change_render_block_type(
    this: *mut RenderPass,
    ctx: *mut RenderContext,
    prev: *mut RenderBlockTypeBase,
    next: *mut RenderBlockTypeBase,
    inout_count: *mut u32,
) {
    if profiler::are_scopes_on() {
        // Count the outgoing run's blocks against its type. `inout_count` is the pass's running
        // drawn-block counter, which the original is about to zero for the new run, so its value
        // here belongs to `prev`.
        // SAFETY: `prev`, when non-null, is a live render-block type with a valid vtable and a
        // static type-name string; `inout_count` is the engine's live counter for this pass draw.
        unsafe {
            if let (Some(ty), Some(&count)) = (prev.as_ref(), inout_count.as_ref())
                && let Some(name) = ty.get_type_name_str()
            {
                profiler::blocks::record(name, count);
            }
        }
        if profiler::per_draw_scopes() {
            // End the previous run's scope *before* the next one begins: puffin streams are
            // strictly LIFO per thread, so begin-before-end here would nest the runs into each
            // other and garble the pass's whole subtree.
            type_scope::clear();
            // SAFETY: `next`, when non-null, is a live render-block type with a valid vtable; its
            // type name is a static string in the module image.
            let scope = unsafe {
                next.as_ref()
                    .and_then(|ty| ty.get_type_name_str())
                    .and_then(profiler::scope_for_name)
            };
            type_scope::replace(scope);
        }
    }
    if let Some(probes) = armed_for_benchmark() {
        probes.block_type_switch(None);
    }
    CHANGE_RENDER_BLOCK_TYPE
        .get()
        .unwrap()
        .call(this, ctx, prev, next, inout_count);
    if let Some(probes) = armed_for_benchmark() {
        probes.block_type_switch(Some(next));
    }
}
