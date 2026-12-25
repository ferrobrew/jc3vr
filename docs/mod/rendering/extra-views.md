# Extra views

An extra view is a picture of the world from a camera of the mod's own, drawn after the frame's eyes and shown on something in the scene. The player sees two of them: the scope's picture ([hands-and-aiming.md, "Scopes"](../input/hands-and-aiming.md#scopes)) and the camera screen in the cabin of a vehicle without windows ([cockpit-controls.md, "Cabins without windows"](../input/cockpit-controls.md#cabins-without-windows)). A test view exists for checking. The mechanism knows nothing of scopes or vehicles.

## Clients

The registry is `crates/jc3vr-view/src/views.rs`, between the clients in the layers above and the render crate, which names none of them. A client registers once at startup with an id and two functions:

- `request` runs on the game thread before the engine's render update and answers what the client wants this frame, or nothing: the camera's pose and field of view, the picture's size, what to leave out, how much larger than life the picture is shown, what it is exposed by, whether it takes the engine's world, how often to draw it, and its priority.
- `refine` runs on the draw thread just before the view is drawn and brings the request up to date, so that a view follows a hand posed late in the frame.

A frame draws one view at most, so its cost is bounded by the dearest view rather than their sum (`views/schedule.rs`). The highest priority goes first, and a view that has waited `views.max_age_frames` goes before all others. The image is published under the client's id with the camera it was drawn with, because it can be some frames old when it is shown.

## The walk

The code is `crates/jc3vr-render/src/views/`. On the frame's last dispatch, once the eyes' images are out of the shared targets, `draw_due` sets the engine up with the view's camera, calls [`RenderEngine::DrawGBuffer`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/graphics_engine::render_engine::RenderEngine##func-DrawGBuffer) and [`RenderEngine::Draw`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/graphics_engine::render_engine::RenderEngine##func-Draw) again, and tone maps the result into the view's own texture (`resolve.rs`). It needs no targets of its own:

- The view is drawn into the top-left corner of the eyes' targets through the engine's dynamic resolution: [`ScaleRenderSetups`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/module/graphics_engine::graphics_engine##func-ScaleRenderSetups) scales the viewports, and [`GraphicsEngine::m_UVScale`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/graphics_engine::graphics_engine::GraphicsEngine##field-m_UVScale) tells the fullscreen passes how much of the targets that is.
- [`CameraManager::GetRenderCamera`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/camera::camera_manager::CameraManager##func-GetRenderCamera) answers with the view's camera on the draw thread alone. The game thread, which prepares the next frame meanwhile, keeps seeing the eyes'.
- The view is a plain mono render. The thread's stereo layout is pinned to no collapse, and each hook that acts for an eye stands aside or answers with the view's camera (`jc3vr_view::stereo::extra_view`).

The walk starts with [`ResetContext`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/module/graphics_engine::draw##func-ResetContext). The post chain unbinds samplers that the engine's record still holds as bound, so the passes would skip binding them again, and the sun's shadows would be compared through no sampler.

What the walk changes and the eyes' next frame reads is put back when it ends: the viewports and the scale, the clustered light grid, the skin pass's targets and list, and the terrain's constant bakes.

## The view's own models

The eyes' draw lists hold what the eyes see, at the level of detail that suits them. A view finds its own models instead (`crates/jc3vr-render/src/views/own/`), so it can look where the eyes do not and draws little it has no use for:

1. `prepare` picks the view the frame draws, on the game thread before the engine's render update.
2. `build_models` runs when [`ModelInstance::ProcessInstancing`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/graphics_engine::model_instance::ModelInstance##func-ProcessInstancing) ends the eyes' build. It runs the engine's cull over the static and the dynamic world with the view's frustum and no occluders, chooses each model's level of detail for the view's distance and magnification, and adds it to passes that stand in for the engine's. The field is `views.own_margin_deg` wider than the view's, because the view follows the hand until it is drawn. [`ModelInstanceManager::ShowUpdate`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/graphics_engine::model_instance::ModelInstanceManager##func-ShowUpdate) must not run twice in a frame, since it stores the eyes' level and fade, so the mod makes the same choice itself and stores neither. It only raises a fade that the eyes' distance has lowered.
3. `latch_models` runs in the engine's own [`CalculateConstantBufferIndices`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/graphics_engine::render_engine::RenderEngine##func-CalculateConstantBufferIndices) and records which constant buffer each model is drawn from.
4. In the walk, each pass that draws models is pointed at the view's entries (`lists.rs`) before [`RenderPass::Draw`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/graphics_engine::render_pass::RenderPass##func-Draw), which does nothing for a pass with an empty list, and the engine sorts them for the view's camera. The eyes' lists also hold what the engine adds without its cull, such as plants and creatures, and those entries are kept. To tell them apart, the workers that build the eyes' lists note every model they add (`own/seen.rs`).

There are two sets of lists, since a frame is prepared while the last one is drawn. A frame that ends without a build, as while the game is paused, draws the eyes' lists.

## What a view draws

Every list a view draws is shortened to what its camera can see (`lists.rs`, `cone.rs`). An entry is tested by its render block's box, or by [`ModelInstance::m_BoundingBox`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/graphics_engine::model_instance::ModelInstance##field-m_BoundingBox) where the block has none, as those of characters, cars, and windows do not. What has no usable box is drawn. The same filter leaves out the player's body and what the player carries.

Only models are found for the view. The terrain, the vegetation, the lights, the roads, the water, and the particles are picked by the engine once a frame, and so is the area the sun's shadows cover. They are picked for the eyes, so a view that looks away from the eyes' field lacks them, unless it takes the world ([below](#the-world-of-a-frame)). The characters behind the eyes need nothing: the engine marks them off screen ([`CharacterLodFlags::OFFSCREEN`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/character::character::CharacterLodFlags##flag-OFFSCREEN)) and still moves them.

A character's level of detail is part of its pose, and so is one for every camera. While a view is magnified, the characters inside its field are chosen as if nearer by the zoom (`crates/jc3vr-render/src/hooks/graphics_engine/scene/view_detail.rs`), and the eyes draw those few finer too.

## The world of a frame

The engine picks one world a frame. The mod already widens each of its picks from the centre camera to both eyes ([culling.md](../stereo/culling.md)), and every one of those hooks asks `world_view::cull_projection` (`crates/jc3vr-view/src/world_view.rs`) for the projection to use. A view whose request sets `world` takes that answer over: the hook gets the projection that shows the engine's camera what the view sees, whatever that camera's own pose. So the terrain, the vegetation, the roads, the lights, the particles, and the sun's shadows follow the view, with no second pick and at no extra cost.

The eyes then lack all of it outside the view's field. This is for a view that shows the outside to someone who cannot see it, such as the screen in an enclosed vehicle. Such a view can also ask for the world some way behind its camera (`WorldPick::behind_m`), since the engine only updates and draws a model it has picked, and the vehicle around the player is behind a camera on its nose. The hand-over is per request and not per drawn view, so a view drawn every few frames keeps the world in between. `views.test.world` gives it to the test view, and with `views.test_yaw_deg` at half a turn it shows what lies behind the player.

## Eyes in a closed space

A view with the world can say that the eyes are in a closed space, a box placed in the world (`WorldPick::enclosure`). The eyes then draw only what is in there with them (`enclosed.rs`):

- The passes of the world outside are left out of the eyes' ranges: the ground, the plants, the roads and marks, the water, the clouds, the weather, and the particles. The passes that clear, copy, light, or measure the scene all run.
- The lists of the passes that draw models keep the player's own models, those whose box reaches into the space or within `views.enclosure_margin_m` of it, and the few without a usable box. A client that draws the walls itself (`Enclosure::own_walls`) has them keep the player's own models alone. A batch of hardware instances is dropped, since its one entry stands for copies all over the scene. A list is only filtered once the engine's sort task ([`SortRenderPasses`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/graphics_engine::render_engine::RenderEngine##func-SortRenderPasses)) is done: it runs beside the draw and finds each list through its pass, and a pass pointed at a shorter list meanwhile hands it that.

Whoever makes the request has to know that the space is closed. A hole in the walls shows the sky, and an eye that leans out through them has to be let out by the client, which stops asking for the enclosure.

## The view's own effects

Some passes are laid out for the eyes, keep a history of them, or draw into targets the engine does not scale (`passes.rs`). The view sees to these itself, with `views.test.effects` as the test view's switch:

- **Ambient occlusion** (`occlusion.rs`). The engine's pass is left out, and the same method runs in its place over targets of the view's size, with the game's own settings from the live pass ([`SSAOParams`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/graphics_engine::ssao::SSAOParams)). The result goes where the engine's composite puts it, with the occlusion the game places under and around models. At the capital, a view then has the eye's average colour to within one part in 255, where it was an eighth too bright without.
- **Blended foliage** (`corner.rs`). The pass sorts its layers in two volumes of the eyes' size, each fragment at its own pixel, so it needs only the corner's viewport on its two setups.
- **Reflections** (`reflections.rs`). The engine's march runs in the place of its pass, with the settings of the live pass ([`ScreenSpaceReflectionPass`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/graphics_engine::render_pass::ScreenSpaceReflectionPass)), through the view's own depth and over the scene the view itself last showed (`history.rs`). A narrow field misses most of what the ground mirrors, and those rays would show the sky's light instead, so what the view's march does not find comes from the eyes' reflections of the same surface, where an eye sees it (`views.eye_match_share`). The result goes to the view's corner of the engine's two targets.
- **Refraction**. The view runs the engine's copy of the lit scene, which the water and the distorting particles look through. The copy goes into the engine's ring of them, and the eyes' next frame fills its own before it reads one.
- **Volumetric fog** (`hooks/graphics_engine/screen/fog_volume.rs`, `fog.rs`). The engine's generation draws it, over the view's corner of its target alone. It finds each pixel in the world by its place on the whole target, so a scissor rectangle keeps it to the corner and the view-projection it inverts is remapped, as for each eye. The view upsamples the result itself: the engine's upsample blends the far edges of its target into the first rows and columns, which in the eyes lie at the rim of the picture and in a view would be a bright strip down its side. The last pass scales with [`RenderContext::m_UVScale`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/graphics_engine::graphics_engine::RenderContext##field-m_UVScale) by itself.
- **Bloom** (`bloom.rs`). The view makes its own from its own corner of the scene, as [`GlareEffect::Apply`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/graphics_engine::post_effects::GlareEffect##func-Apply) does, with the threshold the engine used for the eyes, and the resolve adds it with the composite's weights. The dirt on the lens is left out.
- **Exposure** (`exposure.rs`). A view that looks where the eyes do takes the eyes' exposure. One that looks somewhere brighter or darker asks for its own (`ViewExposure::Own`), or a sunlit road seen from a dark cabin would be white. It follows the rule of [`ToneMappingEffect::Update`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/graphics_engine::tone_mapping::ToneMappingEffect##func-Update): the key over the brightness that nearly all of the finished picture is below, between the engine's limits, approached a share each frame. The view's brightness is read back from a small image, without waiting for it. The first readings settle the exposure at once, so a screen does not come up white and fade. On the same scene at a farm road, it settles within a tenth of the eyes' own. The bloom's threshold follows it.
- **Antialiasing** (`steady.rs`). Each picture is drawn a different part of a pixel off, by the sequence FSR uses, and blended with the last one, which `history.rs` keeps the camera of. The old picture is moved to where the scene lies now by the distance of each pixel, and held to the colours about the pixel in the new one, so what moves by itself does not trail. `views.steady_share` and `views.steady_width` set how much of it is kept.
- **Skin** (`skin.rs`) is lit without the subsurface blur, which makes it slightly brighter than in the eyes.

With all of them, matching patches of the view and the eye at the capital are within a few percent of each other, and the average colours in a forest are within one part in 255. Without them, the sunlit walls are a tenth too dark, the pavement up to a third too bright, and water refracts a corner of the eyes' picture.

The view's fullscreen passes share the pipeline, the targets, and the constants in `gpu.rs`, which puts back what the engine had bound. That includes every texture slot of the pixel shader. Drawing to a texture takes it out of the slots it is read from, the engine's record still has it there, and the engine then skips binding it: the lighting read no reflections at all until the slots were put back.

The light cones of spotlights need nothing: the engine draws them into a small target that it scales with the rest, and its composite reads the view's corner of it by [`RenderContext::m_UVScale`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/graphics_engine::graphics_engine::RenderContext##field-m_UVScale) (engine [rendering.md §9](../../engine/rendering/rendering.md#9-viewport--render-resolution)). With a searchlight in the picture, a view correlates with the eye at 0.98.

What a view still lacks: the subsurface blur of skin, the dirt on the lens, the flare of the sun and of lamps, and the outlines the game draws around things.

## Switches and checks

`views.enabled` turns every view off. `views.own_models` off draws the eyes' models, and `views.filter` off draws the eyes' whole lists. The test view (`views.test`) looks from between the eyes, straight ahead unless `views.test_yaw_deg` turns it, and logs its cost and each pass's kept models. All are in the debug UI under Rendering, and the numbers are in the `views` table of `data/render/render.toml`.

The harness turns the test view on with `extra_view` in a comparison's variant or a benchmark's, and its own models or effects off with `view_own_models = false` or `view_effects = false`, and the snapshot's `view` plane holds the picture. `extra_view_capital.toml` compares the eyes with and without the view, and `extra_view_image_capital.toml` saves the view beside the eyes.
