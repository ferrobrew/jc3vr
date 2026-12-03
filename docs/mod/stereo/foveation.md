# Static foveated rendering

The periphery of each eye, where the lenses and human vision resolve little, is shaded at a reduced rate. On Direct3D 11 the only cross-vendor way is Valve-style radial density masking through the stencil buffer (issue #29 surveys the alternatives). Before the scene passes a fullscreen pass writes a radial, dithered mask into a stencil bit of the main depth-stencil surface; the expensive passes run with a stencil test that rejects the masked pixels before their pixel shader; and a fill-in pass reconstructs the dropped pixels from their kept neighbours.

`foveation.enabled` (on) is the pause menu's `FOVEATED RENDERING`, and `foveation.debug_show_mask` paints the dropped pixels magenta from the debug UI. The rings are the view tuning's `foveation.inner_fraction`, `outer_fraction`, and `max_drop` ([tuning.md](../tuning.md)).

## The engine's depth-stencil path

Render blocks stage a packed depth-stencil state index on the context through setters such as [`SetStencilTestEnable`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/module/graphics_engine::draw##func-SetStencilTestEnable) that make no Direct3D call, and [`SetupRenderStates`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/module/graphics_engine::graphics_engine##func-SetupRenderStates), the flush at the top of every draw wrapper, looks the index ([`HContext_t::m_DepthStencilStateIndex`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/graphics_engine::graphics_engine::HContext_t##field-m_DepthStencilStateIndex), whose doc comment has the bit layout) up in a per-context cache, creates the state lazily, and issues the only `OMSetDepthStencilState`, rebinding when the index or reference changed. A detour on `SetupRenderStates` can therefore rewrite the staged index just before the flush, and the engine's cache keeps the extra state object.

The engine uses stencil itself on the main surface, staged per pass by [`RenderPass::PreDraw`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/graphics_engine::render_pass::RenderPass##func-PreDraw): the SMAA edge mask, skin and subsurface scattering, the outline blur, and the road and decal masks. No engine path found references the top bit, so it is the mask bit (`MASK_BIT`); the per-pass write masks have not been audited, so a collision is possible and would show as corruption in one effect. D3D11 has one stencil test per draw, so draws that already enable stencil render unmasked. The main depth and stencil are cleared early in the G-buffer range, so the mask is written after that clear.

## Implementation

- `crates/jc3vr-view/shaders/foveation_mask_ps.hlsl` writes the mask with interleaved-gradient noise decided per drop cell, and `foveation_fill_ps.hlsl` reconstructs. They share a constant buffer and must keep their noise and drop decision identical, so the fill reproduces the mask's choice.
- `crates/jc3vr-view/src/vr/foveation/` holds the two passes (`pipeline.rs`, on the immediate context under `Context::m_Mutex`), the state backup they restore the engine's state from (`d3d.rs`), the index rewrite (`apply_force_test`, `packed_stencil_test`), and the pass set (`FoveatedPasses`). The foveal centre is each eye's projection's principal point (`foveal_center_uv` in `crates/jc3vr-render/src/hooks/graphics_engine/render_pass.rs`), so off-axis eyes fovea about their optical centre.
- `crates/jc3vr-render/src/hooks/graphics_engine/render_pass.rs` holds the `SetupRenderStates` detour and the bracketing in `run_scene_range`: the mask before the first foveated pass (once, even when the scene range is split across calls), the forced test through each run of foveated passes, and the fill-in before `FoveatedPasses::fill_before` or at the start of the post effects.
- `crates/jc3vr-render/src/hooks/graphics_engine/depth_fill.rs` holds the second, depth-only draw of the passes that write depth ([below](#the-terrains-detail-passes)).
- The fill-in binds every pipeline stage it depends on, including an explicit opaque blend, since a stage left unbound inherits the last scene block's (an inherited additive blend doubles the frame's brightness); the state backup restores the engine's afterwards.

## Which passes skip the dropped pixels

A pass belongs in `FoveatedPasses` only if dropping its pixels leaves every kept pixel unchanged: it must not write anything a later pass reads at a neighbouring pixel before the fill-in, nor write depth the prepasses have not, since a dropped pixel keeps the depth it had when the test began and the SSAO, depth downsample, fog, water, and FSR read depth around it.

- Always: the models, the vegetation, and the creatures (`RP_MODELS_DYNAMIC` through `RP_CREATURES`).
- `single_pass.foveation_gbuffer`: the terrain's apply passes, the road junctions and layers, and the decals.
- `single_pass.foveation_lighting`: the deferred lights, the light billboards, the sky passes, and the fog gradient, each of which writes the lit colour from its own pixel's inputs. The fill-in then runs right after the fog gradient, under a stencil test passing only dropped pixels, so every later pass (the scene-colour copy, water, clouds, fog volumes, particles, and transparents) sees a reconstructed neighbourhood and shades dropped pixels normally. The occlusion queries between them stay out, since a dropped pixel would stop counting.

- `single_pass.foveation_terrain_detail`: the terrain's detail passes, with a second draw for their depth ([below](#the-terrains-detail-passes)).

Left out: the depth prepasses; the terrain's base-mesh passes, which write depth the prepasses do not; draws that write stencil without testing it; and the passes that read neighbours (SSAO, reflections, global illumination, subsurface skin, and depth downsample).

All four switches are on and sit in the single-pass switch table so the harness can compare them within one schedule, though they gate multipass too.

### The terrain's detail passes

`RP_TERRAINPATCH_DETAIL_MID` and `RP_TERRAINPATCH_DETAIL_LOW` write depth no prepass has written, and they are the most expensive G-buffer passes where rock fills the view (1.1 ms of GPU time in the tunnel at the headset's size). Their pixel shaders neither discard nor write depth, so each pass is drawn twice (`run_scene_range`): once under the forced test, shading the kept pixels, and once under the opposite test (`FORCE_STENCIL_COMPLEMENT`, passing only the tagged pixels) with no pixel shader bound, which writes depth and nothing else and runs no pixel work. Every pixel is covered by exactly one of the two draws, so the depth test runs as the engine staged it and the depth buffer comes out the same to the bit. The mask is written before the first of these passes, which is the first foveated pass.

The engine binds a block's pixel shader before the state flush, so the `SetupRenderStates` detour unbinds it after the flush while the second draw runs, and the shader the engine believes bound is put back when the run ends (`depth_fill.rs`).

### The ambient occlusion's normals

A dropped pixel keeps whatever the normal target held, and the SSAO reads normals. It computes the occlusion at a fraction of the render size ([performance.md](../performance/performance.md#the-measured-leads)), reading one normal per occlusion texel with the nearest sampler, and its blur carries each texel's result to the pixels around it. A texel whose normal was a dropped pixel's stale one therefore changed the kept pixels near it: with the detail passes foveated and nothing else done, the tunnel's rock came out visibly darker in the periphery, 760,000 kept pixels per eye moving by more than three codes.

So the mask never drops the cell holding a pixel the occlusion reads (`holds_occlusion_normal` in both shaders, from the occlusion target's size in `FoveationParams::occlusion_size`). At the shipped SSAO scale an occlusion texel is four pixels on a side and reads the pixel three quarters of the way across it and half way down, so one 2 by 2 cell in every four is always kept, and the others are dropped more often to keep the ramp's fraction; at the full drop the kept set is exactly that grid, a quarter of the cells where the tuning's `max_drop` alone would keep a fifth. Every normal the occlusion reads is then one a pass shaded, the occlusion buffer is the same at every kept pixel whatever the foveated passes skip, and this holds for the models and the other foveated passes as much as for the terrain. The grid applies only while an occlusion texel is larger than a drop cell: at `ssao.resolution = 1.0` a texel is one cell, and the occlusion of a dropped cell reaches its kept neighbours through the blur, as it did before the scale was lowered. It also assumes the SSAO's shipped sampling (`single_pass.ssao_per_eye` and `ssao_exact_sampling`), which fixes where in a texel the normal is read.

With the grid, switching the detail passes' foveation within one held schedule in the tunnel (`tools/rendering/experiments/foveation_tunnel.toml`) leaves the depth identical and the occlusion identical outside the dropped pixels, and moves about 6,500 final pixels per eye by more than three codes, 2,500 of them kept ones, in patches on the tunnel's ceiling. Those follow the screen-space reflections, which read the G-buffer at more than their own pixel; the same leak exists for every foveated G-buffer pass.

### Dropping whole quads

A pixel shader runs per 2x2 quad, so with a per-pixel drop few quads lose all four pixels and the test saves little. `single_pass.foveation_quads` decides the drop per quad-aligned 2x2 cell, so a dropped cell runs nothing, and the fill-in reconstructs it from the nearest pixel of each of the eight neighbouring kept cells, weighted by inverse squared distance. The far periphery is blockier, at edges especially, but the quad drop is what makes the stencil test save shading at all.

## Under single-pass stereo

The collapse renders both eyes into one double-wide target, so the mask and fill-in run once, and laid out for one eye they would put a single fovea on the seam. `single_pass.foveation_per_eye` hands both passes each eye's centre as a UV of its own half, an eye-sized half-diagonal, and the first column of eye 1's half; each pixel measures its radius, dither, and neighbourhood from its half's left edge, and a neighbour across the seam reads as zero, as past the edge of an eye-sized target.

## Unverified

- The forced test relies on `SetupRenderStates` rebinding because the rewritten index differs from the last one flushed; whether the mask-write's own state can leak into the first foveated draw, and whether the first draw after the range restores the normal state, is not confirmed.
- `packed_stencil_test` sets one set of stencil operations; if the back face stays at `ALWAYS`, back-facing peripheral geometry still shades.
- The occlusion target's size is computed from the SSAO's scale as the engine's resize is understood to compute it (the display size times the scale, truncated, then halved); the occlusion target's own size is not read back. A different rounding moves the kept grid by a pixel on a target whose height is not a multiple of the texel.
- The regular kept grid in the far periphery, in place of the dither alone, has not been judged through the lenses.
- The ring radii, the drop, the fill neighbourhood, and the sharper periphery the late fill-in gives the water, clouds, and transparents have not been judged through the lenses.
