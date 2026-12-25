# Visibility culling in VR

The engine culls against the centre camera, a symmetric frustum narrower than the two eyes' off-axis frusta combined, so geometry an eye sees past its edge is culled for both eyes, showing as black voids and pop-in at each eye's outer edge. The mod widens each of the engine's cull frusta to the binocular union and leaves the render projections alone. Every widen is VR-only: on flatscreen no union projection is published and each hook passes through.

The engine has several visibility gates against three cameras: the occluder manager's cull camera, the camera manager's active camera, and the landscape system's terrain camera ([model-culling.md](../../engine/rendering/model-culling.md), and [terrain.md](../../engine/rendering/terrain.md) for terrain). The hooks are in `crates/jc3vr-render/src/hooks/graphics_engine/scene/culling.rs` and `scene/terrain_cull.rs`, and the union projection in `crates/jc3vr-view/src/vr/frame.rs`. The tuning is the view tuning's `frame.cull_fov_padding` and the render tuning's `culling.size_cull_fov_deg` and `culling.spawn_budget_scale` ([tuning.md](../tuning.md)).

The hooks take their projection from `world_view::cull_projection`, which answers with the union below or, while an extra view has the world, with what that view sees ([extra-views.md](../rendering/extra-views.md#the-world-of-a-frame)).

## The union projection

`begin_render_frame` builds one cull projection per VR frame and publishes it through `cull_projection_standard()`: the outermost tangent of the two eyes on each side, scaled outward by the padding, plus a margin of half the IPD over the near plane, with each half-angle clamped short of a degenerate frustum. The padding covers motion, since the engine culls at one interpolated pose and fast flight would otherwise pop geometry in at the edges; it applies vertically too.

## The scene cull

The broad-phase BFBC cull that terrain, models, streaming, and AO volumes share ([model-culling.md](../../engine/rendering/model-culling.md#1-instance-level-bfbc-cull-build-phase)) builds its frustum in [`OccluderCollectionManager::GetBFBCFrustumParamsForCameraAndTime`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/graphics_engine::graphics_engine::OccluderCollectionManager##func-GetBFBCFrustumParamsForCameraAndTime). The `get_bfbc_frustum_params` detour recognises the manager's own cull camera by address ([`OccluderCollectionManager::CULLING_CAMERA_OFFSET`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/graphics_engine::graphics_engine::OccluderCollectionManager::CULLING_CAMERA_OFFSET)) and writes the union over its `m_ProjectionF`. The write is not restored: the cull camera is the manager's per-frame copy, and the write is idempotent when parallel cull jobs re-enter. Two more main-view corrections ride on it:

- `culling.size_cull_fov_deg` sets the cull camera's `m_FOVT1`. BFBC's size cull scales by the field of view, and VR's camera context field of view is far wider than flatscreen's, so without this it drops small and distant geometry and vehicle parts. Only the size and AO-volume culls read it.
- [`BFBCFrustumCullParameters::m_FrustumCount`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/graphics_engine::bfbc::BFBCFrustumCullParameters##field-m_FrustumCount) is cut to the camera frustum alone, dropping the occluder frustums, because software occlusion casts silhouettes from the centre viewpoint and an offset eye sees past an occluder's edge. The cost is overdraw. The write is skipped if the count is out of range, which would mean the layout does not match.

## The spawn and character-occlusion frusta

`CSpawnSystem::Update` and the character-occlusion pass build their frusta from the active camera ([model-culling.md](../../engine/rendering/model-culling.md#related-spawn-visibility)), so the same detour writes the union over the active camera's projection for the duration of the call and restores it. The spawn system's "do not (de)spawn while visible" gate then covers both eyes. Under the wider view, an exceeded spawn budget despawns objects in front of the player, so `spawn_system_update` scales every budget once, on the first `Update`, through the patcher, which reverts on uninject.

## The per-render-block frustum cull

`CModelInstance::AddToRender` re-culls each render block against the active camera's frustum planes ([model-culling.md](../../engine/rendering/model-culling.md#2-per-render-block-frustum-cull-draw-list-build)), which pops large buildings out at the edges. The `camera_update_frustum` detour calls `Camera::UpdateFrustum` a second time, through the trampoline, for the active camera with `m_ViewProjection` set to `m_View * union`, then restores it, so only the planes widen. The same planes gate the instance fade, road meshes, and far lights, which therefore fade normally at the view edge instead of hiding.

## Terrain

Terrain patches are selected against [`STerrainPatchSystem::m_TerrainCamera`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/graphics_engine::render_engine::STerrainPatchSystem##field-m_TerrainCamera), a per-frame copy of the active camera, so after [`TerrainPatchSystemUpdate`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/module/graphics_engine::render_engine##func-TerrainPatchSystemUpdate) refreshes it, the `terrain_patch_system_update` detour writes the union onto it and rebuilds its view-projection and planes, every frame. The tessellated terrain also discards patches in its hull shader ([terrain.md](../../engine/rendering/terrain.md#the-hulls-discards)); in stereo, `terrain_patch_setup_constant_buffers` clears both enable flags around the bake, and the patch system's hulls, which test regardless of the flag, get a both-eyes frustum under single-pass ("The terrain hull cull" in [single-pass-per-eye-inputs.md](single-pass-per-eye-inputs.md)).

The detail rock skin allocates from fixed GPU buffers sized for the flatscreen view, and overflowing tiles render black ([terrain.md](../../engine/rendering/terrain.md#the-detail-skin)). At the first frame after injection, `scene::terrain` scales the buffer sizes by `terrain.detail_budget_scale` and re-creates the two terrain setup types.

## The water boxes

The still waters that are not the sea are culled apart, in [`WaterBoxAddToRenderBFBC`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/module/water_patch_manager##func-WaterBoxAddToRenderBFBC), which builds its own frustum from the active camera. The `water_box_add_to_render` detour (`scene/shared_cull.rs`) runs the same cull with the union.

## The cameras of other views

An extra view can look where neither eye does ([extra-views.md](../rendering/extra-views.md#the-world-of-a-frame)). The picks above come down to two questions, and the detours in `scene/shared_cull.rs` answer yes to both for whatever such a view's camera sees too (`crates/jc3vr-render/src/views/shared.rs`):

- **Whether one box is in the active camera's field**, [`Camera::IsBoxVisible`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/camera::camera::Camera##func-IsBoxVisible). A box that fails is tested against the other cameras' fields.
- **Which boxes of a cull world are in a frustum**, [`BFBCProcess`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/module/graphics_engine::bfbc##func-BFBCProcess). Its frustums narrow one another, so a second camera cannot be a second frustum. The test runs again for each other camera over the boxes culled so far ([`BFBCProcessFrustumCull`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/module/graphics_engine::bfbc##func-BFBCProcessFrustumCull)), and a box any of them sees is put back.

A cull runs on worker threads, some time after its parameters were handed out. So the other cameras' frustums travel in the parameters themselves, in the last of the places for occluders, with a sum of the camera's own frustum beside them: a stack buffer that a marked copy once stood in is then not taken for marked. The parameters are marked where the main cull camera's and the active camera's are built, so shadows, reflections, and the enemies' sight are not touched. `BFBCProcess` takes the mark off again for the two worlds of models, since each view finds its own.

Two more things follow the camera:

- **The casters of the sun's shadows.** A cascade drops the casters whose shadows the active camera cannot see ([lighting-shadow-pipeline.md](../../engine/rendering/lighting-shadow-pipeline.md#36-the-casters-of-a-cascade)). While there is another camera, the `generate_planes` detour leaves a cascade the sides of its own box alone. The cascades stay fitted to the eyes; each covers the ground around the player as well as before him.
- **What compute shaders pick.** The near ground's detail and the plants are picked again for the view ([extra-views.md](../rendering/extra-views.md#the-world-of-a-frame)). Its passes take their frustum planes from the view's camera (`set_render_context_frustum`), and the plants' update has its planes overwritten between the engine's upload and the dispatch (`veg_update_setup_per_frame_data`).

The game asks the same questions for its own ends: whether an enemy or a mission's character is on the screen, and whether a place is out of sight and so free to spawn something in or remove it from. The answers count the other cameras too, so nothing appears or vanishes in a monitor's picture.

What only another camera sees is in the eyes' lists too. The blocks of the ground and the plants have no box to test it by, and the GPU drops them.

## Level of detail

The game chooses each model's level of detail from its distance and the active camera's [`Camera::m_FOVFactor`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/camera::camera::Camera##field-m_FOVFactor) ([model-culling.md](../../engine/rendering/model-culling.md#level-of-detail)). The mod tells the game that the camera's field of view is the headset's, which gives a factor less than half the flat game's, so static models and characters would change level at about 47% of the flat game's distance. A headset spreads its pixels about as densely as a monitor, so nothing makes up for that.

`camera_update_render` therefore raises the factor after the engine's own update (`crates/jc3vr-view/src/hooks/camera/detail.rs`) to that of the view tuning's `camera.lod_fov_deg`, never below the engine's own. The switch is `camera.full_detail_distance`, under Head and view in the debug UI. What it costs is in [performance.md](../performance/performance.md#detail-distance).

Every widen changes visibility only. The sun-shadow cascade fit is widened separately ([lighting-shadow-vr-interactions.md](lighting-shadow-vr-interactions.md#the-shadow-lookups-anchor)).
