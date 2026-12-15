# Analysis of the 15 December 2026 04:33 session

Written from the take and the code at 2124a6e29. Times are the Rerun `recording` timeline's, `t`, which starts at the tracking recording's start: `t` is the UTC log time minus 03:33:57.113, and the video time is `t` plus 6.149 s, so the video's first frame is at `t` −6.149. Negative `t` is before the player existed, while the game loaded; only the video, `frames.jsonl`, and the session log cover it.

Take: `sessions/2026-12-15_04-33-48_081/recordings/2026-12-15_04-33-49_231/`. This is the initial harvest, the automatic analysis a take gets before the reviewer's feedback is read. Its verdicts come from the tracking data, the video, and the code, not only from the log. The reviewer's feedback is in [philpax_feedback.md](philpax_feedback.md), and each area has its full report in [feedback/](feedback/):

- [rendering.md](feedback/rendering.md): the single-pass stereo artifacts (explosions, muzzle flashes, blood, water spray, shadows, the hit and pause-menu effects) and switching between single-pass and multipass.
- [frontend.md](feedback/frontend.md): the loading screens, the menus, and the panel's placement before gameplay.
- [body.md](feedback/body.md): the IK body and the estimator, and the camera against the head on landings and get-ups.
- [flight.md](feedback/flight.md): the grapple swing, the hang, the wingsuit and the canopy, and the air brake.
- [hands.md](feedback/hands.md): magazines, the grip on a long gun, car hoods and doors, the grenade pin, the held ragdoll, the detonator, and the hand-over.
- [vehicles.md](feedback/vehicles.md): vehicle entries and exits, the stunt position, the seat alignment, and the vehicles that exploded under the player.
- [view-scan.md](view-scan.md): 7 flashes, 2 with the camera more than 0.12 m behind Rico's head.
- `timeline.txt` and `log_annot.txt` (not committed): what the reviewer did, and the session log with `t` and the video time on each line.

## Summary

| Item | Verdict |
|---|---|
| The take | 921.4 s of tracking and 926.9 s of video, from `t` −6.149; it ends in the known WaveWorks crash at `t` 921.40, so the recording never stopped cleanly. |
| Frame timing | Held at the headset's 75 Hz in play: 99.6 percent of frames in one display period, median 13 ms against 24.5 ms on 14 November. Twelve frames of 52 to 78 ms in play, all in the mod's frame submit; cause not established. Loading ran at 25 fps, with 178 to 400 ms frames while the mod's VR startup ran. |
| The recorder | Healthy: no stream gaps, 83 repeated frames (0.3 percent), all during loading, the respawn, or a hitch. Its end-of-take counts and the last 3.2 s of `frame_map.jsonl` were lost to the crash. |
| The previous round's checks | Not run deliberately. Fixed: 5, 19, 41, and 56. Partly: 3, 9, 16, 18, 22, 27, 36, 37, 42, 44, 53, 54, 55, 62, 65, 68, 86, the air brake (106 to 111), 134, 138, and 141. Not fixed: 4, 8, 10, 11, 21, 28, 48, and 85. The rest were not exercised. |
| Warnings and errors | Four warnings, no errors. One says that a single-pass intercept never ran. |
| Not in the feedback | The view swings 30 to 157 degrees for two frames in knockdowns and get-ups; three grapple releases put a body slot's item into the grapple hand (a rifle lost); Rico died entering the racer; the hit white-out recurs; one diagnostic line is 79 percent of the log. |

## The take

- The session log runs from 03:33:48.087 (`t` −9.03) to 03:49:18.473 (`t` 921.36), 22,867 lines. `crash.log` holds an access violation in `cudart64_55.dll` under `gfsdk_waveworks.win64.dll` at 03:49:18.515 (`t` 921.40), 7.8 s after the player quit to the main menu: the known WaveWorks crash (CONTRIBUTING.md).
- The build string is `2026-12-15 04:19:47`, the same in the log and the tracking header. Its gameplay code matches 2124a6e29. Its recorder predates 3dd18a068: it encoded at a fixed 30 fps with 1920-wide eyes, where HEAD encodes at the display's rate with narrower eyes.
- An hour earlier there were three short launches (02:32 to 02:52 UTC, builds `03:30:55` and `03:50:09`). One of them panicked because the EgoPoser weights were missing; 6653bd838 now ships them in `data/body/`.
- The tracking recording (`tracking.jc3trk`, version 8, not truncated) holds 68,552 frames, 294,537 events, and 137,107 input records, from `t` 0.105 to 921.317, with the right hand dominant. It ends with the crash, so it holds every frame but the last two.
- `frames.jsonl` holds 68,726 frames, from `t` −7.774 to 921.398, with no gap in the frame index. The first 172 frames precede the tracking, and frame 0 has no views.
- The video (`video.mkv`) is 3840×1908, both eyes side by side with the left eye on the left, 30 fps, H.264 from libopenh264 on 4 threads, with an AAC track from a WASAPI loopback of the speakers. It holds 27,808 frames, frame `n` at exactly `n`/30 s, from `t` −6.149 to 920.78. The crash left it without an index or duration ("file ended prematurely"), but every frame decodes.
- `take.rrd` is the third Rerun export (05:29 local): 68,552 frames, 96,306 events, 43,713 rig rows, and all 27,808 video frames, the 185 before the tracking at negative `t`. The second export logged `can't set time to -6.14942`, which 2124a6e29 fixed; the first cut the video at 6.25 s.
- The headset: Monado 25.1.0 with Valve Index controllers. Each eye renders at 3584×3561 (7168×3561 double-wide for single-pass stereo), with a field of view of about 97 degrees each way and each eye turned 6.17 degrees outward. The display period is 13.33 ms (75 Hz).
- The modes over the take, from the controller state: on foot 718 s, the wingsuit 66 s, UI 49 s, vehicles 48 s, falling 27 s, and the parachute 13 s, with 53 s spent reeling in.

## The time base

`t` 0 is the tracking recording's first moment. `frames.jsonl` frame 172 carries the tracking's first predicted display time and was written at Unix 1797305637.218 s, `t` 0.105, so `t` 0 is 03:33:57.113 UTC. The log's `tracking: recording to` line is stamped 3 ms earlier. `stream.json` puts the video's first frame at Unix 1797305630.964 s, `t` −6.149, and the stream's frame times stay within 35 ms of their game frames' wall clock through the take (`frame_map.jsonl` against `frames.jsonl`).

Before `t` 0 the player did not exist: the injector started the game at `t` −9.03, the first game update came at `t` −7.88, and OpenXR was focused at `t` −7.37. From `t` −6.15 to about −2.6 the panel showed the legal and middleware screen, and from then to `t` 2.8 the loading screen. From `t` 2.8 to 5.2 the game's continue screen stood over the world, seen from the game's fixed camera above Rico, and gameplay began at `t` 5.23. Rerun shows this stretch at negative recording seconds since 2124a6e29.

## Frame timing

The display ran at 75 Hz (a 13.33 ms period) throughout, and in play the game held it.

- The frame-loop health lines (one every 5 s, `crates/jc3vr-view/src/vr/tail.rs:67`) count 66,175 frames in play (`t` 8 to 903.7, without the respawn): 99.62 percent took one display period, 236 took two, and 17 took more. Every frame was rendered. `xrWaitFrame` averaged 8.8 to 11.3 ms per window, so the frame is bound by the display, with about 3 ms of game-thread work.
- The perf breakdown (every 10 s, `crates/jc3vr-core/src/frame_timing/report.rs:241`) averages 13.45 ms a frame over the 89 windows in play: 0.58 ms in the mod, 2.52 ms in the engine, and 10.10 ms waiting. The busiest working slots are `tail_drain` (4.30 ms), `draw_task` (3.84 ms), and `engine_update_render` (1.23 ms). The estimator's `body_estimator` slot averages 0.02 ms (1.08 ms at most), and `recorder` 0.01 ms.
- Against the 14 November take, whose median frame was 24.5 ms, the median is now 13 ms. That settles new problem 4 of that take without the planned A/B, with the estimator on.

### Loading and the respawn

From `t` −7.8 to 0.4 the game ran at 25 fps: 40 ms frames, each three display periods, with the game time stopped from `t` −5.83 to 0.42. The worst frames came first: 400 ms at `t` −7.32, 232 ms at −6.66, 178 ms at −6.40, and 89 ms at −6.28. They fall in the mod's VR startup: the engine's resize to the double-wide target (`t` −7.37 to −7.29), the stereo swapchain's creation (`t` −7.35), and the capture's start (`t` −6.26 to −6.18). The 10 s perf window over them names the mod's `vr_swapchain_wait` (189 ms), `submit` (178 ms), and `vr_lock` (149 ms) as its longest slots, beside the engine's `sim_head` (92 ms). The log does not say which frame each belongs to. The frame-loop health line at `t` −2.7 counts 104 frames, none in one period. From `t` 0.4 the loading screen ran at 75 Hz, apart from six frames of 53 to 108 ms as the player spawned (`t` 0.1 to 0.63) and one of 92 ms at `t` 3.21 as the continue screen came up. How these frames could be smoothed is in [frontend.md](feedback/frontend.md).

The respawn after the death at `t` 476.8 stopped the game time from `t` 481.70 to 483.35. The two health windows over it count 90 frames of three or more periods, most of them 40 ms and the longest 62 ms, which is the loading screen's rate again.

The pause menu and the main menu (`t` 903.8 to the crash) held 75 Hz with the game time stopped.

### Hitches in play

Twelve frames of 52 to 78 ms: `t` 31.51, 59.04, 59.13, 77.30, 162.30, 166.02, 228.92, 229.00, 229.72, 252.86, 368.73, and 400.52. They come singly or in pairs, and the 14 November take had none in play. For every one, the tracking's per-second `frame_timing` event names `submit` (41 to 68 ms) and `engine_update_render` (41 to 63 ms) as the slots with the longest frames. `submit` is the blit and composition of the frame submit, without the swapchain wait or `xrEndFrame` (`crates/jc3vr-core/src/frame_timing/slot.rs:144`, scoped at `crates/jc3vr-view/src/vr/tail.rs:273`). Two fall as something appeared for the first time in the session: the first long grapple line (`t` 166.02) and the first explosion (`t` 252.0, hitch at 252.86). The blit waits on the GPU, so a GPU-side stall such as a shader pipeline compiled on first use is the likeliest reading, but nothing in the take establishes it. Each costs four to six display periods, and the video repeats a frame at each.

## The recorder

- The log has the recorder's start and nothing after it: the eye views settled at 3584×3561 (`t` −6.26), and libopenh264 opened at 3840×1908 and 30 fps (`t` −6.18). Its counts of written, repeated, captured, dropped, and given-up frames are logged only when a take stops (`crates/jc3vr-tooling/src/recorder/mod.rs:225`), so the crash lost them.
- `frame_map.jsonl` holds 27,712 complete lines, with stream frames 0 to 27,711 and no gaps, and a partial last line. The video holds 27,808 frames, so the map lost its last 96 lines (3.2 s) to the crash, and `stream.json` has no stop time or exit code.
- 83 stream frames are repeats (0.30 percent): 48 during loading and the continue screen (`t` −6.1 to 3.2), 19 during the respawn (`t` 481.7 to 485.2), and 16 at the in-play hitches. No other frame repeats, and between distinct stream frames the game advanced two or three frames, as 75 Hz into 30 fps should.
- The video shows both eyes with the HUD and the panel, and the audio track is present. Whether the audio is in sync with a gunshot was not checked.

## The previous round's checks

From [the 14 November 02:05 test plan](../2026-11-14_02-05/next-session.md), in its order. The reviewer did not run the checklist, so this is what the take covered incidentally.

| Check | This take | What the data shows |
|---|---|---|
| 1, 2 | Incidentally | On foot for 718 s, but no deliberate look-down walk. The IK body now owns the standing idle (55). |
| 3 | Partly | Reels into the suit at `t` 273.9, 319.9, and 326.8; the reviewer does not mention the head pitching. At the crashes out of the suit (`t` 308.4, 320.8, and 327.7) the view's roll moves at most 4.2 degrees a frame, so the one-step straightening is fixed. But as each get-up starts, the view swings 30 to 50 degrees for two or three frames (`t` 309.05, 328.15). Gesture deploys at `t` 166.9 and 338.7 never opened the suit ([flight.md](feedback/flight.md)). |
| 4 | Not fixed | One death (`t` 476.8) and knockdowns at `t` 581.7 to 593.8, 632.6 to 637.0, and 692.6 to 696.3. The reviewer reports the camera detaching from the head and sitting inside the body on landings and get-ups (179.7, 190.84, 454.85, 551.28, 608.08, 636.5) ([body.md](feedback/body.md)). |
| 5 | Fixed | Four reel openings logged `canopy: skipped the opening out of a reel` (`t` 432.95, 435.89, 440.71, and 654.03), and the view's roll stayed under 5 degrees in each. The canopy has a new fault instead: the body stretches and teleports (432.3 to 447.9, 654 to 658, [flight.md](feedback/flight.md)). |
| 6, 7 | Not exercised | No crash along a road. The stunts (`t` 699.7, 729.7, and 821.5) were on vehicles that were not being driven. |
| 8 | Not fixed | Entered the racer (`t` 476.6), the motorcycle (`t` 664.2, 671.8), and the compact (`t` 702.0). On the motorcycle the view steps every half second, about 24 degrees over two frames (`t` 664.64 to 667.16 and 672.21 to 673.72), but the steps overshoot by about 40 degrees, and stunt entries and exits flip or swing the view (632.6, 731, 821.4) ([vehicles.md](feedback/vehicles.md)). |
| 9 | Partly | The respawn's loading screen came up at `t` 481.75 to 483.44. At startup the reviewer found the panel following the head, as this check intended, and now asks for it to be fixed in the world ([frontend.md](feedback/frontend.md)). No fast travel. |
| 10 | Not fixed | Six locks. At the three releases made at speed (`t` 176.83, 526.93, and 840.22) the character's velocity falls from 14 to 18 m/s to under 1 m/s within 0.1 s, as on 14 November, and the reviewer reports violent swings and detachment ([flight.md](feedback/flight.md)). |
| 11 | Not fixed | The hang lock at `t` 535.37 (1.5 m, `hang=true`): the character's velocity reads zero for the whole 10.9 s hang, and the reviewer saw the inverted pre-hang pose and a prone body ([flight.md](feedback/flight.md)). |
| 12, 13 | Not exercised | No line was fired from the suit or during a reel. The seven snatches took six weapons and a grenade, not a ragdoll. |
| 14, 15 | Not exercised | The canopy and the suit were flown, but no handle dive or brake is logged, and the arm bend was not looked for. |
| 16 | Partly | Placed charges went off from the trigger (one at `t` 251.98, three at 628.17). The empty-trigger, falling, and moving-vehicle throws were not tried. |
| 17 | Not exercised | |
| 18 | Partly | 16 belt reloads and 8 ejects; the reviewer needed several pulls on the clip at 64.98 ([hands.md](feedback/hands.md)). |
| 19 | Fixed | Knock-outs at 0.9, 1.2, and 1.7 m/s (`t` 85.83, 791.91, and 802.55); one push at 0.61 m/s was refused as too slow, under the 0.75 m/s threshold. |
| 20 | Not exercised | |
| 21 | Not fixed | When a lock ends, the grapple hand is still closed, and it takes the body slot it passed in the last 25 to 67 ms, however far that slot now is. At `t` 176.86 it drew the rifle off the right shoulder from 1,016 mm away and flung it at 69.7 m/s, and the rifle was lost (`t` 207.94). At 351.78 it took a grenade from 354 mm, and at 840.25 a magazine from 436 mm. See "Not in the feedback". |
| 22 | Partly | A seated rider was yanked off at `t` 613.28; the topple left him standing, the ragdoll retry worked, and he was held one-handed for 4.9 s. The reviewer saw the hand flicker between two positions ([hands.md](feedback/hands.md)). No two-handed hold, cylinder, or ally. |
| 23 to 26 | Not exercised | No turret, death with a lone left pistol, helicopter, or tripod. |
| 27 | Partly | Doors opened by hand: the red mini's front right door (`t` 22.2), the armoured jeep's front and rear left doors (`t` 807.3, 810.5), and the blue mini's hood (`t` 236.6). The limo's hood did not unlatch (`t` 581.6), and the roadster's was torn away 30 ms after its latch gave (`t` 632.6). The reviewer could not raise a hood further, and the hands passed through it (238 to 243) ([hands.md](feedback/hands.md)). |
| 28 | Not fixed | The motorcycle was ridden on the handlebars (`t` 676.1 to 684.5) and exploded under the player (680 to 685) ([vehicles.md](feedback/vehicles.md)). |
| 29 to 35 | Not exercised | The one climb was onto the armoured jeep. The pause menu was used (`t` 903.8 to 913.6), but no cursor pin is logged. No shadow A/B, fast travel, or report of popping holsters. |
| 36 | Partly | The in-process capture recorded both eyes side by side, left on the left, with the HUD and an audio track; repeats are 0.3 percent (see "The recorder"). Stopping with live audio and the start-stop race were not tried, because the take ended in the crash. The take-on and take-off frame times were not compared. |
| 37 | Partly | The view's heading held through all 13 thrown-body spells, but in most knockdowns and get-ups the view swings away by 30 to 157 degrees for two frames and comes back (see "Not in the feedback"). |
| 38 to 40 | Not exercised | Both debug-panel openings (`t` 864.3, 894.6) were made with empty hands. |
| 41 | Fixed | All three pins (`t` 357.45, 364.47, 561.74) logged `resourced=true effect=true sound=true`. Returning a live grenade to the pouch was not tried. |
| 42 | Partly | `the detonate act's detonator is placed in the hand` at `t` 252.01 and 628.21; the reviewer saw it float off the hand at 628.59, placed differently in the two eyes ([hands.md](feedback/hands.md), [rendering.md](feedback/rendering.md)). |
| 43 | Not exercised | |
| 44 | Partly | Reel speeds of 63 to 74 m/s were carried into the air physics' cap at each reel into the suit (`air: carrying a reel's speed`); the reviewer finds the suit opens a second or two late (318.8). |
| 45 to 47 | Not exercised | |
| 48 | Not fixed | The firm ragdoll went in and out once per lock and canopy (10 and 10), so it does not churn, but the reviewer reports the body swinging up, stretching, and snapping back on the line and under the canopy ([flight.md](feedback/flight.md)). |
| 49 to 52 | Not exercised | |
| 53 | Partly | One opening of the canopy out of the suit (`t` 420.85); the view's roll stays under 12.5 degrees and moves at most 0.6 degrees a frame. Whether the view rose with the head was not measured. |
| 54 | Partly | Nine standing states missing from the idle list are logged by name hash (`t` 11.9 to 351.9). The instrumentation works, and the states are left to add. |
| 55, 65 | Partly | The IK body stood for 228.6 s in 100 spells and took 54 steps, 14.2 a standing minute against the replay's prediction of 3.7. It found the truck's bed as a moving support (`t` 468.8 to 474.5) and took the climbing legs with seven braces (`t` 818 to 821). The reviewer reports legs that stay straight and do not follow the player ([body.md](feedback/body.md)). |
| 56 | Fixed | No A/B was needed: the frame held 75 Hz with the estimator on (see "Frame timing"). |
| 57 to 61 | Not exercised | |
| 62 | Partly | The held rider's ragdolling timers were held off his get-up (`timers_held=true`), and the hold ended after 4.9 s by a throw, not by a get-up. That is shorter than the ten seconds asked for. |
| 63 | Incidentally | A held door rested on the torso capsules at `t` 815.25 with no push or tear logged. |
| 64 | Not exercised | |
| 66, 67 | Not exercised | |
| 68 | Partly | Two punches cracked the armoured jeep's windscreen (2.6 and 3.4 m/s, `t` 811.77 and 818.80); no pane came down, and nothing else was tried. |
| 69 to 73 | Not exercised | |
| 74 to 80 | Not exercised | Work the action by hand was off (`hand_worked_action = false`). |
| 81 to 84 | Not established | The pin's ring is not logged, and no pin was pulled by the other hand. |
| 85 | Not fixed | The reviewer held the grenade's top to the mouth at 362.8 and nothing happened ([hands.md](feedback/hands.md)). |
| 86 | Partly | The holding hand's trigger pulled all three pins. No mounted gun was used. |
| 87 to 105 | Not exercised | No free-hand line grab or holstered gun taken off a soldier is logged. The two rifles taken at `t` 488.0 and 502.4 came out of soldiers' hands, the old path. |
| 106 to 111 | Partly | One gesture brake (`t` 284.41) in 34 s of flight. At 302.47 the reviewer found no pose that braked, with Rico's hands drawn well behind the controllers ([flight.md](feedback/flight.md)). |
| 112 to 120 | Not exercised | No barrel roll, and no seated character reached through broken glass. |
| 121 | Incidentally | The motorcycle hijack (`t` 664.2) was the game's own, which logged `a game system holds a live MAIN target on a controller-driven wrist`. |
| 122 to 133 | Not exercised | Props and doors were thrown on foot (nine throws), but none of the release comparisons was made. |
| 134 | Partly | The mod started with no missing-registration error. It was never ejected. |
| 135 to 137 | Not exercised | The take ran single-pass throughout, and its frame held against 13.33 ms. The reviewer asks for an easy switch to multipass ([rendering.md](feedback/rendering.md)). |
| 138 | Partly | One recenter, `auto-recentered on gameplay resume` 8 s into gameplay (`t` 13.40). Neither resume from the pause menu (`t` 911.07, 912.69) nor the respawn recentered. No second save was loaded. |
| 139, 140 | Not exercised | Doors and one climb were used, but nothing was compared with the earlier feel. |
| 141 | Partly | SMG hand-overs worked (`t` 125.9, 129.4); the rifle's hand-over at 784 to 787 failed and dropped it ([hands.md](feedback/hands.md)). |
| 142 to 148 | Not exercised | The wingsuit (147) and the canopy (148) were flown, but the reviewer did not comment on the arm steering or the handles. |

## Warnings and errors

The log has four warnings and no errors.

- Settings, 1 (`t` −9.01): the settings file holds five `controllers.physical_hands.grab_view.*` keys this build does not know. They are leftovers from an older build and are skipped.
- Single-pass, 2 (`t` 3.20, as the continue screen came up): `per-eye reconstruction declined` for a pass bound to a 256-pixel viewport, which ran across the whole target with one eye's basis, and `baked-cb per-eye intercept declined`. The second is the only `baked-cb` line in the session, which by its own text means the intercept never ran ([rendering.md](feedback/rendering.md)).
- Hand IK, 1 (`t` 664.10): `a game system holds a live MAIN target on a controller-driven wrist`, at the motorcycle hijack.

INFO lines that report a fault:

- `body frame: the skeleton is not a plausible body`: 80 times (the shoulders' width 48, the spine's length 29, the head beyond the neck's reach 3), mostly at the ends of locks and in the knockdowns, each reading as a body again within a second.
- `rig: the root jumped`: 23 times, first at `t` 113.17.
- `hold: refused: hold: the animation forbids it`: 19 times, in two bursts (`t` 199.17 to 199.50, then the SMG fell; `t` 234.96 to 235.14) and twice at 821.62.
- `a hold was lost: it was torn from the hand`: once, the roadster's hood at `t` 632.70, 30 ms after its latch gave.
- `debug panel: neither editing nor gameplay owns the controls`: once (`t` 896.62), after the panel's second opening had waited 2.04 s for the controls to go neutral while the left squeeze and the left stick were still held.

The Rerun export's own log has one error, from the second export, which 2124a6e29 fixed (see "The take").

## Not in the feedback

1. The view swings away for two frames in knockdowns and get-ups. The rendered camera's heading jumps and returns within 30 to 40 ms, with the camera moving 0.2 to 0.4 m: by 30 degrees at `t` 309.05, 50 at 328.15, 99 at 583.54, 57 at 591.4, 75 at 592.47, 70 at 632.85, 157 at 635.23, 43 at 692.84, and 60 at 694.0. Five of them (309.05, 328.15, 583.54, 592.47, and 635.23) come within 0.2 s before `ik body: stands down: getting up`, and the rest during the knockdowns, all while the headpose log says the heading is held. The video shows the one at 635.25: between frames inside Rico's torso, two frames look along the ground at his legs. The mantle onto the armoured jeep turned the view 56 degrees in one frame (`t` 821.44). For [body.md](feedback/body.md).
2. A grapple release puts a body slot's item into the grapple hand. In three of the six lock releases (`t` 176.86, 351.78, 840.25), the left hand, still closed on the line, took the body slot it had passed in the last 25 to 67 ms, at 354 to 1,016 mm: the rifle, which flew off at 69.7 m/s and was lost, then a grenade, then a magazine. The recall in `crates/jc3vr-body/src/controllers/grab/tick.rs:84` takes a slot the hand left within the recall window at any distance (`crates/jc3vr-body/src/controllers/grab/resolve.rs:102`), and the guard that keeps the grapple hand's slow fist off the body holds only while the line is out or reeling (`crates/jc3vr-body/src/controllers/grab/latch.rs:96`), so it lapses on the tick the lock ends. With the SMGs dropped at `t` 182.79 and 199.54, the player lost two of three guns by `t` 211.6 ("left to the game"). For [hands.md](feedback/hands.md).
3. Rico died entering the racer. The seat locked at `t` 476.58, the fly-back hit reaction started at 476.80 with `ik body: stands down: dead`, the screen stayed white from 477.1 to 479.7, and the respawn followed at 481.67. The reviewer saw the car sink into the surface below and explode but did not mention the death. For [vehicles.md](feedback/vehicles.md).
4. The hit white-out recurs. The reviewer noted the black enemy at 642.15; the same overexposed frame with black figures shows at `t` 745.82 to 746.35 and 791.08 to 791.65, both eyes alike. For [rendering.md](feedback/rendering.md).
5. The view scan caught none of the swings or white-outs above. It found 7 flashes in this take, against 304 on 14 November.
6. One diagnostic is 79 percent of the log. `single_pass: cb13 eyes` takes 18,036 of the 22,867 lines, about 19 a second, because it is throttled to every 240th call rather than in time (`crates/jc3vr-render/src/stereo/single_pass/cb13/mod.rs:317`). Its `M_eye dev` reads 1.48 to 1.52 all session, which its comment calls the sign of a construction bug for a small cant; whether 1.5 is expected for eyes turned 6.17 degrees outward is for [rendering.md](feedback/rendering.md).

## Questions for the reviewer

- Were the twelve in-play hitches (single frames of 52 to 78 ms, for example `t` 252.86 just after the first explosion) noticeable in the headset? If not, they rank below the loading stretch.
- Were the two-frame view swings at the get-ups (for example `t` 635.23) visible as a flicker, apart from the clipping you noted at 636.5? Their priority depends on it.

## Reviewer's answers

Given on 15 December, after the questions above.

The reviewer noticed both the twelve in-play hitches in the frame submit and the two-frame view swings at knockdowns and get-ups.

## Logging gaps

The reviewer asked whether the logs hold everything needed. For the harvest they mostly do, with these gaps:

- The recorder's counts are logged only when a take stops, so a crash loses them. A periodic `recorder:` line (every 30 s: written, repeated, captured, dropped, and given-up frames, and the encoder's queue depth and encode time) would keep them.
- `frame_map.jsonl` lost its last 3.2 s to the crash. Flushing it about once a second would bound the loss.
- A hitch's cause stops at the slot. The per-second `frame_timing` event names `submit` but not the frame, the sub-step (acquire, blit, release, or `xrEndFrame`), or the GPU's time. A `frame_hitch` event for any frame over two display periods would close it, carrying that frame's slot breakdown, the submit's sub-steps, and the previous frame's GPU time from timestamp queries.
- Timing before the tracking is coarse. The `frame_timing` events start with the tracking recording (`t` 0.43), so the loading stretch has only wall-clock frame times and the 10 s perf windows, whose slot maxima cannot be matched to frames. Writing `frame_timing` into the session log, or into the video sidecar from its first frame, would cover loading.
- The two-frame view swings show only in the controller state's rendered camera. A `headpose` event whenever the view turns more than about 20 degrees in a frame, naming the source that moved it (the held heading, the head follow, or the escape to the head), would attribute them.
- The debug panel's wait is logged when it starts (`crates/jc3vr-gameplay/src/controllers/bindings/tick/input.rs:381`) but not when it ends, so how long it blocked the panel is unknown. A matching line when the controls go neutral would close it.
- The `cb13 eyes` diagnostic crowds the log; throttling it in time (once every 10 s, or on change) would cut the log by four fifths.

## Outside this area

- The two-frame view swings in knockdowns and get-ups and the 56 degree turn on the mantle (`t` 309.05 to 694.0, 821.44): [body.md](feedback/body.md).
- The grapple hand taking the rifle, a grenade, and a magazine at lock releases, and the two guns lost by `t` 211.6: [hands.md](feedback/hands.md).
- The death on entering the racer (`t` 476.8): [vehicles.md](feedback/vehicles.md).
- The hit white-out at `t` 745.8 and 791.1, the `baked-cb` intercept that never ran, and `M_eye dev` at 1.5: [rendering.md](feedback/rendering.md).
- The nine standing states missing from the idle list, and the step rate of 14.2 a standing minute against the predicted 3.7: [body.md](feedback/body.md).
