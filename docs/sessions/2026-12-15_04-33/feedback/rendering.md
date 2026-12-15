# Rendering: 15 December 04:33 feedback analysis

Written from the take and the code at 2124a6e29; file and line references are to that code. Times are the take's `t` (Rerun `recording` seconds): `t` is the UTC log time less 03:33:57.113, and the video time is `t` + 6.149. Pixel positions are in the video's eye halves (1920 by 1908 each, scaled from the 3584 by 3561 eye render), and "eye-local" means measured from the left edge of the eye's own half. Extracted frames, crops, and shader disassembly were working files of the analysis and are not kept.

The headset, from `frames.jsonl` and `session.log:195-196`: a Monado runtime, a field of view of about 48.5 degrees each side, a 68.3 mm IPD, and the two views turned 12.34 degrees apart about the vertical, so each eye is canted 6.17 degrees outward. Near the centre of an eye that cant alone moves a distant point about 92 px, so correct geometry sits about 184 px further left in the right eye than in the left. Single-pass was on (`session.log:105`), as were foveation and FSR, and `stereo.shadow_update_every_frame` was off (the take's settings record). Single-pass became the default on 21 November (f5c6729a8), after the 14 November take, so this is the first analysed headset take rendered single-pass. None of these items regresses a fix recorded in the 14 November analysis.

## Summary

| Item | Verdict |
|---|---|
| Explosion and fire "distortion bubble" (253–255, 254.75, 256.81, 367.72, 426.38–428, 564.95, 629–629.61) | Confirmed; a single-pass defect with two causes. The distortion particles sample the scene-colour copy at a screen UV built from their clip position over [0, 1], which under the collapse spans both eyes. Each eye's sprite therefore shows a half-width copy of scenery from elsewhere, with a hard seam at the eye's centre column. The sprite is also drawn from the centred, uncanted camera, as every particle is. Fix: take the UV from the pixel position in the two pixel shaders, and reproject the particle vertex shaders |
| 594.958 bike smoke | The same defect: a grass-coloured distortion patch at one eye-local position in both eyes, left of the bike in the left eye and right of it in the right |
| 404.27 boat spray | Confirmed; single-pass per-eye placement. The spray is at 700–790 px in both eyes while the boat moves from 840 to 640 px, so it sits left of the boat in the left eye and right of it in the right. Cause: no particle vertex shader is patched, so particles take the unpatched per-eye re-issue through the centred camera, which carries eye 0's projection and no cant. Fix: put the particle families on the reprojection |
| 150.82 muzzle flashes | Mainly single-pass per-eye placement: every flash is at one eye-local position in both eyes. The moving left gun's flashes also sit 90 to 180 px (about 6 to 12 degrees) off that gun in the centred view, while the still right gun's are on it. The leading candidate for that remainder is that the flash stays on the sim-rate transform while the late update draws the gun at the newest controller pose (`hands/late/mod.rs:41`). Its size is not established |
| 751.59 blood splatter | Single-pass per-eye placement only. The splatter is at 925–930 px in both eyes, on the soldier in the centred view, while the soldier moves 190 px between the eyes. There is no spawn-transform component. The fix is the same as for the spray |
| 849.6–849.9 bridge shadow | Not established. Both eyes agree, so it is not a single-pass per-eye defect. The candidates are the far cascades' amortized refits and their coverage along the view. It needs the shadow A/B that the 14 November plan listed (item 33), which is still unexercised |
| 642.15–642.49 black NPC | Probably the game's own look. The damage effect's contrast branch maps luma below one half to black and above it to white, and the dark-clad NPC is the darkest thing in frame. It is not a single-pass defect. A flat-screen reference would confirm it |
| 650 desaturation only in the centre | Confirmed; a foveation defect in both modes, not a single-pass one. Colour returns from 35 percent of the eye's half-diagonal and is nearly full by 55 percent, which are the foveation mask's `inner_fraction` and `outer_fraction`. The mask's stencil bit stays set after the fill-in, and the damage effect's stencil test (not yet reverse-engineered) evidently rejects it. It has been this way since foveation shipped in July. Fix: clear the bit in the fill-in |
| 904.6 no blur behind the pause menu | Not a single-pass defect. The menu's blur is most likely the depth of field, which VR has forced off in both modes since 687e8cf86 (20 November), one day before single-pass became the default. Fix: let `IsBokehActive` through while an in-game static-background menu is up |
| 914.2 and 920.85 menu bars and darkening | The bars and the dim are display objects in the pause movie. They are drawn into the UI texture and so onto the panel, which is why they darken only the panel's rectangle. Fix: hide the bars, hide the dim on the panel, and apply its alpha to the eye images beneath the panel. The clip paths still need a display-tree dump |
| Switching between single-pass and multipass | A debug-UI button exists (the Experimental page). Switching live goes through the same path as startup and as the capture harness's per-configuration mode change, and costs a hitch of about 0.4 s. No hotkey exists. Proposal: a director hotkey that flips the feature and drops a take marker. For transient effects, use the harness's held clock |

## The particles under single-pass

This covers the distortion bubble, the bike, the boat spray, the muzzle flashes, and the blood, which share one cause and one fix.

### What happened

Every particle sits at the same eye-local position in both eyes, while the geometry around it moves between the eyes by about the cant's 184 px plus its parallax:

- 254.75: the black smoke column spans 529–851 px in the left eye and 525–858 px in the right. The burning wreck it rises from moves from 759–954 px to 536–754 px.
- 404.27: the boat's spray plume is at 700–790 px in the left eye and 700–800 px in the right, and the boat moves from about 840 to 640 px. The wake and the splash rings on the water are water-shader effects, and they move with the boat.
- 751.59: the hit splatter is at 925 and 930 px, and the soldier moves from 1000 to 810 px.
- 150.72: the right gun's flash is at 1022 and 1028 px. The right gun's front sight is at 1168 and 908 px, so its centred-view position is about 1038 px and the flash is on that gun in the centred view.

The distortion particles show a second fault on top of the shared one. Inside each sprite the scene is a horizontally halved copy of scenery from somewhere else in the frame, and a hard vertical seam runs through each eye's centre column (eye-local 960 px):

- 254.75: the patch over the wreck shows the green bushes from the right side of the left eye's image, in both eyes (713–954 and 720–950 px).
- 367.72, 564.95, and 629.3: rectangular windows show the lake and shore, the rock and the car, and the bridge, each cut at the eye's centre column.
- 594.958: a grass-coloured blotch beside the bike's rear wheel, which is the right eye's left-edge grass. It is at 393 and 391 px (in a 784 px downscale) in the two eyes, left of the bike in one and right of it in the other.

Under head motion the content inside the bubble moves at twice the scene's horizontal rate (below), which is the "even more so under motion" of 426.38–428.

The log agrees. The per-range draw summary for `RenderEngine::Draw`'s range, `RP_REFLECTIVE_WATER_PLANES` to `RP_PARTICLE_ONSCREEN`, reports 0 to 2 unpatched draws per sampled frame, then 35 at 03:38:11.32 (`t` 254.21, `session.log:6352`) as the explosion starts, decaying over the next 6 s. It shows 18 at `t` 361.93 (`session.log:8949`). These are the draws `draw_indexed_detour` counts as `UNPATCHED_DRAWS` (`crates/jc3vr-render/src/stereo/single_pass/draw_detours.rs:116`).

### Root cause: placement

No particle vertex shader is patched. The remap claims a shader that reads `cb0[4]` or `cb0[29..32]`, and the reprojection takes only the named families in `REPROJECT_NAME_PREFIXES` (`crates/jc3vr-render/src/stereo/single_pass/shader_policy.rs:32-58`). Particles are left out on purpose: the comment at `shader_policy.rs:26` groups them with the NDC writers. They are not NDC writers, though. From the bundle's bytecode:

- `particleeffect`, `particleeffectblend`, and `particleeffecterosion` read only `cb0[9]` (a distance fade). They take clip from their own `cbInstanceConsts`, a baked view-projection.
- `distortionparticle` takes clip from the full view-projection (`cb0[0..3]`) times an absolute world position, and reads `cb0[9]` for its fade.
- `particleeffectrefraction`, `meshparticle`, and the flare and distant-light permutations take clip from a baked matrix in their own buffer.

Each writes clip as a world-space view-projection times a position, and `M_eye` maps that exactly.

An unpatched `DrawIndexed` inside the routed range is re-issued once per eye with both viewport slots pinned to that eye's half (`draw_detours.rs:115-143`), and its own comment says it has no parallax (`:118-124`). Under the collapse the render camera is centred, carries eye 0's projection, and has no cant ([single-pass-collapse-defects.md](../../../mod/stereo/single-pass-collapse-defects.md)). So each eye gets the centred image of the particle. On this headset the missing 6.17 degree cant dominates the error, about 92 px per eye in opposite directions: the particle lands left of its object in the left eye and right of it in the right eye. The eyes' lines of sight through the two particle images diverge, so the particle cannot be fused. That is the "to the sides of the boat" and the "not in the same place in both eyes".

[single-pass-stereo.md](../../../mod/stereo/single-pass-stereo.md), "Known gaps", lists unpatched geometry re-issued per eye, and the flares, but not the particle families. On a canted headset this is the largest per-eye error left in the frame.

### Root cause: the distortion's scene lookup

The distortion is drawn in [`RP_PARTICLE_DISTORT`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/graphics_engine::render_engine::RenderPassId##variant-RP_PARTICLE_DISTORT). The post-effect heat haze rides [`MotionBlurEffect::Apply`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/graphics_engine::post_effects::MotionBlurEffect##func-Apply), which VR skips, so these particles are the only distortion in the frame.

The vertex shader `distortionparticle` writes `TEXCOORD1 = (0.5·x + 0.5·w, −0.5·y + 0.5·w, z, w)` from its clip position. The pixel shaders `distortionparticle` and `distortionparticleadditive` sample `SceneMap` at `TEXCOORD1.xy / w` plus a displacement of `min(TEXCOORD0.z / w, 0.02)` in UV units. `particleeffectrefraction` does the same with its own scale, `cb1[0].xy`.

That UV is [0, 1] over the view the clip position was computed for. `SceneMap` is the scene-colour copy, presumably [`RenderContext::m_BackBufferTexture`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/graphics_engine::graphics_engine::RenderContext##field-m_BackBufferTexture), the refraction source the defs name, taken from the ring [`RenderEngine::m_BackBufferCopy`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/graphics_engine::render_engine::RenderEngine##field-m_BackBufferCopy). Under the collapse that copy is double-wide; the video shows content from both eyes inside one bubble. So a pixel at eye-local fraction `f` samples the double-wide texture at `2f` of an eye's width:

- below the eye's centre column, the left eye's own image at twice the distance from its left edge;
- above it, the right eye's image.

That produces the halved copy, the seam at each eye's centre column, the twice-rate motion of the content, and a displacement twice as wide in pixels as an eye-sized render's.

The engine doc's list of screen-addressing idioms ([rendering.md](../../../engine/rendering/rendering.md) §4.3) gives the projective UV only for the legacy water family. These two particle shaders are a second user. The soft particles are not affected: they fetch depth at `SV_Position · cb0[8].zw`, which addresses the double-wide target correctly.

### Fix

Two independent changes. The first removes the most visible artefact on its own.

1. Rewrite `distortionparticle`, `distortionparticleadditive`, and `particleeffectrefraction` at creation (a `dxbc_stereo` rewrite in the family of `localize_post_filter` and `localize_ssdecal`):
   - Take the base UV as `SV_Position.xy` over the `SceneMap` size measured with `resinfo`, in place of `TEXCOORD1.xy / w`.
   - Halve the horizontal displacement under the collapse.
   - Clamp the displaced UV to the pixel's half, with the boundary taken from the eye-camera buffer's boundary row.

   When one view fills the target, the pixel position over the size equals the projective UV, so the rewrite can run in every mode. It fixes the content of the bubble under today's per-eye re-issue and under the doubled draw that change 2 brings. The alternative, fixing the vertex shader's `TEXCOORD1`, is rejected because it only works once the vertex shader is per-eye: the reprojection renames only the `SV_Position` writes, not other outputs computed from the same clip.
2. Put the particle vertex families on the reprojection: the `particleeffect` prefix without `particleeffecttess`, plus `distortionparticle` and `meshparticle`.
   - Their culled-vertex sentinel, `(−1, −1, −1, 1)`, stays outside the depth range after `M_eye`.
   - The corpus tests will show whether any of them has a conditional return, which the rewrite refuses.
   - Their draws then take the two-instance promotion, or the instanced paths if a block draws instanced. While a particle vertex shader stays unpatched, an unpatched `DrawIndexedInstanced` in the range is forwarded as issued (`draw_detours.rs:716-726`). The draw census of a staged explosion would show which entry points the particle blocks use.
   - The tessellated particles' domain shaders read `cb0[0..3]` and take the existing per-eye re-issue. They need the pinned-eye treatment the terrain patch system has (`rebase_pinned_domain_shader` or `remap_pinned_full_view_projection` plus the marker).
   - The flares and glows stay with their own known gap.
   - The particles' vertex lighting (`LightingFrameConsts`, camera-relative) stays centred, which is invisible on diffuse sprites.

   The alternative is the shared per-eye re-issue, with each block's baked `cbInstanceConsts` reprojected through the armed upload detour. It is rejected: it costs two submissions per particle draw and needs each family's matrix rows, while the reprojection is shader-agnostic and proven on the baked model families.

Validate against multipass, the oracle. Stage a location with the capture harness, set off an explosion, hold the clock (a held configuration freezes everything animated on it), and run the fast comparison with the `repeat` variant as the noise floor.

## Muzzle flashes and blood: per-eye placement or the spawn transform

The reviewer asked which of two causes is at work. Either the eyes disagree (single-pass per-eye placement), or the effect spawns at the game's own weapon or hit transform while the mod draws the gun elsewhere (the eyes agree, and the effect is offset from the visible gun).

Blood (751.59): per-eye placement only. The splatter is at one eye-local position in both eyes, and in the centred view it lies on the soldier (about 905 px for the soldier, against 925–930 px). No hand or gun is involved.

Muzzle flashes (150.4 to 150.9, dual SMGs):

- Per-eye placement: every flash is at one eye-local position in both eyes, so per-eye placement is present in every frame.
- The right gun, held still, has flashes on its muzzle in the centred view.
- The left gun's flashes sit about 90 px (150.62) and 180 px (150.82) toward the right gun from that gun's front sight in the centred view, about 6 and 12 degrees.

The left controller was moving at about 0.55 m/s (the take's `L grip` moves 2.2 cm between 150.709 and 150.749), and the right was nearly still. That fits the known split: the late update moves the drawn gun to the newest controller pose, while "the muzzle flash, attached effects, and shot origin stay on the sim-rate transform" (`crates/jc3vr-body/src/controllers/hands/late/mod.rs:41`, [hands-and-aiming.md](../../../mod/input/hands-and-aiming.md)). One or two sim ticks at that speed is a few centimetres at the muzzle, smaller than 12 degrees at half a metre implies, and the gun was also turning. So the size is not established.

Fix: the particle fix above. Then re-check the moving left gun in the headset. If its flash still trails, the remaining offset is the sim-rate transform, which belongs to the weapons area. Moving [`WeaponData::PlayFireEffect`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/equipment::weapon::WeaponData##func-PlayFireEffect)'s effect onto the corrected transform would close it, at the cost of the shot origin and the flash disagreeing by the same lag.

## 849.6–849.9: the bridge shadow

### What happened

The head pitches from the ground to the horizon between 849.4 and 849.9. The lit wedge to the left of the long shadow, and a thin shadow line across it, change shape from frame to frame. The two eyes agree in every frame checked: the edges and the thin line sit at consistent positions in both eyes, offset only by the ordinary disparity. The video cannot separate the change in perspective from a change in the shadow itself.

### Root cause

Not established. The eyes agree, which rules out the single-pass per-eye defects (the reconstruction basis and the cascade translation). That leaves the sun-shadow fit:

- The fit is already pitch-stabilised and widened to both eyes (`crates/jc3vr-render/src/hooks/graphics_engine/render_pass.rs:390-469`).
- With `stereo.shadow_update_every_frame` off, the far cascades keep the engine's amortized schedule ([`ShadowManager::m_CascadeUpdateLevels`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/graphics_engine::shadow_manager::ShadowManager##field-m_CascadeUpdateLevels): each further cascade refits half as often). A long shadow cast from far away can fall off a stale fit's coverage as the view turns, and come back at the next refit.
- Coverage along the view axis is the other candidate.

The 14 November plan's item 33 (the same switch, on and off, driving past buildings) was meant to settle this and has not been run.

### Fix

Run the A/B first: the same spot, looking from the ground up to the horizon, with `stereo.shadow_update_every_frame` on and then off, and once in multipass. If the switch removes it, ship the switch on and measure its cost. If it does not, the cascade fit needs recording (see "Logging gaps") before a fix can be chosen.

## 642.15–642.49 and 650: the damage effect

### What happened

From 642.02 the frame turns high-contrast: the world is near white, and a running NPC is a black silhouette in both eyes. From about 642.45 the effect eases into a grey desaturation, and by 642.5 the NPC has left the view. At 650, and already in the whiteout at 642.2–642.3, the effect covers only a disc around each eye's centre, and the periphery keeps its colour. The player's own arm also keeps its colour.

Measured in the video, colour starts returning at about 470 px from the eye's centre and is nearly full by about 740 px. The eye's half-diagonal is 1353 px. The foveation mask's tuning, `data/render/display.toml` (`inner_fraction = 0.35`, `outer_fraction = 0.55`, `max_drop = 0.8`), puts its ring at 474 and 744 px. At 1920 px and 4:2:0 chroma, the mask's per-quad dither averages into the smooth ramp seen.

### Root cause

The damage desaturation is [`PlayerDamageEffect::Apply`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/graphics_engine::post_effects::PlayerDamageEffect##func-Apply). Its pixel shader, `playerdamageeffect`, is uniform over the screen:

- It blends towards the luma by `cb1[0].x`.
- When `cb1[0].y` is set, it first stretches the luma about one half by `cb1[0].z`, clamped to [0, 1].

With a large contrast term the image goes binary: everything brighter than mid-grey becomes white, and everything darker becomes black. That alone explains the white world and the black NPC, so the black NPC is most likely the game's own near-death look and not a mod defect. A flat-screen reference would confirm it.

A uniform shader cannot produce a radial shape, so the radial shape comes from the stencil. Rico's own body keeps its colour, which points at [`RP_MODELS_DYNAMIC_MASK_DAMAGE_POST_EFFECT`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/graphics_engine::render_engine::RenderPassId##variant-RP_MODELS_DYNAMIC_MASK_DAMAGE_POST_EFFECT) (`DamageEffectMaskedDynamicPass`): it marks those models in the stencil, and the effect is drawn with a stencil test that skips the marked pixels.

The foveation writes its mask into the top stencil bit (`MASK_BIT`, `crates/jc3vr-view/src/vr/foveation/mod.rs:70`). The fill-in only reads that bit, so the bit stays set on every dropped pixel for the rest of the frame. A test that compares the stencil under a read mask including the top bit then fails on exactly the dropped pixels, which number zero inside `inner_fraction` and up to `max_drop` outside `outer_fraction`. The foveation doc already flags that the engine's per-pass stencil masks were never audited ([foveation.md](../../../mod/stereo/foveation.md), "The engine's depth-stencil path").

This applies in multipass as much as single-pass. Foveation has been on since 6fb35cc5e (11 July), so it has looked like this whenever the damage effect played. The capture profile skips the damage effect, so the harness never saw it.

To be verified by reverse engineering: the stencil function, reference, and read mask that `PlayerDamageEffect::Apply` stages through [`SetStencilFunc`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/module/graphics_engine::draw##func-SetStencilFunc), and the write mask and reference that [`RenderPass::PreDraw`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/graphics_engine::render_pass::RenderPass##func-PreDraw) applies for the masked dynamic pass. A cheaper check needs no reverse engineering: turn `foveation.enabled` off in the debug UI while hurt, and the periphery should desaturate.

### Fix

Clear the mask bit as the fill-in runs. The fill-in already draws under a stencil test that passes only the dropped pixels, so give its depth-stencil state a write mask of `MASK_BIT` and a pass operation of zero. Every pixel it fills then leaves with the bit clear, and every later pass sees the stencil as the engine left it, at no extra draw. No pass after the fill-in reads the mask.

Alternatives considered:

- A separate stencil-only clear pass: the same result for one more fullscreen draw.
- Masking `MASK_BIT` out of every staged read mask in the `SetupRenderStates` detour: this also covers a test the fill-in cannot reach, but it rewrites state the engine owns on every draw.

The same collision could disable SMAA's blend in the periphery if [`edge_stencil_bit_mask`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/graphics_engine::post_effects::edge_stencil_bit_mask) includes the top bit. FSR replaces SMAA in VR, so this was not checked, but the same fix covers it.

## 904.6: no blur behind the pause menu

### What happened

The map screen is open on the world-locked panel. The world behind it is live and sharp, and through the panel's translucent backing it is sharp too. There is no multipass take with a menu open: every take from 15 December ran single-pass (`session.log:105` in each), so the multipass comparison comes from the reviewer's memory.

### Root cause

Most likely the depth of field, which VR now forces off in both modes. Commit 687e8cf86 (20 November) made [`PostEffectsManager::IsBokehActive`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/graphics_engine::post_effects::PostEffectsManager##func-IsBokehActive) answer false and skip the motion blur whenever a VR session runs (`crates/jc3vr-render/src/hooks/graphics_engine/post/post_effects.rs:56-61`, `:551-556`). Single-pass became the default the next day (f5c6729a8). A multipass session from before 20 November would have blurred the menu backdrop, and multipass at HEAD would not. `IsBokehActive` holds on any of three enable flags on the manager whose writers are unverified ([rendering.md](../../../engine/rendering/rendering.md) §3.1), and the menu blur is presumably one of them.

It is not [`UIManager::RenderStaticBackGround`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/ui::ui_manager::UIManager##vfunc-RenderStaticBackGround). The mod keeps [`GraphicsEngine::m_DrawScene`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/graphics_engine::graphics_engine::GraphicsEngine##field-m_DrawScene) on during in-game menus (`crates/jc3vr-render/src/hooks/graphics_engine/engine.rs:178-189`), and it copies the eyes in `mod_post_draw`, right after `RenderEngine::PostDraw` (`engine.rs:351-381`). The UI block's static background therefore never reaches the eyes in either mode.

To be verified by reverse engineering: which manager flag the pause and map screens set, and through which call, so the exemption can key on it rather than on the menu state.

### Fix

In `is_bokeh_active`, let the engine's answer through while an in-game static-background menu is up (`jc3vr_hud`'s `menu_world_lock` condition, `crates/jc3vr-hud/src/hud/mod.rs:160-169`). The world is frozen and world-locked then, so a backdrop blur no longer smears the player's own head motion. Under single-pass the depth of field already takes the per-eye split ([single-pass-collapse-defects.md](../../../mod/stereo/single-pass-collapse-defects.md), mechanism 2), with its compute prepass run whole-target.

Check the seam under that prepass. If it bleeds between the eyes, or the reviewer prefers it, the alternative is a mod-side separable blur of each eye's image in `mod_post_draw` while the menu is up. That is more code, but it is independent of the engine's focus settings.

## 914.2 and 920.85: the menu's bars and darkening

### What happened

- 914.2: the pause root ("RESUME GAME", "OPTIONS", and so on) shows two black bars at the top and bottom edges of the panel's 16:9 stage, floating in the world.
- 920.6 to 920.85: the exit confirmation's backdrop darkens the whole panel rectangle heavily, dimming the root menu beneath it, while the world around the panel stays at full brightness.
- The pause root's lighter dim is visible only as a slightly darker panel rectangle.

### Root cause

These are display objects in the pause movie ([`PauseUI`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/ui::pause_ui::PauseUI)), authored for a flat screen. The UI renders into the HUD texture that the panel shows ([hud.md](../../../mod/hud.md)), so a full-stage dim covers only the panel's rectangle, and the letterbox bars become two planks at its edges. The mod already holds the HUD movie's full-screen overlays invisible for the same reason (`OVERLAY_CLIPS`, `crates/jc3vr-hud/src/hud/scaleform.rs:52-57`), but nothing does so for the pause movie. The clip paths for the bars and the dims are not in any doc or code. `MCI_back_letterbox` (`crates/jc3vr-ui/src/pause_menu/runtime/root.rs:96`) is the back button's holder, and probably not the bars.

### Fix

1. Find the clips: run the HUD's layout discovery (`discover_layout`, `scaleform.rs:468`) on the pause movie and dump its display tree with the root menu and the confirm dialog open. Alternatively, examine the pause movie's `.gfx` with `tools/scaleform-gfx-examine`.
2. Hold the bars invisible, as `apply_overlay_suppression` does.
3. Each frame, read the dim clip's effective alpha (its `display_info` alpha times its parents', `scaleform.rs:339`), hold it invisible on the panel, and darken the eye images by that alpha in `mod_post_draw`, before the eye copy or blit. That is one fullscreen draw over the back buffer, which covers both eyes under single-pass. The world layer is then dimmed as the 2D game dims the screen, and the panel stays at full brightness above it.

The trade-off is that a dialog's backdrop no longer dims the menu beneath it on the panel. Two ways to restore that:

- Keep the dim clip on the panel but scale its alpha by the panel's own coverage of what lies beneath it in the movie. That is not possible with one premultiplied texture.
- Draw the root menu dimmed by the mod.

The second is more work, and the dialog's own opacity may make it unnecessary. An OpenXR quad layer between the projection and the panel is the other place to put the world dim. It was rejected because the fullscreen multiply is simpler and has no reprojection mismatch with the scene.

## Switching between single-pass and multipass

What exists:

- The debug UI's Experimental page, "Single-pass stereo", has the "Disable single-pass stereo" / "Enable single-pass stereo" button (`crates/jc3vr-ui/src/ui/render/single_pass.rs:24-41`). It flips the whole switch group with `set_single_pass_feature` and requests a shader reload, and the choice is saved. A save writes a `settings` event into the tracking recording (`crates/jc3vr-view/src/recorder/notes.rs:14`), and the reload logs `single-pass activity changed ... active=<bool>`, so a take shows which stretch was rendered in which mode.
- The master checkbox below the button flips only `enabled`.
- There is no hotkey or pause-menu entry. The settings policy keeps it out of the pause menu.

Switching live is safe in the sense that matters. It is the path every session takes at startup: the frame driver compares the live shader set with the mode each frame and reloads in the same frame (`payload/src/hooks/game.rs:160`, `crates/jc3vr-render/src/hooks/graphics_engine/shader.rs:709`), and the resolution driver then resizes the engine between eye width and double width. It is also what the capture harness does between every multipass and single-pass configuration (`crates/jc3vr-capture/src/testing/visual/mod.rs:688`). At startup the reload took about 350 ms (`session.log:105` to `:189`) and the double-wide resize about 76 ms more (`:194` to `:204`). Expect a hitch of about 0.4 s in the headset, with the frame held.

The easiest workflow:

1. A director hotkey beside the collider view's F3 (`crates/jc3vr-tooling/src/director/keymap.rs:302-305`) that does what the button does and writes a take marker (`director::markers::mark`) naming the new mode. The reviewer then flips mid-take, and the analysis finds each A/B stretch by its marker and its `settings` event.
2. For transient effects (an explosion, a muzzle flash), a live toggle cannot show the same frame twice. The capture harness can: stage the scene, trigger the effect, hold the clock, and compare the modes on one frozen frame ([fast-comparison.md](../../../mod/testing/fast-comparison.md)). The director's slow-motion keys stretch the window in which to hold it.

## Questions for the reviewer

1. 904.6: when did you last see the menu blur in multipass? If it was after 20 November, the depth-of-field explanation is wrong and the cause needs a multipass take with the menu open.
2. Do you want the menu backdrop blurred in the headset at all? Blurring the world while paused is the game's behaviour, but it is a full-view blur in VR. The answer decides between letting the engine's depth of field through, a mod blur, or neither.
3. 642: do you want the game's high-contrast near-death look (white world, black silhouettes) kept in VR, or softened? The foveation fix makes it cover the whole view, which makes it stronger than it was in this take.

## Reviewer's answers

Given on 15 December, after the questions above.

- 904.6 s: the reviewer has not seen the blur in multipass since November, which fits the depth-of-field explanation. Blur the backdrop in the headset while a menu is up.
- 642 and 650 s: keep the game's near-death look, across the whole view once the foveation fix lands.

## Logging gaps

The session log and the recording were enough to identify the particle defect and the foveation collision, but not to name them directly, and not enough to settle the shadow or the muzzle offset.

- Which draws are unpatched. The per-range summary gives only a count (`session.log:6352`). A once-per-session line naming each vertex shader drawn unpatched inside the routed range, with its pass, entry point, and route, would have named `particleeffect*` and `distortionparticle` without any disassembly.
- Effect spawns. No event records a particle effect's spawn or its world transform. A tracking event on [`WeaponData::PlayFireEffect`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/equipment::weapon::WeaponData##func-PlayFireEffect), carrying the fire point's sim-rate world transform beside the drawn gun's corrected one, would settle the muzzle residual. A hit-effect event with its position would do the same for blood.
- Post-effect activity. Nothing records when `PlayerDamageEffect::Apply` runs, or its constants (strength, contrast switch, contrast). A change-only event would date the effect and show its parameters against the video.
- The menu blur. Log the engine's own `IsBokehActive` answer when the VR override changes it, so a take shows the game asking for a blur that VR refused.
- The shadow cascades. No record exists of which cascades refit each frame or of their fitted centres and radii. A per-frame (or change-only) cascade event would separate an amortization snap from a coverage edge at 849.6.
- The pause movie's display tree. No dump exists; the menu fix needs one with the root menu and the confirm dialog open.
- The video's resolution. At 1920 px per eye with 4:2:0 chroma, the foveation dither and fine particle detail are averaged away. A key that saves a full-resolution eye pair from the screenshot harness, marked in the take, would give a lossless frame at a moment the reviewer chooses.
- Not a gap: the eye poses, fields of view, cant, the settings at the take's start and at each save, and the single-pass state were all present.

## Outside this area

- 628.59, the detonator differing between the eyes: a held prop renders through the reprojected model families, so a difference between the eyes is the ordinary disparity of a near object. "Hovering away from the hand" is a placement question for the hands area. Not checked.
- The view scan's seven flashes include 151.19 (during the muzzle-flash burst) and 366.36 (just before the 367.72 explosion). Both are probably particle flashes, not camera faults. Not checked.
