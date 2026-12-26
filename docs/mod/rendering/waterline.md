# The waterline

A swimmer's eyes ride a few centimetres from the surface, and waves pass over them. The game decides what is under water by the calm sea, and its picture jumped between two looks as they did (engine [water.md](../../engine/rendering/water.md)). The mod goes by the waves, and lets nothing come on or go off at once at the surface. The code is in `crates/jc3vr-render/src/hooks/graphics_engine/post/waterline.rs`, except where noted. "Underwater by the waves", on the debug UI's post-effects page, turns it off, and its numbers are in `data/render/render.toml`, `[waterline]`.

## The fog of the water

- [`PostEffectsManager::IsUnderWater`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/graphics_engine::post_effects::PostEffectsManager##func-IsUnderWater) is detoured to compare the view with the surface as it stands at the camera ([`water_level_at_camera`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/water_patch_manager::water_level_at_camera)), so [`m_CameraUnderwater`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/graphics_engine::graphics_engine::RenderContextFlags##flag-m_CameraUnderwater) holds under a crest, and in the lakes.
- `light_from_under` wraps [`RenderBlockDeferredLighting::DrawClustered`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/graphics_engine::render_block::RenderBlockDeferredLighting##func-DrawClustered). The near edge of the picture is cut out of the water before the eye is under, so the lighting has the fog from the moment the surface can reach that edge: the distance to the corners of the near plane, plus `wave_slack_m` for the difference between the measured surface and the drawn one.
- Meanwhile the shader is given the calm height as the water's, and an eye just below it. The fog then ends at the calm surface whatever the wave, and the hull of a far boat or a shore is not taken for under water.
- It is given the fog's colour as seen from below, since the engine has it black for a camera above. In every frame where the engine had a colour of its own, by day and at dusk, the two were the same.

## The glow of the water

The volumetric fog's shader ends its march at the height it is given, for an eye above that height. `fog_from_under` uses this to bring the glow up by the depth of the eye: it gives a height below the eye, which falls away as the eye goes down, until the whole of the water around is lit at `glow_depth_m`. Above that depth the glow is less than the original game's.

A switch at the surface would not do. The measured height strays by a few centimetres from the drawn one, and the glow then flickered. Of the frames in a three-minute ride on the waves at 19:30 whose lower half was all under water, the brightness jumped between two neighbours 5 times in 2,391 by the game's own rule, 137 times in 3,021 with a switch at the wavy surface, and twice in 20,322 with the fade.

## The two sides of the surface

The game draws the whole surface with the shader for one side, and picks the side by the measured height. At the surface it was wrong for up to a couple of seconds at a time: the water turned green from above, or dark and bright from below, and the two eyes could want different sides.

Within `both_sides_m` of the surface, `water_sides` (`crates/jc3vr-render/src/hooks/graphics_engine/scene/water_sides.rs`) draws it once for each side. Each run has the shader and the constants of its side, and culls the triangles that turn the other one to the eye. The rasterizer answers that for each triangle and each eye, so the measured height no longer matters. The game thread also reads the block's flag, for the colours of the fog, and [`WaterPatchManager::IsCameraBelowWaterLevel`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/water_patch_manager::WaterPatchManager##func-IsCameraBelowWaterLevel) is detoured to give it the engine's own answer while the runs change the flag. The ocean's simulation still advances once a frame. The second run costs nothing measurable: a frame of the ride at dusk takes 5.5 ms with it and without.

## Both eyes

- The height given to the volumetric fog is always above both eyes or below both. An eye of a tilted head stands up to 3 cm from the other, and one alone would have the whole glow.
- The surface seen from below was solid green in the right eye. The ocean's draw resets the context when it tessellates ([`NvWaterHighEndRenderBlock::Draw`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/graphics_engine::render_block::NvWaterHighEndRenderBlock##func-Draw)), which emptied the slot of the mod's buffer of the eyes' cameras before the second eye's draw, and the shader then fogged the surface from the origin of the world. `water_fragment_state` now puts the buffer back with the rest ([single-pass-collapse-defects.md](../stereo/single-pass-collapse-defects.md#the-waveworks-water)).
- In single-pass stereo the waves bent the scene behind the surface twice as far sideways as they should, and past the middle of the shared target into the other eye's picture, which showed as a straight upright edge. Each eye now has shaders that keep the lookups in its own half (the same page). In a 45 s ride by day, 616 of 8,602 eye frames had such an edge before, and none of 8,848 after.

## What is left

- A wave can reach one eye a moment before the other, since the surface slopes by a couple of centimetres between them. One eye is then above the water and the other below.
- None of this has been judged in the headset.
