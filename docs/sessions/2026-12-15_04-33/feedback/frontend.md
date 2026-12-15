# Loading, the frontend, and the HUD: 15 December 04:33 feedback analysis

Written from the take (`sessions/2026-12-15_04-33-48_081/recordings/2026-12-15_04-33-49_231/`) and the code at 2124a6e29; file and line references are to that commit. Times are the take's `t`, the Rerun `recording` seconds: `t` is the UTC log time minus 03:33:57.113, and the video time is `t` + 6.149 s, so the video starts at `t` −6.149. Before `t` 0 only the video, `frames.jsonl`, and the session log have data. Head angles are from `frames.jsonl`'s located views (the mean of both eyes, in LOCAL space). Scratch scripts and frames were kept under `/tmp/jc3vr-analysis/frontend/` and are not committed.

## Summary

| Item | Verdict |
|---|---|
| −6 s: frame drops while loading | Confirmed, and the cadence is mostly the game's. After the session went visible, the boot had frames of 232, 178, 89, and 65 ms (`t` −6.66 to −5.95). The load then ran at a steady 25 fps, every third 75 Hz refresh, from `t` −5.8 to 0, and so did the respawn load at `t` 481.8 to 485.3. The mod's share of a loading frame is about 1.7 ms. The mod draws the loading panel into the projection layer, so each frame the game drops is a panel frame dropped. Fix: present full-screen UI that has no world behind it as an OpenXR quad layer locked to the room, which the runtime composites at the display's rate through the game's stalls |
| Until the main menu, the UI follows the head | Confirmed, and it is worse than following: at boot the panel and the black world are both locked to the face. No gameplay frame has captured a loading base, so the render camera is the game's own and the panel follows that camera instead of the headset. Fix: the same room-locked quad layer. It reverses the 14 November request (a413c461), so it is a question below |
| −2.5 s: the swing | Confirmed at `t` −3.1 to −2.4. The panel leaves the view to the right and swings back through it with roll. The game's camera cut from the legal screen to the load, and the follow, a 0.2 s half-life slerp with no snap, chased the cut. Fix: the quad layer removes the cause. The follow should also snap behind a fade on any step faster than a head can turn |
| 3.5 s: inverted head movement in the main menu, and third person | Confirmed: the whole view is locked to the face. Frames from `t` 3.40 to 4.78 are identical while the head yaws 10 degrees and pitches 45, and an image that turns with the head reads as a camera turning against it. The view has been third person since a411502c0 (16 July 2026, issue #27), which stopped the camera hooks outside `E_GAME_RUN`. The main menu is `E_GAME_FRONTEND` with the world loaded. Fix: place the camera from Rico's head anchor while the world ticks behind the main menu |
| 914.2 and 920.85: the menu's bars and darkening (frontend side) | 914.2 is the in-game pause menu's main-menu list (`E_GAME_RUN`, static background, latched panel). The last decodable frame (`t` ≈ 920.4) shows its CONFIRM box, and the video ends before 920.85. The bars and the dims are the pause movie's own clips, so they draw inside the 16:9 panel only. Fix: hide those clips and draw their dim across the whole eye. The clip names need looking up in `pause.gfx` |
| Is the ammo display's placement or font tweakable through TOML? | Placement and size, partly: `data/hud/hand_anchored.toml`, `[anchored.ammo]` (`gun_clearance_m`, `clearance_m`, `width_m`) and the `[anchored]` sight fade keys, all reloaded live. The font face, its size in texels, the texture size, the colours, the text format, the anchor point along the gun, and the counter's orientation are code only |

## −6 s: frame drops while loading

### What happened

`frames.jsonl` starts at `t` −7.77. The OpenXR session went visible at `t` −7.37 (`session state -> VISIBLE`, 03:33:49.747). The frame intervals (wall clock, confirmed by the predicted display times):

| `t` | Frame | What the log has at that time |
|---|---|---|
| −7.32 | 400 ms | Before the session was visible, so the player did not see it. The single-pass shader re-creation ran from 03:33:49.394 to .747 (353 ms) inside this frame |
| −6.66 | 232 ms | Nothing |
| −6.40 | 178 ms | Nothing |
| −6.28 | 89 ms | The recorder's eye views settled and its encoder opened (`t` −6.26 to −6.18) |
| −5.95 | 65 ms | `body estimator: running on the game's device` |
| −5.83 | | `inventory: the frontend is resetting the game's systems` ([`GameStateFrontend::ResetSystems`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/game::GameStateFrontend##func-ResetSystems)). From here to `t` 0.44 the game clock (`game_run_time_us`) does not advance |
| −5.8 to 0 | 40 ms | 12 or 13 frames each half second, three 13.33 ms refreshes apiece, with an occasional 53 or 67 ms |
| 0.1 to 0.63 | 108, 75, 70, 76, and 108 ms | The world coming up (tracking starts, then the skeleton and the hand bodies) |
| 3.21 | 92 ms | The main menu's first world frame. The single-pass instancing twins and the per-eye passes engaged at `t` 3.20 |
| 0.7 on | 13.3 ms | 75 fps |

The frame-loop health line for `t` −7.7 to −2.7 counts 104 frames at a mean of 48.2 ms: none at one display period, 5 at two, and 98 at three or more, with `xrWaitFrame` waiting 7.1 ms on average. The game thread's frame therefore took about 33 to 40 ms and missed the two-period deadline. The perf window for `t` −7.9 to 2.4 splits the game thread's frame into `mod` 1.66 ms, `engine` 20.76 ms, and `wait` 9.90 ms on average, with `sim_head` 14.94 ms mean (92.5 ms max) and `engine_update` 399 ms max. It also has `vr_swapchain_wait` at 188.8 ms max and `submit` at 177.8 ms max, and nothing records which frames those were.

The later load is the same. The respawn at `t` 481.8 to 485.3 ran at 24 to 26 fps, every frame 40 to 42 ms apart. The game clock stood still from 481.8 to 483.0, and the body's hand-over case read `not in gameplay` from 483.4 to 485.3.

The video starts at `t` −6.149, after the worst of the boot stalls. It shows the 25 fps stretch.

### Root cause

The cadence belongs to the game. Through a load the frontend's and the load state's ticks ([`GameStateFrontend::Update`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/game::GameStateFrontend##func-Update), [`GameStateLoad::Update`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/game::GameStateLoad##func-Update)) run on the game thread inside the frame, and the time goes to the engine (`sim_head`), not to the mod. Whether those ticks run to a deliberate time budget is not established; it needs `GameStateLoad::Update` and the frontend's load sub-states reverse-engineered (their layouts are unmapped).

What the mod controls is how a loading screen reaches the headset. The frame loop submits a single projection layer per game frame (`crates/jc3vr-view/src/vr/frame_loop.rs:624-656`), and the floating panel is drawn into the eye images at `RenderEngine::PostDraw` (`crates/jc3vr-hud/src/hud/mod.rs:305`; docs/mod/hud.md, "Presentation"). The panel therefore updates only as often as the game renders. Through a stall the runtime has nothing to show but the last projection, and at boot that image is locked to the face (next section). The take cannot show whether Monado reprojects the held projection layer in this setup. Either way a projection layer at 25 fps cannot be as steady as a layer the runtime composites itself.

Medium confidence for the stalls at `t` −6.66 and −6.40: nothing in the log or the perf window says whose they were.

### Fix

Present full-screen UI that has no world behind it as an `XrCompositionLayerQuad` in the session's layer space (LOCAL), locked to the room. That covers the boot, `E_GAME_LOAD`, the frontend's load sub-states, and full-screen movies. The runtime composites a quad layer at the display's rate from the latest head pose, and it keeps the last submitted layers when the application misses frames. The panel then neither judders at 25 fps nor sticks to the face during a 200 ms stall: it stays where it is in the room. The text also gets sharper, since it is resampled once, not twice.

- A second swapchain at the HUD texture's size. Each game frame the redirected HUD texture is copied into it (the redirect already renders the movie into the mod's texture, `crates/jc3vr-hud/src/hud/binding.rs`).
- While no world is shown, the end of the frame submits the quad with no projection layer, so the headset sees black behind it. The frame loop is in the view crate and must not name the HUD crate, so the HUD registers the layer's source with the view crate, as the layering guard requires.
- The recording and the desktop mirror take the eye textures, so the panel keeps being drawn into them at the quad's pose for the capture. With no projection layer submitted, the headset never sees it twice.
- The quad's placement is in the next section.

Alternatives considered:

- A pump thread that keeps calling `xrWaitFrame`, `xrBeginFrame`, and `xrEndFrame` while the game thread stalls. OpenXR allows this with external synchronisation, and a static quad needs no Direct3D work to resubmit. But the runtime already holds the last frame's layers, so for a still, room-locked quad it adds nothing. It would matter only for content that must change during a stall, or on a runtime that fades out an application that stops submitting. Its cost is a second owner of the submit side (`crates/jc3vr-view/src/vr/submit.rs`) racing the game thread's next frame. Rejected for now.
- Making loading frames cheaper: the mod's share is 1.7 ms of 33 to 40, so there is nothing to gain from the mod's side. Shortening the game's own slice needs the reverse-engineering above.
- A cube or equirect layer (`XR_KHR_composition_layer_cube`, `XR_KHR_composition_layer_equirect2`) as a still environment behind the quad would give the room-locked panel a reference frame. It is only possible if the runtime offers the extension, and the log does not list them.

## Until the main menu, the UI follows the head

### What happened

From `t` −6.1 to 3.3 the legal screen and then the loading screen sit at the same pixels in each eye whenever the panel is settled. At `t` −4.80 the head is at −14.9 degrees of yaw and +5.1 of pitch, and at −4.26 at −6.1 and −15.9, yet the legal text is in the same place in both frames. The frames at −6.1, −5.5, −5.0, and −4.0 are likewise identical. Neither the panel nor the black world responds to the head: both are locked to the face, not following it lazily.

### Root cause

At boot no gameplay frame has run, so `LOADING_BASE` (`crates/jc3vr-view/src/hooks/camera/mod.rs:666`) is empty: it is captured only in gameplay (:402-412). So `vr_loading_view_active()` (:607-609) is false, and `setup_render_camera` leaves the render camera as the game set it (:155-160). The panel's "head" is that render camera: `draw_quad` takes `rendered_camera()`, published from the camera's `m_TransformF` (`crates/jc3vr-hud/src/hud/mod.rs:319-323`; `crates/jc3vr-view/src/hooks/camera/mod.rs:197-201`). Its lazy follow therefore tracks the game's still loading camera, and the headset shows both locked to the face.

After a gameplay frame, as in the respawn load at `t` 481.8, the render camera is head-tracked around the last gameplay viewpoint, and the panel follows the headset lazily on purpose. a413c461 (15 November) took the panel's world lock off loading screens because of the 14 November feedback at 582 s ("loading screens, unlike the game menus, should loosely follow your face, like the HUD, as they're the only thing you see (i.e. there is no reference frame)"). Check 9 of that session's next-session.md tested exactly that ("the loading panel follows the face"). This session's request reverses it.

Two docs no longer match the code. docs/mod/hud.md says loading screens follow the head lazily, but at boot they are locked to the face. docs/mod/body/head-and-body.md, "Gameplay and loading", still says the loading panel's world lock shares `vr_loading_view_active` with the head tracking, a link a413c461 removed.

### Fix

The room-locked quad layer above serves the boot and every later load alike, whatever the game's camera and whether or not a base exists. Place it level, at `hud.distance`, in front of the head's heading when the full-screen UI first appears, and hold it there.

To reconcile this with the 14 November request, re-place the panel only after the head has looked away from it by more than a set angle for a set time, and do it with a short fade out and back in at the new place, never a swing. The angle, the time, and the fade are tuning values in `data/hud/panel.toml`.

Alternative: keep the head-tracked render camera, freeze the panel during loads (the behaviour before a413c461), and seed a base at boot from the game camera's position and the headset's heading. It fixes the lock to the face, but the panel still drops frames with the game. Rejected as the main fix.

## −2.5 s: the panel resets with a swing

### What happened

Left-eye frames at 10 Hz:

- −3.5 to −3.2: the legal screen, steady.
- −3.1: gone, with a few pixels at the right edge.
- −3.0 to −2.9: the panel re-enters at the right edge, rolled.
- −2.8 to −2.7: left of centre, still rolled, crossfading to the loading screen.
- −2.6 to −2.4: settling.
- From −2.4: steady at the top centre.

The head turned about 14 degrees of yaw over the same 0.6 s, far too little to throw a following panel out of the view.

### Root cause

At boot the panel follows the game's render camera (above). When the frontend moved from the legal screen to the load, the game's camera changed orientation in one step. That is inferred: nothing records the camera's pose before `t` 0. `FollowState::update` (`crates/jc3vr-hud/src/hud/state/mod.rs:159-171`) slerps toward the new orientation with the 0.2 s half-life (`panel.follow_rotation_halflife_s`), roll included, and has no snap for a step that large, so the panel swung across the view in about 0.6 s. `FollowState` also starts at `Quat::IDENTITY` (:148-153), so the first panel frame after launch swings from identity as well.

### Fix

With the room-locked quad, the game's camera no longer places the panel, so its cuts cannot swing it. Independently, `FollowState` should treat a target step faster than a head can turn as a cut. Above a tuning threshold in degrees per second (`panel.follow_snap_deg_per_s` in `data/hud/panel.toml`), it should snap to the new target behind a short fade rather than slerp, and it should start from its first target rather than identity. Cuts happen in gameplay too (a respawn, the end of a fast travel, a recenter), so the snap is worth having apart from the quad.

## 3.5 s: the main menu turns against the head, in third person

### What happened

The main menu is up from `t` 3.28 (`controls summary: the mode changed, showing the summary heading=UI`) to 5.23, when the body's hand-over case leaves `not in gameplay`.

- The view is the game's menu camera over Rico leaning on a red car. The tracking's `view.camera.rendered` sits at (8261.04, 1486.56, −4287.18) with a constant orientation, 3.5 m from the head anchor `view.head_world` at (8258.17, 1486.84, −4285.23).
- The left-eye frames at `t` 3.40, 3.77, 4.02, 4.28, 4.53, and 4.78 are identical, scene and panel alike, while the head yaws −4.1, −10.4, then +0.2 degrees and pitches −8.9, +7.0, then −38.6.

The view is locked to the face. An image that does not move when the head turns appears to turn with the head, which reads as the camera turning the opposite way. Confidence that this is the "inversion": medium to high. The video cannot show the perception, but nothing in the code turns the camera against the head, and the camera is constant.

### Root cause

The main menu is the frontend state ([`GameState::E_GAME_FRONTEND`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/game::GameState##variant-E_GAME_FRONTEND)) with the world loaded behind it. In that sub-state `GameStateFrontend::Update` runs [`GameStateRun::Update`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/game::GameStateRun##func-Update), and the local player exists (the tracking has his skeleton from `t` 0.45).

The camera hooks act only in `E_GAME_RUN` (`jc3vr_core::hooks::in_gameplay`, `crates/jc3vr-core/src/hooks/mod.rs:21-24`):

- `camera_update_render` returns before placing the camera (`crates/jc3vr-view/src/hooks/camera/mod.rs:354-358`).
- `camera_tree_update_render_contexts` returns before patching the render contexts (:768).
- `game_camera_manager_get_camera_matrix` passes the engine's matrix through to the sim readers (:700).
- The character hooks stop driving the head (`crates/jc3vr-body/src/hooks/character/head.rs:125`).

The loading view would head-track the render copy, but it needs a gameplay base, which the boot does not have (:608). So the menu gets neither placement nor head tracking.

The history: before a411502c0 (16 July 2026, "fix(vr): keep head-tracking through fast-travel loads without soft-locking", closes #27), `camera_update_render` placed the camera from the head pose whenever `Character::GetLocalPlayerCharacter` returned a character, with no game-state gate (`git show a411502c0^:payload/src/hooks/camera.rs`, lines 279 to 305). The main menu was therefore first person from Rico's head, which is what the reviewer remembers. a411502c0 added `in_gameplay()` to all four camera paths and to the character hooks so that fast-travel loads would stop hanging. The main menu, also outside `E_GAME_RUN`, lost the camera with them. The later commits on these lines (`git log -G "in_gameplay\(\)"`) move, split, or extend the code without changing the gate.

The quit to the menu was not exercised in this take. After one, the render camera would be head-tracked around the last gameplay viewpoint, so the menu would show the world from where the player last stood, not the menu scene.

### Fix

- Widen the camera and head gates from `E_GAME_RUN` to "the world ticks": `E_GAME_RUN`, or `E_GAME_FRONTEND` on a tick where `GameStateRun::Update` runs. A detour on it marks the tick, and pyxis already binds it. `E_GAME_LOAD` and the frontend's load sub-states stay excluded, which keeps #27 fixed. In the main menu the world is already loaded, and the camera moves only the 3.5 m from the menu camera to Rico's head. That still has to be checked against the frontend's own streaming: boot to the menu, continue, start a new game, and quit to the menu and continue.
- Keep the body, the hands, and the bindings on `in_gameplay()`, so Rico keeps the menu's lean and the camera rides his head anchor. The anchor is already captured in the menu: the tracking's `head_world` is live there.
- World-lock the panel in the main menu by extending `menu_world_lock` (`crates/jc3vr-hud/src/hud/mod.rs:160-169`) to the same predicate.

Alternative: a head-tracked third-person view, seeding the loading base from the game's menu camera. It ends the lock to the face but not the third person the reviewer objects to. Keep it as the fallback if the first-person menu disturbs the frontend.

## 914.2 and 920.85: the menu's bars and darkening (frontend side)

### What happened

- At 914.2 the panel shows the in-game pause menu's main-menu list: RESUME GAME, START A NEW GAME, DOWNLOADABLE CONTENT, LINK SQUARE ENIX MEMBERSHIP, and EXIT TO WINDOWS.
- At about `t` 920.3 it shows the root list (RESUME GAME, OPTIONS, VR, MAIN MENU). In the last decodable frame, at about `t` 920.4, a CONFIRM box darkens the whole panel.
- The game is in `E_GAME_RUN`: no `not in gameplay` after `t` 485, and the controls summary's heading is `UI` from `t` 913.64.
- Black bars sit at the panel's top and bottom. Inside the panel the scene is dimmed; outside it the scene is not. The boot's front-end menu at 3.5 has the same bars.
- The video ends at about `t` 920.4, cut by the known crash before the container was finalised, and `frame_map.jsonl` stops at `t` 917.6. So 920.85 itself is not in the take, and the CONFIRM box is the likeliest "more significant darkening".

### Root cause

The menu is the pause movie (`ui/pause.gfx`, [`PauseUI`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/ui::pause_ui::PauseUI)) with [`UIManager::IsUsingStaticBackGround`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/ui::ui_manager::UIManager##func-IsUsingStaticBackGround) set. The HUD mode is therefore full-screen at 16:9 (`crates/jc3vr-hud/src/hud/mod.rs:118-133`), and the panel is latched in place (:160-169, :330). The bars and the dims are the movie's own clips: they move with the panel, and they are rendered into the HUD texture with everything else, so they cover the panel and nothing outside it. The flat game's full-screen static background and its blur belong to the rendering report (904.6).

### Fix

Hide the pause movie's bar clips and its backdrop and dim clips ahead of each capture, as `hud::scaleform` already does for the HUD movie's full-screen overlays. Read the dim clip's alpha each frame, since it fades in and out and the message box's dim is heavier. Draw that alpha as a black blend across the whole of each eye before the panel. The clip names are not in docs/engine/pause-menu.md. They need looking up with `tools/scaleform-gfx-examine` in `ui/pause.gfx`, and in `ui/shared_lib.gfx` for the message box `shared.msg.c_msgbox_base`. That is file inspection, not IDA work.

## Is the ammo display's placement or font tweakable through TOML?

Tweakable in `data/hud/hand_anchored.toml`. The file reloads live when it is saved (docs/mod/tuning.md, "Reading and hot reload"):

- `[anchored.ammo] gun_clearance_m` (0.04): the gap between the gun model's top and the counter.
- `[anchored.ammo] clearance_m` (0.10): the gap above the gun's origin when the gun's model box is unknown.
- `[anchored.ammo] width_m` (0.08): the counter's width. Its height follows the texture's 192:40 aspect, so this sets how large the text looks.
- `[anchored] sight_fade_s`, `sight_reach_m`, and `sight_cone_deg`: when the counter fades as the gun is raised to the eye.

Code only:

- Where along the gun it sits and which way it faces: centred over the middle of the model box's length and on its top, with the text on the gun's +X and +Y axes and no turn toward the eye (`crates/jc3vr-hud/src/hud/anchored/place.rs:10-56`).
- The font: Libre Franklin SemiBold (`crates/jc3vr-hud/src/hud/label.rs:96`), at 30 texels per em (`FONT_PX`, `crates/jc3vr-hud/src/hud/anchored/hand_ammo.rs:67`), on a 192 by 40 texel texture (`COUNT_TEXELS`, :20). So the text's sharpness is fixed, while `width_m` scales it.
- The colours (`palette::TEXT`, and `palette::ALERT` while the magazine is empty or out), the `magazine/reserve` format (:41), and the 9999 cap (:64).

The counter draws only with the HUD redirect and the atlas on, under the controller scheme. A fore-and-aft or sideways offset along the gun, or a lean toward the eye, would need new keys, for example an offset in the gun's frame under `[anchored.ammo]`. The font size in texels could also become a tuning value, but the face stays in code.

## Questions for the reviewer

1. Loading screens: locked to the room, as asked this session, or loosely following the face, as asked on 14 November (582 s) and built in a413c461? The proposal locks them to the room and re-places them with a fade after a sustained look away. Would a dim floor or horizon behind the panel change the answer?
2. The main menu: first person from Rico's head, in his lean against the car as before 16 July, or a head-tracked third-person view of the menu scene? The first is what was asked for and carries a small risk to the frontend's streaming. The second carries none but stays third person.

## Reviewer's answers

Given on 15 December, after the questions above.

- Loading screens: lock them to the room as a quad layer, and re-place them with a fade after a long look away.
- The main menu: first person from Rico's head.

## Logging gaps

The logs did not hold everything these items needed. Each gap below names what was missing and the event or field that would close it.

- Game-state changes. Nothing logs the change between `E_GAME_FRONTEND`, `E_GAME_LOAD`, and `E_GAME_RUN`. The boot load, the main menu, and the continue were placed from side effects (the body's hand-over case, the controls summary's heading). A `game state: <from> -> <to>` line, and the same event in the tracking recording, would close it. The frontend's sub-state (load, main menu) would follow once its layout is mapped.
- The panel's presentation. Nothing records the HUD mode, the placement (lazy follow, latched, or the loading view's head tracking), the panel's world pose, or a step in the follow's target. Telling a panel locked to the face from a following or latched one took the video and the head angles. These belong in the controller state's view record, with a line whenever the placement changes.
- Before the player exists. The tracking recording starts at `t` 0, when the local player appears, so for the boot load there are only the headset's views. The camera's pose, and thus the cut behind the swing at −3.1, is inferred. The fix is to start the camera and panel record with the session, or to add the rendered camera to `frames.jsonl`.
- The loading view's camera. `view.camera.rendered` holds the active camera, not the render copy the loading view head-tracks: through the respawn load at `t` 482.5 to 484.4 it stays constant. The record should be taken after `head_track_render_camera`, with a flag for whether the loading view is active.
- Hitches. No line names where a long frame spent its time. The 232 and 178 ms frames at `t` −6.66 and −6.40 have no log line, and the perf window's 188.8 ms `vr_swapchain_wait` and 177.8 ms `submit` maxima cannot be placed. A hitch line for frames over a few display periods, naming the top slots and the game state, would close it. So would resetting the 10 s breakdown at a game-state change, since this one mixed the 25 fps load with 75 fps play.
- The pause movie's screen. At `t` 911 to 914 the log has only `controls summary: ... UI`. A `pause menu: shows <menu or box>` line from H4 or H6 whenever the document's menu changes or a message box opens would tie 914.2 and 920.85 to the movie's state without the video.
- The runtime's extensions. They are enumerated (`crates/jc3vr-view/src/vr/state.rs:390`) but not logged, so whether the cube, equirect, or cylinder layers are available is unknown. One line at session start would answer it.
- The take's end. The crash cut the video at about `t` 920.4 and `frame_map.jsonl` at 917.6, so 920.85 is missing. A recorder that writes its index as it goes, or finalises the take from the crash handler, would keep the last seconds.

## Outside this area

- 904.6, the scene behind the pause menu not blurred in single pass: the static background's blur, in the rendering report.
- `t` 13.4: the gameplay-resume auto-recenter logs `recentered the cockpit baseline kind=YawAndHeight cause=Manual`, mislabelling an automatic recenter.
- `t` 3.21: the 92 ms frame on the main menu's first world frame coincides with the single-pass instancing twins and per-eye passes engaging (performance or rendering).
