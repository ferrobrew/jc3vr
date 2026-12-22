# Floating HUD in VR

The flat game draws its HUD straight onto the final image ([engine/rendering/ui-rendering.md](../engine/rendering/ui-rendering.md)), which in VR would pin it to the screen plane at infinity. The mod renders the HUD into its own texture and draws it as a damped quad in front of the head; world-anchored markers are reprojected, and parts that describe one world object get their own depths. The code is `crates/jc3vr-hud/src/hud/`, with the UI detours in `crates/jc3vr-hud/src/hooks/ui/`; the settings are `hud` (`hud::config`) and the tuning is in `data/hud/` (`panel.toml`, `hand_anchored.toml`, `world_markers.toml`, `pointer.toml`, and `summary_rows.toml`) and `data/ui/panel.toml`.

## Presentation

The panel is drawn into each eye's scene at [`RenderEngine::PostDraw`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/graphics_engine::render_engine::RenderEngine##func-PostDraw), not as an OpenXR quad layer, so it shows in the desktop preview and shares the scene's depth, at the cost of slightly softer text.

The one exception is full-screen UI with no world behind it, which is held in the room as a quad layer ([The room panel](#the-room-panel)).

## The room panel

The boot, the legal screen, and every load show full-screen UI with nothing behind it. The game owns its camera through a load, so a panel drawn into the eye images follows that camera and sticks to the face, and it updates only as often as the game renders, which through a load is every third display refresh. So while no world ticks behind the UI (`hud::room`), the HUD asks the VR runtime to show the panel as an `XrCompositionLayerQuad` in the LOCAL space ([vr-runtime.md](vr-runtime.md#the-room-panel)). The runtime composites the quad at the display's rate from the latest head pose and keeps it through a frame the game misses, and the headset sees black behind it, since no projection layer is submitted.

No world ticks in the boot ([`GameState::E_GAME_INSTALL`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/game::GameState##variant-E_GAME_INSTALL), `E_GAME_INIT`, and `E_GAME_STARTUP`), in [`E_GAME_LOAD`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/game::GameState##variant-E_GAME_LOAD), or in [`E_GAME_FRONTEND`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/game::GameState##variant-E_GAME_FRONTEND) until its state machine reaches [`MAIN_MENU`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/game::GameStateFrontendSubState##variant-MAIN_MENU) (`hooks::camera::world_ticks`). The main menu stands over the loaded world from there until the game starts ([`DONE`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/game::GameStateFrontendSubState##variant-DONE)). The game state and the frontend's step are logged when they change, from the two non-play states' ticks and from each rendered frame, and noted in the tracking recording.

The main menu's first frames cut the camera through other viewpoints (the front end's own scene, then Rico's head) before it settles, so when the world first ticks behind the frontend the UI stays in the room until the camera has gone `room_panel.menu_settle_s` without a cut, for at most `room_panel.menu_settle_max_s` (`hud::room::MenuSettle`). A cut is a step of the render camera faster than `room_panel.menu_cut_deg_per_s` or `room_panel.menu_cut_mps`. The world then appears already settled, and the floating panel latches in front of it rather than at the angle of a passing viewpoint. The hold runs once each time the frontend's world starts ticking, and its end logs `hud: the main menu's camera settled` (or that it did not settle within the hold) with the time held and the cuts seen.

The end of a load in play has the opposite edge. Leaving the load state arms the loading screen's timed close ([`LoadUI`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/ui::load_ui::LoadUI), [ui-rendering.md](../engine/rendering/ui-rendering.md#the-loading-screens-close)), so the game draws the loading movie into the UI for a moment after the world is back. While that closing loading screen is up in play, the floating panel draws nothing (`hud::room::held_off_for_load`), for at most `room_panel.load_hold_max_s`, so the movie is dropped the moment play starts, with no fade, and the HUD follows once the screen is gone. A loading screen the mission system holds in play has no timed close and is shown as before. The hold logs `hud: the loading screen is still drawn in play` and `hud: the loading screen is gone` with the time held, or `hud: the loading screen did not close within the hold` when it runs out; the panel then comes back over whatever the game still draws, and is not held off again until that screen has gone.

The panel is placed once, level with the head at `hud.distance` along its heading, and held in the tracking space. It fades in from dark when it first appears. It moves only after the gaze has stayed beyond `room_panel.replace_angle_deg` of its centre for `room_panel.replace_after_s`, and then behind a fade (`room_panel.fade_s` each way): out, the move to the head's heading while dark, and back in. The quad's image is the HUD texture, capped at `room_panel.texture_width_px` across. The same panel is drawn into the eye images through each eye's located view, so the recording and the desktop mirror show what the headset shows, and the controller pointer has no panel while it is held. `hud.room_panel` turns the room panel off, which returns the full-screen UI to the eye images.

## The pause menu's dim

The pause movie darkens the scene behind its lists and, more heavily, behind a message box, with scrims that are part of the movie and so reach only the panel's rectangle ([pause-menu.md](pause-menu.md#the-bars-and-the-dim)). The pause menu's runtime holds them off the panel and publishes what they ask for to `hud::screen_dim`, which `hud::draw_quad` draws as a full-eye blend of each layer's colour and opacity, in the movie's order, under everything else the HUD draws over the eye. Under the single-pass collapse each eye's half gets its own blend. The scene is dimmed as the flat game dims its screen, the panel stays at full brightness above it, and the clean view hides the dim with the panel. A dim the menu does not renew within `screen_dim.stale_ms` is dropped.

## Redirecting the HUD into the mod's texture

The UI manager renders Scaleform through [`UIManager::m_RenderBuffer`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/ui::ui_manager::UIManager##field-m_RenderBuffer), which [`UIManager::InitPlatformRT`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/ui::ui_manager::UIManager##func-InitPlatformRT) builds over the engine's surface at startup and on every device or resolution reset. [`RenderTargetData::UpdateData`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/ui::ui_manager::RenderTargetData##func-UpdateData) swaps the buffer's views and refcounts them itself, so it is safe to call from outside.

The redirect (`hud/binding.rs`) creates the HUD texture, sizes the movie's render rectangle, cached viewport, and movie viewport to it, re-runs `InitPlatformRT`, and calls `UpdateData` to point the buffer at the texture. It installs lazily, so a late injection works, and re-applies after a reset. Its maintenance runs before the main [`UIManager::StartRender`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/ui::ui_manager::UIManager##vfunc-StartRender) queues its worker, under the UI-deferred lock and then the graphics context lock. Turning `hud.redirect` off, or unloading, re-runs `InitPlatformRT` so the UI never renders into a freed texture.

Off the engine's working surface, the HUD drops out of the scene composite with no further patch. Before `PostDraw` samples the texture it calls [`UIManager::SyncRender`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/ui::ui_manager::UIManager##vfunc-SyncRender) and [`UIManager::Submit`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/ui::ui_manager::UIManager##vfunc-Submit) outside both locks, and only while the redirect is applied. The tracked world therefore stays visible behind full-screen UI.

## Comfort: lazy follow

The panel's position is the live head position; its orientation eases toward the head's with a critically damped slerp (halflife `panel.follow_rotation_halflife_s`), roll included. A rigid lock amplifies tremor and a world lock slides out of view; the damped follow has no deadzone, so the panel never rests off the gaze.

The follow starts from its first target, not from the identity. A step of the target faster than `panel.follow_snap_deg_per_s` is a camera cut, not a turn of the head: a respawn, the end of a fast travel, or a recenter. The panel then holds still and fades out (`panel.follow_cut_fade_s` each way), takes the target while dark, and fades back in, so it never swings across the view. The follow also starts afresh behind a fade when the in-game menu that latched the panel closes.

`HudMode` (from `current_mode`) picks the aspect: the gameplay HUD at `panel.hud_aspect`, or full-screen UI (movies, loading screens, menus) at `MOVIE_ASPECT`. An open in-game pause menu or map, and the frontend's main menu over the loaded world, latch the panel in place (`menu_world_lock`) so the head can look around it. Every change of how the panel is placed (following, latched, or held in the room) is logged on the `hud` target and noted in the tracking recording. In a vehicle the gameplay panel eases to `panel.depth_shift.near_distance_m` (`hud/depth.rs`).

## Stereo depth

The panel's world-space corners are computed once per frame on eye 0 and both eyes project them through their own view-projection, giving correct disparity at a finite depth; computing corners per eye would cancel the world transform and collapse the panel to infinity. The panel keeps a constant apparent size, so `hud.distance` changes depth without resizing it; `hud.panel_scale` sets the size (`hud::panel_height`).

## World-to-screen: split the HUD

The static HUD lags with the panel, which is correct, but world-anchored markers mean a direction, so they are reprojected. [`UIManager::Get2DInfo`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/ui::ui_manager::UIManager##func-Get2DInfo) takes the view-projection as a parameter and forwards it to [`Convert3DCoords`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/ui::ui_manager::UIManager##func-Convert3DCoords) ([ui-rendering.md](../engine/rendering/ui-rendering.md#points-of-interest)); its detour substitutes the panel's matrix and camera transform (`hud::compute_panel_vp`), and sets [`UIManager::m_CachedViewportRatio`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/ui::ui_manager::UIManager##field-m_CachedViewportRatio) to the panel's aspect for the call only. The grapple reticle projects through [`UIManager::Convert3DCoordsDefault`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/ui::ui_manager::UIManager##func-Convert3DCoordsDefault), called only from [`HUDUI::UpdateGrappleReticle`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/ui::hud_ui::HUDUI##func-UpdateGrappleReticle); a separate detour reprojects it and records the aim depth.

On-screen point-of-interest markers leave the panel as billboards at their world points, keeping their angular size. On-screen is judged against the headset's field of view, not the panel's, so markers outside it stay edge arrows on the panel. Each sits on the nearest visible surface along its line of sight, so it never reads as farther than a wall it shows through.

## HUD depth

The atlas (`hud.atlas.enabled`, the pause menu's `HUD ON THE HANDS`) is the only depth path: Scaleform has already composited overlapping clips into the one texture, so the atlas moves the parts that describe one world object into cells of their own before the capture and draws each on its own quad. The mechanics are in [ui-decoupling.md](rendering/ui-decoupling.md#the-atlas-as-built).

The rule: an element tied to one world object gets depth (at the object, on the hands or body, or at the aim depth); a general element stays on the panel; a mixed group is split per child.

- World markers: a cell each, at the surface they label.
- Ammunition: the mod's own counter over each gun in a hand (`hud::anchored::hand_ammo`), set like the game's readout so it reads as part of the game: the magazine in large bold figures over the reserve, smaller and a step dimmer, in Libre Franklin, an open revival of the Franklin Gothic the game's HUD uses, with a soft dark halo and no backing. The magazine is red while it is empty or out. The game's readout is not drawn, so with the atlas or redirect off there is none.
- Under the controller scheme: the tether readout above the off-hand's forearm (above the grapple device as it is drawn, eased in the head's frame so it rides with the body at any speed), the [weapon wheel](weapon-selector.md)'s cross at the steering hand, and a health bar on the off-hand's inner wrist over the game's heat and grenade readouts (the game's health vignette is suppressed).
- The reticles and hit marker: one cell at the aim depth. Under the controller scheme the hand-aimed reticles are hidden in favour of the world-space gun dot or laser, so the cell shows for the gamepad and for head-aimed driver and mounted weapons.
- The grab hint ([grip.md](input/grip.md#the-grab-hint)) toward the lower corner of the view on its slot's side, at the panel's distance, since its object is on the body, out of view, and the hands rest near the slots; the markers on let-go weapons at their world points ([two-handed-inventory.md](input/two-handed-inventory.md#markers-on-the-weapons-let-go-of)).
- Everything else stays on the panel: centre notices, directional damage indicators (they carry only a direction), objectives, timers, notifications, the chaos feed, edge arrows, subtitles, and the skip prompt.

The full-screen overlay clips (drowning tint, damage flash, low-health paint, sniper scope) are held invisible ahead of every capture (`hud::scaleform`).

The aim depth (`hud/aim.rs`) comes from the first default-matrix projection of each game frame only, so later projections that frame (the wire's attach point, the grip-radius sample) are ignored. It is smoothed (`aim.halflife_s`) and eases to `aim.rest_distance_m` after `aim.stale_after_s` without a target. Earlier approaches are in [the post-mortem](../issues/08-14-hud-overlays-and-depth.md#constraints-established).

## The interactive egui debug panel

While an OpenXR session runs, the [debug UI](debug-ui.md) renders into a floating panel of its own (`hud/egui_panel/`), with its own target, placement, and corners. egui is tessellated once per frame into the panel texture, which both eyes and the desktop mirror draw. `hud.egui_panel.enabled` is off at every launch and not saved; F8 or the controller chord (left stick click held, right B pressed) toggles it ([debug-ui.md](debug-ui.md#input-ownership)).

### Where the debug panel lives

The panel's pose is held in the cockpit frame, the tracked space the head and controllers are reported in (`hud/egui_panel/slot.rs`), so it rides along with Rico like a window in a runtime's dashboard. It reaches the world through `cockpit::CockpitTransform` with the render-time head (`pointer::rendered_camera`), so it does not swim at speed ([render-time-anchoring.md](rendering/render-time-anchoring.md)) and agrees with the controller rays.

It is first placed in front of the head at `egui_panel.summon_distance_m`, facing it without roll, and comes back where it was left unless that is now behind the head, in which case it is placed in front again; `Recall panel` and a recenter do the same.

A hand grabs it by gripping with its aim ray on the panel (`crates/jc3vr-gameplay/src/controllers/bindings/pointer/egui_grab.rs`); the grip counts only after a released sample, one hand holds at a time, and the held panel follows the hand rigidly. That hand's stick pushes and pulls it along the ray (`egui_panel.push_rate_per_s`, within `egui_panel.min_distance_m` and `egui_panel.max_push_depth_m`).

### Pointing with the controllers

Either controller points at the panel (`pointer/egui_controller/mod.rs`): the input tick intersects each aim ray with the corners the panel published. The pointing hand's trigger is the primary button, its upper face button the secondary, and its stick the wheel. The pointer passes between hands on a trigger pull, never mid-press. A press clicks only after a released sample and only if it begins on the panel.

Every controller pointer (the panel's, the game UI's, and the map's) has an aim hold (`pointer/aim_hold.rs`): a light pull past `pointer.aim_hold.pin_press` pins the cursor, and only a full pull past `pointer.aim_hold.click_press` presses at the pinned point. A held press stays a click until it leaves `pointer.click_slop`, so tremor never turns it into a drag.

The desktop mouse and the controller are arbitrated by activity (a resting controller's jitter under `egui_panel.controller_move_uv` does not count), and ownership changes only while no button is held. While the panel is enabled the bindings idle and the game-UI pointer is cancelled, so the trigger neither fires a weapon nor clicks a menu behind it.

## The clean view

The clean view (`director.clean_view.on`, `crates/jc3vr-core/src/clean_view.rs`) hides the mod's overlays without changing their settings. At the `Desktop` scope it hides the flat egui overlay from the desktop window; at `Everything` it also hides the floating HUD, the debug panel, and the in-world overlays. F4 toggles it. Neither value is saved: it starts on at `Desktop`, so the desktop overlay starts hidden and a launch never hides the HUD.

## Controller pointing in the game UI

While a menu action set is active, the game's Scaleform UI takes the dominant controller's aim ray as its mouse (`crates/jc3vr-gameplay/src/controllers/bindings/pointer/`, `hud/pointer/`, `hooks/ui/mouse.rs`), following `hud.redirect`. The trigger arms only after a released sample, so a trigger held across a mode change or focus loss never clicks. While the pointer shows, its trigger is the pointer's alone; the other hand's trigger still turns pages.

One router picks the source for each delivery through [`UIManager::SendMouseEvents`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/ui::ui_manager::UIManager##func-SendMouseEvents). Every cancellation releases a held button off the movie, which Scaleform treats as a release outside, so a cancelled press does nothing. [`UIManager::PreUpdate`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/ui::ui_manager::UIManager##func-PreUpdate) is the frame's input boundary: its detour prepares one controller sample for the map and the delivery, committed only when each consumer runs. [`UIManager::m_IsUsingGamepad`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/ui::ui_manager::UIManager##field-m_IsUsingGamepad) stays set under the controller scheme.

### The native map

The map ([`CommMapUI`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/ui::comm_map_ui::CommMapUI)) reads the mouse only in its mouse branch, chosen by `m_IsUsingGamepad` ([engine/gameplay/input.md](../engine/gameplay/input.md#the-maps-cursor-and-selection)). While the controller drives it, the mod (`crates/jc3vr-hud/src/controllers/map/`) clears that flag around [`CommMapUI::OnManageInput`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/ui::comm_map_ui::CommMapUI##func-OnManageInput) and [`CommMapUI::Update`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/ui::comm_map_ui::CommMapUI##func-Update), restoring one saved value, and answers [`InputActionMap::GetActionEffector`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/input::input_action_map::InputActionMap##func-GetActionEffector) with mouse and zoom effectors it owns, writing no physical slot. The cursor comes from the controller through the [`UIManager::GetMovieSpaceMouseCursor`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/ui::ui_manager::UIManager##func-GetMovieSpaceMouseCursor) detour.

The trigger is the primary button. The map turns a press into a drag after a few stage pixels, which tremor exceeds, so its cursor is held at the press point within `map.click_slop_uv`. A (`GUI_OK`) is reported as a right click, because the mouse branch would otherwise open the context menu at the last mouse selection rather than the cursor. `map_zoom` steps the zoom; the controller pans by dragging.

Unchecked in the headset: menu behaviour in gamepad mode, movie replacement, the map route end to end, and the map slop against real trigger pulls.
