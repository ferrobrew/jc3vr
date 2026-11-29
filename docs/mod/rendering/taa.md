# The mod's temporal anti-aliasing resolve

FSR 2 runs at 1:1 as one of the mod's anti-aliasing choices ([fsr.md](fsr.md)), and most of its passes exist for upscaling (the depth clip, the lock, the reactive mask, the luma pyramid, the sharpening), so at the headset's size it costs about 2 ms of an 8.3 ms budget. The mod's own resolve (`crates/jc3vr-render/src/fsr/taa.rs`, `crates/jc3vr-render/shaders/taa_resolve.hlsl`) is a single compute pass at the same hook, reading the same inputs, that does what a modern TAA does and nothing an upscaler needs. It is selected with `fsr.antialiasing = "Taa"`, `TAA` on the pause menu's display page ([fsr.md](fsr.md#choosing-the-resolve), which also has the default), and shares FSR's jitter and motion-vector decode.

## Design

The resolve runs in `anti_aliasing_apply` on the chain's current slot: the post-tonemap image in the engine's display encoding, which it resolves in, as SMAA and FSR do at this hook. Those values are close to perceptually even, so the colour box and the blend weigh a dark and a bright edge alike. It also reads the engine's depth and velocity buffers and each eye's reprojection matrices, the same `EyeMotion` FSR's dispatch builds.

Under single-pass it dispatches once over the double-wide texture: each thread finds its eye from its column and clamps every neighbourhood tap to its eye's half, and every history tap half a texel inside it, so nothing is read across the seam and no eye-sized copies are needed. In multipass each eye's texture gets its own dispatch. Each layout keeps its own ping-ponged pair of RGBA16F history textures.

Per pixel, in order:

1. The 3x3 neighbourhood in YCoCg: mean, standard deviation, minimum, maximum, nearest and farthest depth, and a reconstruction of the colour at the pixel's unjittered centre, each neighbour weighted by `exp(-k |d - jitter|^2)` with `k = current_sharpness`.
2. The motion of the nearest-depth neighbour (velocity dilation), so a thin foreground edge carries its own motion. It is decoded inline exactly as `velocity_decode.hlsl` decodes it for FSR, correction and hybrid camera motion included, so no motion buffer is written.
3. The history at the previous position through a five-tap Catmull-Rom filter, which keeps a still image sharp over many frames of reprojection.
4. Rejection: the history is dropped where the previous position is outside the eye, or, for a pixel whose motion is the camera's, where the history's stored depth (in its alpha) lies outside what the neighbourhood's depths reproject to, with `taa.depth_tolerance` as slack ([tuning.md](../tuning.md)). Otherwise it is clipped toward the centre of the variance box, `gamma` standard deviations wide, with `gamma` going from `clip_gamma_rest` at rest to `taa.clip_gamma` at 16 pixels of motion a frame.
5. The blend: the history's share goes from `history_weight` at rest to `motion_history_weight` at 16 pixels of motion; none on a reset or a rejection.

The four weights are the `taa` table of `data/render/render.toml` (`TaaTuning`), beside the clipping and rejection, edited on the debug UI's Data files page ([tuning.md](../tuning.md#saving-and-the-editor)); they are the same for every player, so they are not settings. The history resets with FSR's (`fsr::request_history_reset`, a camera cut, a resize or layout change, and no history yet). The result goes where FSR's does ([fsr.md](fsr.md#where-it-dispatches)). The foveation's fill-in runs before the post chain, so the resolve sees complete images. There is no reactive or transparency mask, no sharpening, and no upscaling, and the harness saves no motion planes or dispatch records for it.

In the harness, the visual override `taa = "enabled"` puts TAA in FSR's place, an FSR variant's `taa = true` does the same within a schedule (with `taa_*` overrides for the four weights, which the harness stages over the data file's for the capture and puts back after), and the benchmark's `taa` variant runs it. `tools/rendering/suites/taa.toml` lists the quality scenes.

## Against FSR

At the headset's size TAA costs 0.66 to 0.70 ms of GPU time, a third of FSR's 1.9 to 2.1 ms and about 0.3 ms more than SMAA. Scored as FSR is ([fsr.md](fsr.md#what-the-harness-measures)), averaged over the jitter's eight offsets:

- At rest it is the closest to the reference of all the methods, slightly above FSR, with the least spurious gradient and a sixth to a third of FSR's frame-to-frame change.
- It is softer at the edges than FSR everywhere, below SMAA too, from the unjitter kernel and the history's exponential average where FSR's Lanczos reconstruction is sharper.
- In rotation and slow pans it is level with FSR, with less ghosting.
- Under fast translation it falls short at the same size: the near ground and the grass move by tens of pixels a frame, and a history resampled every frame and clipped to the current neighbourhood loses their fine detail, so the grass reads as a smear. No edge trails its previous position.

The cost FSR saves at the same size buys TAA pixels, and [fsr.md](fsr.md#anti-aliasing-against-resolution) found it ahead at equal GPU time in still scenes and slow pans. `tools/rendering/suites/taa_equal_cost.toml` puts that against fast translation, with that study's scoring (the compositor's resample, the quarter-pixel display offset, a reference at twice the size on each side, four of the jitter's offsets). The equal-cost scales come from a benchmark of the same spots, the translation scenes dollying along the heading once a second: TAA reaches FSR's GPU time at 1.13 to 1.18 on each side and no anti-aliasing at 1.21 to 1.27, higher in the town's motions than at rest. PSNR in decibels against the reference, the flicker in brackets:

| Scene | FSR at 1.0 | TAA at 1.0 | TAA at equal cost | None at equal cost |
|---|---|---|---|---|
| town, translation | 7.17 ms: 33.31 (3.14) | 5.51 ms: 32.34 (3.68) | 1.18: 33.87 (3.07) | 1.27: 36.39 (1.91) |
| meadow, translation | 7.80 ms: 31.72 (4.52) | 6.29 ms: 28.93 (6.23) | 1.14: 29.79 (5.63) | 1.21: 32.78 (3.63) |
| town, fast swing | 7.16 ms: 32.99 (3.82) | 5.49 ms: 32.17 (4.30) | 1.18: 33.74 (3.54) | 1.26: 35.77 (2.51) |
| town, slow pan | 6.88 ms: 34.01 (2.21) | 5.58 ms: 33.80 (2.16) | 1.14: 35.10 (1.93) | 1.24: 35.96 (1.47) |
| meadow, slow pan | 7.71 ms: 33.00 (3.80) | 6.34 ms: 32.86 (3.88) | 1.13: 34.16 (3.39) | 1.21: 32.95 (3.44) |

At equal cost TAA beats FSR in the town in every motion, by 0.6 dB in translation and 0.8 on the fast swing with less flicker, and on both slow pans by more than a decibel. It does not beat it in the meadow's translation: there it is 1.9 dB below FSR with a quarter more flicker, where a grass blade moving tens of pixels a frame keeps little history in either resolve and TAA's image is the softer of the two. No anti-aliasing at its equal-cost scale is ahead of both in all three fast motions, 1.1 dB above FSR even in the meadow's translation, but loses to both in the meadow at rest ([fsr.md](fsr.md#anti-aliasing-against-resolution)).

`motion_history_weight` is the lever in motion; the other weights move the scores by tenths of a decibel at most. At the equal-cost scale, 0.2 in place of the shipped 0.4 gains 0.3 to 0.8 dB in translation and on the swing, with less flicker, and 0.6 loses 0.4 to 1.1; but 0.2 costs 0.2 dB in the town's rotation and 0.5 in the meadow's (15 degrees of yaw and 5 of pitch every 120 frames), where the history it gives up was still good, and leaves the still scenes unchanged. Even 0, no history at 16 pixels of motion, leaves the meadow's translation 1.3 dB below FSR while losing 0.6 and 1.3 dB in rotation. No value wins without hurting rotation, and none closes the meadow. So TAA at equal cost wins everywhere measured except fast translation through grass, which is the player walking and driving through the countryside. Not measured: the headset, multipass quality (where multipass's grass motion error applies to TAA's inputs as to FSR's), the foveation on, transparencies, and moving objects.
