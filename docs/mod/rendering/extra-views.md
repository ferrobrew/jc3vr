# Extra views

An extra view is a picture of the world from a camera of the mod's own, drawn after the frame's eyes and shown on something in the scene. The scope's picture is the one the player sees ([hands-and-aiming.md, "Scopes"](../input/hands-and-aiming.md#scopes)); a test view exists for checking. The mechanism knows nothing of scopes, so a camera screen in a vehicle can be another client of it.

## Clients

The registry is `crates/jc3vr-view/src/views.rs`, between the clients in the layers above and the render crate, which names none of them. A client registers once at startup with an id and two functions:

- `request` runs on the game thread before the engine's render update and answers what the client wants this frame, or nothing: the camera's pose and field of view, the picture's size, what to leave out, how much larger than life the picture is shown, how often to draw it, and its priority.
- `refine` runs on the draw thread just before the view is drawn and brings the request up to date, so that a view follows a hand posed late in the frame.

A frame draws one view at most, so its cost is bounded by the dearest view rather than their sum (`views/schedule.rs`). The highest priority goes first, and a view that has waited `views.max_age_frames` goes before all others. The image is published under the client's id with the camera it was drawn with, because it can be some frames old when it is shown.

## The walk

The code is `crates/jc3vr-render/src/views/`. On the frame's last dispatch, once the eyes' images are out of the shared targets, `draw_due` sets the engine up with the view's camera, calls [`RenderEngine::DrawGBuffer`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/graphics_engine::render_engine::RenderEngine##func-DrawGBuffer) and [`RenderEngine::Draw`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/graphics_engine::render_engine::RenderEngine##func-Draw) again, and tone maps the result into the view's own texture (`resolve.rs`). It needs no targets of its own:

- The view is drawn into the top-left corner of the eyes' targets through the engine's dynamic resolution: [`ScaleRenderSetups`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/module/graphics_engine::graphics_engine##func-ScaleRenderSetups) scales the viewports, and [`GraphicsEngine::m_UVScale`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/graphics_engine::graphics_engine::GraphicsEngine##field-m_UVScale) tells the fullscreen passes how much of the targets that is.
- [`CameraManager::GetRenderCamera`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/camera::camera_manager::CameraManager##func-GetRenderCamera) answers with the view's camera on the draw thread alone. The game thread, which prepares the next frame meanwhile, keeps seeing the eyes'.
- The view is a plain mono render. The thread's stereo layout is pinned to no collapse, and each hook that acts for an eye stands aside or answers with the view's camera (`jc3vr_view::stereo::extra_view`).

The walk starts with [`ResetContext`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/module/graphics_engine::draw##func-ResetContext). The post chain unbinds samplers that the engine's record still holds as bound, so the passes would skip binding them again, and the sun's shadows would be compared through no sampler.

What the walk changes and the eyes' next frame reads is put back when it ends: the viewports and the scale, the clustered light grid, the skin pass's targets and list, and the terrain's constant bakes.

## What a view draws

A view draws the eyes' own draw lists, shortened to the models its camera can see (`lists.rs`, `cone.rs`). A model is tested by its render block's box, or by [`ModelInstance::m_BoundingBox`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/graphics_engine::model_instance::ModelInstance##field-m_BoundingBox) where the block has none, as those of characters, cars, and windows do not. What has no usable box is drawn, which is most of what a view costs ([performance.md](../performance/performance.md#the-scopes-view)). The same filter leaves out the player's body and what the player carries.

Two limits follow from sharing the lists:

- A view shows only what the eyes' frame holds. A camera that looks away from the eyes' field, such as a rear-view camera, finds nothing there, and needs the engine's culling widened to its field first. That is not built.
- The level of detail is the one chosen for the eyes, which a magnified view would show coarse. While a view is magnified, the models inside its field are chosen as if nearer by the zoom (`crates/jc3vr-render/src/hooks/graphics_engine/scene/view_detail.rs`). The eyes draw those few models finer too.

A view leaves out the passes that are laid out for the eyes, keep a history of them, or draw into targets the engine does not scale (`passes.rs`). So it has no ambient occlusion, screen-space reflections, volumetric fog, bloom, or order-independent foliage, and its skin is lit without the subsurface blur (`skin.rs`), which makes it slightly brighter than in the eyes. It has no temporal anti-aliasing either: the picture is drawn larger than it is shown and averaged down.

## Switches and checks

`views.enabled` turns every view off, and `views.filter` turns the shortened lists off, which draws the eyes' whole lists. The test view (`views.test`) looks straight ahead from between the eyes, and logs its cost and each pass's kept models. All are in the debug UI under Rendering, and the numbers are in the `views` table of `data/render/render.toml`.

The harness turns the test view on with `extra_view` in a comparison's variant or a benchmark's, and the snapshot's `view` plane holds the picture. `extra_view_capital.toml` compares the eyes with and without the view, and `extra_view_image_capital.toml` saves the view beside the eyes.
