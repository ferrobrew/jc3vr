# FSR anti-aliasing

The game's own anti-aliasing is SMAA, with an optional T2X temporal variant. In stereo the mod runs SMAA 1x, never T2X, whose shared history would ghost across the two eye dispatches (`anti_aliasing_apply`). AMD's FidelityFX Super Resolution 2 (FSR) can replace it: a temporal reconstruction pass, run at 1:1 as anti-aliasing. The mod's own lighter resolve, which runs at the same hook from the same inputs, is in [taa.md](taa.md). The engine side (the post-effects chain, the buffers, and the stereo double dispatch) is in [rendering.md](../../engine/rendering/rendering.md).

## Why FSR, and which version

DLSS is NVIDIA-only and its license excludes this use. FSR 4 is an ML model gated to AMD hardware. XeSS's D3D11 backend is a shim into a driver component that only Intel's Windows driver has, and its cross-vendor path needs D3D12 and Shader Model 6.4; reaching it would take a D3D11on12 bridge (OptiScaler reports a 10 to 15% penalty), a second device and submission timeline, and a proprietary binary that may not be modified. XeSS's one advantage here is that its dispatch takes sub-rectangle offsets, so it could resolve the two halves of the single-pass target in place where FSR 2 copies them out ([under single-pass](#under-single-pass-stereo)). The question is worth reopening only if Intel Arc becomes a first-class target or those copies become the binding cost.

FSR is MIT-licensed, runs on every vendor, and has a Direct3D 11 path. The mod ships FSR 2.2.1 through the MIT community DX11 port (`optiscaler/FidelityFX-FSR2-DX11`), vendored and wrapped by the `fsr-sys` crate. FSR 3.1 is the newest version that is still plain compute, and the candidate for an upgrade, but its DX11 backend is less mature, and the 2.2.1 port builds, unpacks its shader permutations, and dispatches reliably under Proton.

## The inputs

Every input FSR needs exists on the `GraphicsEngine` singleton and is valid at the start of the post-effects block:

- Colour: the post-tonemap image in the chain's current slot (see the next section).
- Depth: `m_MainDepthTexture` (`MainDepthBuffer`, D32FS8, reverse-Z). FSR is told the depth is inverted and infinite.
- Motion vectors: `m_VelocityBufferTexture` (`motion_blur_velocity_buffer`), the per-object screen-space velocity the velocity pass writes, which needs a decode pass ([motion vectors](#motion-vectors)).

The one input the mod builds itself is a per-eye previous-frame view-projection, because the engine snapshots a single previous view-projection in the simulation path (`Camera::UpdateRender`), not per dispatch. The `SetupRenderCamera` hook snapshots each eye's view-projections into `jc3vr_view::stereo::VpHistory`.

The context is created with FSR's auto-exposure and without motion-vector jitter cancellation, display-resolution motion vectors, or high dynamic range. No transparency mask is passed and FSR's automatic reactive mask is off: particles, the water, and other alpha-blended surfaces rely on FSR's own shading-change detection. A reactive mask is passed only while the near-eye stipple is on, over what is near enough to be stippled ([near-stipple.md](near-stipple.md#anti-aliasing)). FSR takes a single vertical field of view to linearize depth, read from each eye's projection; a headset's asymmetric frustum makes that an approximation, and depth-reconstruction artifacts at the frustum edges under strongly canted projections would point at it.

## Where it dispatches

FSR dispatches post-tonemap, at the engine's anti-aliasing hook, as a drop-in for SMAA. The `anti_aliasing_apply` detour feeds FSR the LDR image SMAA would read, in the post-effects manager's slot ring (through its texture arrays at [`PostEffectsManager::SRGB_RESULT_TEXTURE_SLOT_BASE`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/graphics_engine::post_effects::PostEffectsManager::SRGB_RESULT_TEXTURE_SLOT_BASE) and [`PostEffectsManager::RESULT_TEXTURE_SLOT_BASE`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/graphics_engine::post_effects::PostEffectsManager::RESULT_TEXTURE_SLOT_BASE)), resolves into the mod's own output texture, and copies it into the texture of the chain's target ([`PostEffectsManager::m_TargetRenderSetup`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/graphics_engine::post_effects::PostEffectsManager##field-m_TargetRenderSetup)), which the effects after the anti-aliasing draw onto. The image is already exposed, so no exposure input is needed; the cost is that FSR cannot recover highlight detail the tonemapper compressed. FSR's canonical position before the tonemap is driven by upscaling, which must run before the resolution-dependent effects; at 1:1 only the highlight argument remains. The sun halo and the fade render on top un-anti-aliased, which does not matter for full-screen overlays. While FSR or the mod's TAA runs, the detour drops [`AntiAliasingEffect::m_Mode`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/graphics_engine::post_effects::AntiAliasingEffect##field-m_Mode) to [`AAMode::AA_NONE`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/graphics_engine::post_effects::AAMode##variant-AA_NONE), the passthrough branch of `Apply`. That branch binds the target and the state the sun halo and the fade inherit, then blits the slot into the target; with the resolve's result already there, the mod drops the blit's one draw (`take_redundant_passthrough_draw`). A target that could not take a copy of the slot (another size, another format family, or multisampled) gets the result copied back into the slot and the blit as the engine issues it.

The render size is always the display size. FSR's anti-aliasing and upscaling modes differ only in `renderSize < displaySize`, so the integration carries both sizes. Upscaling would also need the render size decoupled from the OpenXR swapchain size (both come from `vr::eye_resolution`) and a display-size resolve target, which cannot go back into the render-size slot ring.

`crates/jc3vr-render/src/fsr/mod.rs` holds one `fsr_sys::Context` and one output texture per eye, recreated whenever the render resolution changes, behind `FSR_STATE` on the render thread.

## Choosing the resolve

`fsr.antialiasing` picks the resolve at the engine's anti-aliasing stage: `None` (the default: the engine's anti-aliasing dropped to its passthrough, nothing in its place, and no jitter), `Engine` (the game's SMAA 1x in stereo, with no jitter), `Taa` ([taa.md](taa.md)), or `Fsr`. The player picks it on the pause menu's `VR: DISPLAY` page as `ANTI-ALIASING` (`NONE`, `SMAA`, `TAA`, `FSR`), where FSR's sharpening rows show while FSR is chosen ([pause-menu.md](../pause-menu.md)). The debug UI's stereo section keeps the switches for the stereo correction, the hybrid decode, and the jitter; TAA's weights are data ([taa.md](taa.md)).

The default is none because, at equal GPU cost, the pixels the resolve would take buy a higher render scale, and more pixels with no anti-aliasing beat FSR in motion almost everywhere measured ([anti-aliasing against resolution](#anti-aliasing-against-resolution)); foliage at rest is the exception, where a temporal resolve keeps sub-pixel detail, so the menu offers all four.

A settings file from an older build is migrated on load by the payload's `config::format`: the older `fsr.enabled` switch becomes `Engine` when off and `Fsr` when on, and the older `post_fx.skip_anti_aliasing` switch, which dropped the engine's anti-aliasing while the engine's ran, turns a saved `Engine` into `None`. A file that never saved a choice takes the default.

## Motion vectors

FSR reprojects the last frame's history through the current frame's motion vectors, so a wrong motion-vector path is the dominant source of ghosting and smearing, and head motion leans on it hardest.

### The engine's encoding

The velocity buffer (an 8-bit four-channel target) does not store raw motion vectors. The velocity-write pixel shader (`rendervelocitybuffer`) stores

```
stored.xy = clamp((curUV - prevUV) * 8, -1, 1) * 0.5 + 0.5
```

with `curUV` and `prevUV` in UV space, Y down: bias-encoded with 0.5 as zero motion and clamped to plus or minus 0.125 UV per frame. The disassembly is in [shaders.md](../../engine/rendering/shaders.md#the-velocity-passs-motion-vectors). FSR's `motionVectorScale` is a pure multiply and cannot subtract the bias, so the mod decodes it:

```
motion_uv = (stored.xy - 0.5) * 0.25     // = curUV - prevUV
```

Zero motion falls between two codes (one code is 3.5 pixels at the headset's width), so the decode reads the clear value as no motion and a drawn pixel within one code of the camera's motion as the camera's alone. The mod decodes the engine's buffer rather than computing its own because FSR needs object motion, which needs each object's previous world matrix, and the velocity pass is the engine's one materialization of it.

A compute shader (`crates/jc3vr-render/shaders/velocity_decode.hlsl`, driven by `fsr/velocity_decode.rs`) writes an `R16G16_FLOAT` buffer that FSR reads with `motionVectorScale = (renderWidth, renderHeight)`. FSR 2 wants the previous position less the current one, so the decode negates both axes (`MV_SIGN` in `fsr/mod.rs`).

### The stereo correction

The engine's velocity pass computes `curUV` with the per-eye view-projection but `prevUV` with the single previous view-projection of the centre camera, so in stereo every static pixel carries a spurious motion equal to the eye's parallax from the centre, opposite in each eye. FSR would mis-reproject each eye's history by that amount, which shows as per-eye shimmer on static edges.

The decode corrects it (`fsr.stereo_mv_correction`, on). The CPU forms the clip-to-previous-clip matrices in `f64` (`prevVP * inv(curVP)`; the world-scale translations cancel only at double precision), and the shader reconstructs each pixel from depth, reprojects it with both, and adds `prevUV_center - prevUV_eye`, so object motion survives and only the camera term is swapped. The "centre" matrix is the one the velocity pass actually encoded against: the render camera's `m_PreviousViewProjectionF` for an eye rendered whole, and that matrix taken through the single-pass velocity rewrite's map for a half of the single-pass target (`encoded_previous_view_projection`).

### The hybrid decode

The velocity pass draws only what is enqueued on it, in practice the vegetation and a few hardware-instanced models, so every other pixel decodes to zero motion and FSR would reproject the static world as if the camera had not moved. The hybrid decode (`fsr.hybrid_velocity`, on) gives an undrawn pixel, and a drawn one whose motion saturated at the clamp, the camera's motion: reconstructed from depth and reprojected through the eye's own clip-to-previous-clip matrix, unclamped and at full precision. A pixel beyond about a hundred metres can hold the clear value although drawn, which is harmless because its motion is the camera's. The same matrices serve multipass and single-pass, canted and asymmetric eyes included, and the sky's infinite depth reprojects by the rotation alone. This removes the 8-bit format's and the clamp's limits for camera motion; object motion keeps them.

With no history (the first frame, a rebuilt context) the decode sends no motion and FSR resets. A camera cut, the view centre landing more than the render tuning's `camera_cut.ndc` away in the previous frame (`camera_cut` in `fsr/mod.rs`), resets that eye's history too. Near geometry the velocity pass does not draw that moves with the head (the player's body and weapon) gets the camera's motion instead of its own, which FSR's disocclusion handling has to catch.

### Under single-pass stereo

The single-pass collapse renders both eyes side by side into one double-wide target and runs the post chain once. `single_pass.fsr_per_eye` (on) resolves each half through its own eye's context: the decode reads the eye's window of the velocity and depth buffers and copies that depth into an eye-sized R32F texture (a depth-stencil resource cannot be copied by region), the eye's half of the colour is copied into an eye-sized input, and the result is copied into the eye's half of the chain's target. Each eye keeps its own history with nothing reaching across the seam. The correction is taken from each eye's own matrices, since the collapse keeps the render camera centred on double-wide matrices. "The shipped settings under single-pass" in [single-pass-collapse-defects.md](../stereo/single-pass-collapse-defects.md) covers the collapse's side.

## Sub-pixel jitter

At the display size FSR gains on a single-sample render only when every frame samples the scene at a different sub-pixel position; without that it is a temporal filter. The mod jitters each eye's projection every VR frame and tells FSR the offset (`fsr.jitter`, on).

The engine's own jitter ([`RenderEngine::ApplyJitterTransform`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/graphics_engine::render_engine::RenderEngine##func-ApplyJitterTransform), from [`Camera::SetupRenderCamera`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/camera::camera::Camera##func-SetupRenderCamera)) translates both the projection and the previous projection by two alternating samples, only for the scene render camera and only at the SMAA T2X mode, which stereo never runs. The mod keeps it off and drives its own.

The mod drives FSR's Halton(2, 3) sequence (`ffxFsr2GetJitterOffset`), eight phases at 1:1. One offset per VR frame is chosen on the game thread when the frame's per-eye render parameters are published (`jc3vr_view::fsr::jitter::frame_offset`) and carried with them (`EyeRenderParams::jitter`), so every pass of the frame and the FSR dispatch read the same offset, each eye in its own pixels. An offset `(x, y)` in pixels moves the content by that much: `T(2x / width, -2y / height)` pre-multiplied onto the projection, with the width the eye's in both modes, scaled by the size FSR last resolved at (`jitter::publish_eye_size`).

The jitter is folded into the per-eye projections at their source, so it reaches every pass that rasterizes or reconstructs an eye image: in multipass each eye's render camera and every constant built from it, and in single-pass the `cb13` rows, the eye globals, the per-eye pixel buffers, the reconstruction inverses, and the velocity rewrite's map, where it cancels. What must not see it keeps the projection as it was before the jitter, bit for bit (`EyeRenderParams::unjittered_projection_reverse_z` and its siblings): the visibility cull, the terrain cull matrix, and the cascade fit; what draws after FSR has resolved the eye (the HUD panel and its markers, the controller overlay, and the scope lens), which hold still while the scene jitters under them, though their depth-tested edges can move by half a pixel; the foveation's mask centre; and the motion vectors.

FSR wants motion without jitter, and the mod does not set `FFX_FSR2_ENABLE_MOTION_VECTORS_JITTER_CANCELLATION`. The hybrid decode reconstructs through the jittered current matrix and reprojects into the previous frame with this frame's offset applied to the previous view-projection, `M = T(j) P C^-1 T(-j)`, the engine's own construction (`jitter::jitter_free_reprojection`). The engine-written velocity carries a fraction of a code of offset, which the stereo correction takes back out exactly (`jitter::reprojection_from_jittered`). The view-projection history holds every matrix without the jitter, with the offset beside it (`VpHistory::cur_jitter`): a jitter folded into an `f32` world-space matrix thousands of metres from the origin rounds differently every frame, which would hand FSR several pixels of motion with the camera still.

There is no jitter unless `fsr.antialiasing` is temporal (`AntiAliasing::temporal`) and `fsr.jitter` is on, and none outside a VR frame. In the capture harness the sequence restarts at every FSR history reset (`fsr::request_history_reset`) and as a motion begins ([fast-comparison.md](../testing/fast-comparison.md)), so every mode compares at the same offset.

## Sharpening

FSR's RCAS sharpening is off by default (`fsr.sharpen`, with its strength `fsr.sharpness` at 0.2 beside it). With the jitter, FSR's resolve is already sharper than SMAA against a supersampled reference, and every step of sharpening moves the image further from it, adds spurious gradient, and makes a still image change more from frame to frame. The switch and the strength are on the pause menu's display page, shown while FSR is the anti-aliasing.

## What the harness measures

The capture harness checks the integration offline ([fast-comparison.md](../testing/fast-comparison.md); the scenes are in `tools/rendering/suites/fsr.toml`). `python3 -m tools.rendering fsr-motion` reprojects each pixel from the depth FSR read through the recorded matrices and compares it with the decoded vector: the camera motion FSR is handed is right to within 0.01 pixels on average (0.12 at most) in both modes, rotating, translating, and under the canted `index` rig, and exactly zero with the camera still. `fsr-jitter` confirms that the image FSR is handed moves by the told offset with the told sign. `fsr-quality` scores each method against the left eye rendered alone at twice the pixels with no anti-aliasing.

The standing results, at the headset's size:

- With the jitter, FSR is the closest to that reference in nearly every scene, sharper at the edges than SMAA, and the only method that draws a power line as a continuous line and a dithered tree crown as foliage. The jitter is the whole difference at rest and costs nothing measurable.
- FSR costs 1.9 to 2.1 ms of GPU time a frame at the headset's size, and more as the render size grows. What the same time buys spent on pixels instead is in [anti-aliasing against resolution](#anti-aliasing-against-resolution).
- Its price is temporal: at a still camera, 2 to 5% of an eye's pixels change by a fraction of a code from frame to frame, against almost none with SMAA.
- FSR's history takes about 64 frames to settle after a reset, so a still-camera comparison with FSR on needs about 120 warm-up frames.
- A single motion snapshot lands on one of the eight jitter offsets, and FSR's score in motion swings by 1.5 dB with the offset's vertical sign, for reasons not established. Motion scores are averaged over all eight phases (`fast --motion-phase` with `--next-frame-repeat`).
- Under multipass and the isolated eyes, the pixels the velocity pass draws (the grass above all) reach FSR with 3 to 13 pixels of false motion, a per-eye parallax the encoded previous view-projection does not account for, and the jitter turns it into flicker on that geometry. Single-pass decodes them exactly. The harness's held camera may be the cause; it needs the headset, or the multipass encoding understood.

## Anti-aliasing against resolution

A larger render size is anti-aliasing of its own: the compositor's resample onto the panel averages the extra pixels. If rendering more pixels with a cheaper resolve, or none, costs no more GPU time than FSR at the headset's size and looks better, it is strictly the better choice. `tools/rendering/suites/aa_resolution.toml` measures the trade: each scene renders FSR, TAA, SMAA, and no anti-aliasing at render scales of 1.0, 1.1, 1.2, 1.3, and 1.5 on each side (the widths rounded up to 64 pixels, as every render size is), in single-pass, in one schedule with a reference of the left eye alone at twice the size on each side with no anti-aliasing. The benchmark measured each method's cost at the same scales in the same scenes, with the no-aa variant for none ([performance.md](../performance/performance.md#anti-aliasing-and-render-size)).

`fsr-quality` resamples every candidate to the eye's size as a compositor samples it, bilinearly with no mipmaps, and the reference by area. A lens warp never lands the eye's pixel centres on the panel's, so the scores here are taken with the panel's grid a quarter of a pixel off the eye's (`--display-offset 0.25`), which resamples a candidate at the eye's size too and blurs it by the average of a bilinear tap at a random offset; with the grids aligned, the candidate at 1.0 escapes the resample every larger one gets and outscores 1.1 for edge sharpness. The five still scenes are the capital, the town, the meadow (grass and tree crowns), the shore, and the dim airbase hangar, whose low contrast puts every score near 45 dB; the town and the meadow also pan slowly (a degree of yaw each way) and the town swings fast (30 degrees of yaw, 8 of pitch, and 6 metres along its heading every 64 frames), each with the repeat on the next frame and averaged over four of the jitter's offsets, so the flicker is the frame-to-frame instability in motion. The metrics are those of [what the harness measures](#what-the-harness-measures): PSNR against the reference, and the flicker, the mean change of the image's error from one frame to the next.

At FSR's own GPU time at the headset's size, each method's scale and its scores, PSNR in decibels and the flicker in brackets:

| Scene | FSR at 1.0 | TAA | SMAA | None |
|---|---|---|---|---|
| capital | 8.18 ms: 34.95 (0.41) | 1.13: 35.96 (0.19) | 1.13: 35.14 (0.06) | 1.19: 35.53 (0.06) |
| town | 6.93 ms: 34.74 (0.29) | 1.15: 35.94 (0.12) | 1.17: 35.52 (0.01) | 1.23: 36.00 (0.01) |
| meadow | 7.59 ms: 34.05 (0.47) | 1.14: 35.32 (0.23) | 1.16: 33.04 (0.01) | 1.22: 32.86 (0.01) |
| shore | 7.72 ms: 35.47 (0.44) | 1.14: 36.32 (0.20) | 1.17: 35.11 (0.04) | 1.21: 35.17 (0.04) |
| airbase | 7.91 ms: 45.54 (0.13) | 1.13: 46.27 (0.05) | 1.17: 46.37 (0.00) | 1.19: 46.34 (0.00) |
| town, slow pan | 6.93 ms: 33.96 (2.23) | 1.15: 35.14 (1.93) | 1.17: 35.46 (1.63) | 1.23: 35.93 (1.49) |
| meadow, slow pan | 7.59 ms: 32.91 (3.84) | 1.14: 34.21 (3.38) | 1.16: 33.08 (3.45) | 1.22: 32.89 (3.47) |
| town, fast swing | 7.30 ms: 32.91 (3.84) | 1.19: 33.79 (3.52) | 1.23: 35.40 (2.70) | 1.28: 35.89 (2.48) |

The scores at every scale:

| Scene | Method | 1.0 | 1.1 | 1.2 | 1.3 | 1.5 |
|---|---|---|---|---|---|---|
| capital | FSR | 34.95 | 35.89 | 36.79 | 37.53 | 38.48 |
| capital | TAA | 34.43 | 35.60 | 36.71 | 37.72 | 39.60 |
| capital | SMAA | 33.99 | 34.88 | 35.69 | 36.38 | 37.35 |
| capital | none | 34.09 | 34.86 | 35.57 | 36.15 | 36.95 |
| town | FSR | 34.74 | 35.40 | 36.45 | 37.52 | 38.43 |
| town | TAA | 34.54 | 35.39 | 36.56 | 37.81 | 39.51 |
| town | SMAA | 34.09 | 34.79 | 35.77 | 36.72 | 37.73 |
| town | none | 34.16 | 34.77 | 35.71 | 36.60 | 37.32 |
| meadow | FSR | 34.05 | 34.76 | 35.37 | 35.83 | 36.13 |
| meadow | TAA | 33.91 | 34.93 | 35.81 | 36.56 | 37.53 |
| meadow | SMAA | 32.22 | 32.76 | 33.27 | 33.64 | 34.10 |
| meadow | none | 32.20 | 32.44 | 32.82 | 33.04 | 33.26 |
| shore | FSR | 35.47 | 36.29 | 37.06 | 37.61 | 38.31 |
| shore | TAA | 34.71 | 35.94 | 36.92 | 37.96 | 39.34 |
| shore | SMAA | 33.80 | 34.60 | 35.33 | 35.90 | 36.85 |
| shore | none | 34.09 | 34.60 | 35.15 | 35.51 | 36.16 |
| airbase | FSR | 45.54 | 46.28 | 46.96 | 47.47 | 47.96 |
| airbase | TAA | 45.10 | 46.05 | 46.91 | 47.66 | 48.84 |
| airbase | SMAA | 45.21 | 45.96 | 46.57 | 47.06 | 47.56 |
| airbase | none | 45.09 | 45.78 | 46.42 | 46.87 | 47.40 |
| town, slow pan | FSR | 33.96 (2.23) | 34.78 (2.07) | 35.84 (1.92) | 36.94 (1.79) | 38.49 (1.60) |
| town, slow pan | TAA | 33.75 (2.17) | 34.62 (2.00) | 35.73 (1.85) | 36.89 (1.71) | 38.75 (1.48) |
| town, slow pan | SMAA | 34.06 (1.84) | 34.75 (1.72) | 35.69 (1.60) | 36.63 (1.50) | 37.66 (1.38) |
| town, slow pan | none | 34.13 (1.73) | 34.74 (1.63) | 35.64 (1.52) | 36.52 (1.43) | 37.26 (1.35) |
| meadow, slow pan | FSR | 32.91 (3.84) | 33.87 (3.48) | 34.73 (3.15) | 35.42 (2.93) | 36.59 (2.53) |
| meadow, slow pan | TAA | 32.77 (3.92) | 33.81 (3.53) | 34.71 (3.19) | 35.48 (2.95) | 36.84 (2.52) |
| meadow, slow pan | SMAA | 32.27 (3.77) | 32.80 (3.56) | 33.30 (3.36) | 33.65 (3.23) | 34.09 (3.10) |
| meadow, slow pan | none | 32.23 (3.73) | 32.48 (3.63) | 32.85 (3.48) | 33.05 (3.41) | 33.26 (3.35) |
| town, fast swing | FSR | 32.91 (3.84) | 33.66 (3.46) | 34.71 (3.08) | 35.78 (2.74) | 36.96 (2.34) |
| town, fast swing | TAA | 32.10 (4.33) | 32.88 (3.90) | 33.85 (3.49) | 34.85 (3.13) | 36.28 (2.60) |
| town, fast swing | SMAA | 33.25 (3.52) | 34.03 (3.14) | 35.08 (2.79) | 36.14 (2.49) | 36.96 (2.20) |
| town, fast swing | none | 33.38 (3.37) | 34.09 (3.04) | 35.08 (2.71) | 36.04 (2.44) | 36.56 (2.23) |

What the numbers say:

- FSR at the headset's size is never the best use of its own cost. TAA at 1.13 to 1.19 on each side scores 0.7 to 1.3 dB above it in every scene, still and moving, with half its frame-to-frame change at rest and less flicker in motion. At equal size TAA is level with FSR or below it (0.8 dB below on the fast swing, as [taa.md](taa.md#against-fsr) found), so the gain is the pixels FSR's passes cost: FSR takes 1.3 to 1.8 ms more than TAA at 1.0 (less at the capital, where the draw task limits the smaller sizes), and the gap grows with the size.
- More pixels with no anti-aliasing beat FSR where the edges are hard: in the town and at the capital, still and in motion, none at 1.19 to 1.28 scores 0.6 to 3 dB above FSR at 1.0 with a third less flicker on the pans and the swing. On the town's motions it also beats TAA at equal cost. SMAA, at its slightly smaller equal-cost scale, scores 0.4 to 0.5 dB below none.
- They do not beat it in foliage. In the meadow none at 1.22 is 1.2 dB below FSR at rest and level with it on the pan; from 1.0 to 1.5 none gains 1.1 dB and SMAA 1.9, where FSR gains 2.1 and TAA 3.6, because a grass blade thinner than a pixel stays one at 1.5 and only accumulating jittered frames resolves it. The shore sits between, none 0.3 dB below FSR at rest.
- Against TAA's own cost at 1.0, which SMAA reaches at about 1.02 and none at about 1.06, none matches TAA at rest in the town and beats it on every town motion (0.8 dB on the pan, 1.8 on the swing), and loses to it in the meadow (1.6 dB at rest, 0.4 on the pan).
- The still edges and the motion agree within each scene, and the scene's content decides: hard edges favour the pixels, sub-pixel foliage the temporal resolve. Where the still edges tie none and TAA (the town at rest), the motion separates them, for none. At rest every method without a temporal resolve has almost no frame-to-frame change, and the temporal ones change by a fraction of a code where their jitter lands; on the pans and the swing every method flickers by one to two orders of magnitude more, the temporal resolves most, and there the pixels lower every method's flicker: by a quarter to two fifths from 1.0 to 1.5 in the town, and in the meadow by a third for the temporal resolves but only a tenth to a fifth for SMAA and none. Block-averaging the change over 4 and 8 pixels, which removes what a soft image loses by being soft, ranks the methods the same way on the town's pan, so the temporal resolves' higher flicker there is instability, not blur.

So FSR at the headset's size, the default when this was measured, is dominated on this machine: TAA at about 1.14 on each side costs FSR's time and beats it in every scene measured, and none at about 1.2 beats both in hard-edged scenes in motion while losing in foliage. The default is now none ([choosing the resolve](#choosing-the-resolve)); the render scale stays the player's (`vr.resolution_scale`), a weaker GPU moves every crossover, and the comparison that decides between TAA with more pixels and none with more still is a headset's. What the harness cannot show: the compositor's own filter and lens warp (SteamVR or Monado may filter differently from a bilinear tap, and the warp maps the render onto fewer panel pixels away from the lens centre, which favours every larger size there); whether the stair-steps and crawl that none keeps on held edges read worse through the lenses than TAA's softness; and the real head's motion, which never holds still the way the harness's camera does.
