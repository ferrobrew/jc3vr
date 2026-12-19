# Analysis of the 18 December 2026 03:26 session

Written from the take and the code at b1341aee7. Times are the Rerun `recording` timeline's, `t`, which starts at the tracking recording's start: `t` is the UTC log time minus 02:26:34.234, and the video time is `t` plus 6.778 s, so the video's first frame is at `t` −6.778. Negative `t` is before the player existed, while the game loaded; only the video, `frames.jsonl`, and the session log cover it. For frame-exact work, go through `frame_map.jsonl` rather than a fixed offset (see "The time base"): what Rerun shows at `t` drifts from `t` + 6.778, and the image depicts a game frame other than the one tracked at `t`.

Take: `sessions/2026-12-18_03-26-24_490/recordings/2026-12-18_03-26-25_676/`. This is the initial harvest, the analysis a take gets before the reviewer's feedback is read. Its verdicts come from the tracking data, the video, and the code, not only from the log. The reviewer's feedback goes in [philpax_feedback.md](philpax_feedback.md), which is empty until the review. The rest of the session's material:

- [view-scan.md](view-scan.md): 4 flashes, from the view scan as fixed after the harvest (b3b1bd28e); the harvest's first scan saw none, because it could not see a flash in this take's video (see "The recorder").
- [body-scan.md](body-scan.md): 45 episodes of the camera inside Rico's body or the body in the way of the view, from `tracking-synth scan-body`, added after the harvest; the grapple reels, ragdolls, the reel's fall, and the wingsuit's openings lead.
- `timeline.txt` and `log_annot.txt` (not committed): what the reviewer did, phase by phase, and the session log with `t` and the video time on each line.

The working notes behind each section, with the scripts and frames, are in `scratchpad/analysis/session1218/` by area (`timing`, `timeline`, `rendering`, `body`, `flight`, `hands`, and `vehicles`).

## Summary

| Item | Verdict |
|---|---|
| The take | 1445.5 s of tracking and 1450.9 s of video at the display's 75 fps, from `t` −6.778. It ends in the known WaveWorks crash at `t` 1445.59, 47 ms after the pause menu closed. Single-pass stereo until `t` 990.44, then 35 F11 switches between the modes, and multipass from `t` 1381.23. |
| Frame timing | Play holds 75 Hz: median 13.33 ms, 98.94 percent of frames in one display period, and 99.68 percent of single-pass frames outside three stretches where the desktop mirror's present stalls the frame (`t` 945 to 978 is the worst, with a quarter of frames at half rate). Ten single-pass hitches of 31 to 51 ms, against twelve of 52 to 78 ms on 15 December. Loading still runs at the game's 25 fps. The first F11 switch held the frame for about 1.8 s. |
| The recorder | Healthy where it matters: 0 frames dropped, periodic counts every 30 s, and the frame map lost only 1.06 s to the crash. The video repeats and skips frames in waves the headset never showed (4.8 percent repeats), and the sound comes 0.3 to 0.56 s after the picture. The view scan is blind at 75 fps, and its times have been halved since the recorder changed. |
| The previous round's checks | Not marked in the headset; this is what the take covered. Works, some with residuals: 2, 3, 12, 13, 17, 18, 21, 31, 33, 41, 49, 54, 65, 66, 91, 92, 95, 98, 107, 109, 110, 120, 121, and 159. Partly: 1, 4 to 11, and 28 of the carried checks. Not fixed: 28 and 97. Not as intended: 74. The ragdoll holds of 9 and 34 regressed. The rest were not exercised or cannot be told from the data. |
| Warnings and errors | Seven warnings, no errors. Three are a held soldier going into his get-up; one is the seat tables after a parachute bail out of the buggy. |
| Against earlier feedback | Fixed: the straight legs, the camera at landings and get-ups, the stretching body on the line and canopy, the speed lost entering a swing, the detonator, muzzle flashes, the loading panel, the main menu's camera, and the desaturation. Still open: single-pass explosion particles and heat haze, swings into the ground, the camera in Rico's collar on the line, holding soldiers (now torn away in about a second), guns dropped while docking, the view turned by a roof landing, the body seen from inside in ragdolls, and loading at 25 fps. |
| Findings in the take | 32, in "Findings in the take". The four a player most likely noticed: held soldiers torn from the hands, explosions placed alike in both eyes, low grapple swings run into the ground, and the view swinging 140 to 176 degrees at the train roof and a wingsuit recovery. |

## The take

- The session log runs from 02:26:24.496 UTC (`t` −9.74) to 02:50:39.773 (`t` 1445.54), 15,592 lines. `crash.log` holds an access violation in `cudart64_55.dll` under `gfsdk_waveworks.win64.dll` at 02:50:39.820 (`t` 1445.59), 47 ms after `pause menu: closed`: the known WaveWorks crash (CONTRIBUTING.md).
- The build string is `2026-12-15 21:49:28`, the same in the log and the tracking header. It holds the 15 December fixes, up to b1341aee7, which was committed a minute after the build.
- The tracking recording (`tracking.jc3trk`, version 9, not truncated) holds 106,072 frames, 541,244 events, and 212,148 input records, from `t` 0.105 to 1445.483, with the right hand dominant.
- `frames.jsonl` holds 106,259 frames, from `t` −8.460 to 1445.582, with no gap in the frame index, and a marker line for each F11 press. Frame 186 is the tracking's first. Every line from frame 1 carries `timing`; `camera` and `panel` appear through the boot and the respawn load.
- The video (`video.mkv`) is 2428×1206, both eyes side by side with the left eye on the left and each eye narrowed to 1214 wide, H.264 from libopenh264 at the display's 75 fps, with an AAC track from a loopback of the speakers. It holds 108,815 frames, frame `n` at exactly `n`/75 s, from `t` −6.778 to 1444.08. The crash left it without an index or duration, but every frame decodes. Its keyframes are irregular, up to 58 s apart, so a seek takes about 2 s.
- `take.rrd` (1.51 GB) holds 106,072 frames, 231,826 events, 75,466 rig rows, and all 108,815 video frames; `rerun.log` has no errors.
- The headset: Monado 25.1.0 with Valve Index controllers. Each eye renders at 3584×3561 (7168×3561 double-wide for single-pass stereo), with a field of view of about 97 degrees each way and each eye turned 6.17 degrees outward. The display period is 13.33 ms (75 Hz).
- The modes over the take, from the controller state: on foot 1,259 s, the wingsuit 49 s, vehicles 47 s, the parachute 33 s, falling 30 s, and UI 27 s, with 38 s spent reeling. The debug panel was never opened, and the session checklist was not marked.
- What the reviewer did (`timeline.txt`): a dirt road under a viaduct, with a hatchback hitting Rico (`t` 60.6) and object locks; a wingsuit flight into a cliff, a railway gorge, and a canopy landing by a parked fighter jet (183 to 293); standing on the jet, opening its canopy, and driving it until it rolled and exploded, killing Rico (295 to 330); the respawn at an airbase, with grenades, C4, soldiers grabbed and thrown, and the buggy driven and bailed out of by parachute (338 to 702); a mining yard, a haul truck's roof, and wingsuit hops on a mountain (702 to 946); the single-pass and multipass comparison at a lake lookout (946 to 1042); wingsuit, canopy, C4, and a moving freight train's roof (1042 to 1250); a second outpost with C4 and a launcher off a rack, more comparisons, and an armoured jeep (1250 to 1426); then the map, the pause menu, and the exit to Windows.

## The time base

`t` 0 is the tracking recording's first moment. `frames.jsonl` frame 186 carries the tracking's first predicted display time and was written at Unix 1797560794.339 s, `t` 0.105, so `t` 0 is 02:26:34.234 UTC. `stream.json` puts the video's first frame at Unix 1797560787.456 s, `t` −6.778.

Three corrections matter for frame-exact work. The tracking's clock, the recorder's pacer, and the audio run on the performance counter, while the log, `frames.jsonl`, and the runtime's display times run on UTC, and the two drift apart by about 40 ppm: a log line's `t` is 4 ms ahead of the tracking's at `t` 50, 25 ms at 600, and 57 ms at 1440. Rerun places the video by the wall clock, through each tracked frame's display time and `frames.jsonl`'s stamp of it (`tools/tracking-synth/src/rerun_export/video.rs:242`), so at its cursor `t` it shows the video at `t` + 6.778 plus that drift, 6.81 to 6.85 s at `t` 990 to 1360. And the image a stream frame carries is the game frame `frame_map.jsonl` names for it: the recorder's readback ring holds two frames, so the frame that shows the game at `t` sits at `t` + 6.730 in the video, and during a stall the stream repeats an image from two frames before the stall. In this take Rerun's image at `t` therefore depicts the game 80 to 110 ms after `t`, and through a stall it depicts the game from before it. `.agents/skills/session-analysis/scripts/locate.py` prints, for a reviewer's `t`, the stream frame Rerun showed and the game frame it depicts.

Before `t` 0 the player did not exist: the mod started at `t` −9.74, the first game update came at −8.56, OpenXR was focused at −8.02, and the room panel was placed at −7.39. The legal and loading screens ran to the main menu at `t` 3.17, and gameplay began at 7.56.

## Frame timing

The display ran at 75 Hz (a 13.33 ms period) throughout.

- In play (`t` 12.86 to 1438.41, without the death and the respawn load), `frames.jsonl` counts 104,159 frames with a median of 13.33 ms; 98.94 percent took one display period, and 100 took more than two. The frame-loop health lines agree: every frame was rendered, and 98.81 percent took one period, against 99.62 percent on 15 December. The difference is the desktop mirror's stretches and the F11 switches.
- The perf breakdown averages 13.60 ms a frame over the 142 play windows: 0.66 ms in the mod, 0.23 ms in OpenXR, 2.55 ms in the engine, and 10.14 ms waiting, against 13.45, 0.58, 2.52, and 10.10 on 15 December. The estimator's `body_estimator` slot averages 0.017 ms, and `recorder` 0.010 ms.
- The `perf: frame hitch` reports (92) split as 10 at boot, 7 in the respawn load, 50 at F11 switches, 10 in single-pass play, 4 in the comparison away from a switch, 8 in multipass play, and 3 at the pause menu's opening. None away from the boot and the switches names `shader_create`, and nothing hitched at the first long grapple line (`t` 31.91) or the first explosion (330.35), the two first-time events that hitched on 15 December.

### The desktop mirror

From `t` 945 to 978, 517 of 2,057 frames took two display periods and 29 took more; the worst 5 s window (963.2 to 968.2) averaged 19.6 ms, 51 fps. Smaller stretches come at `t` 20 to 28, 160 to 190, and 1185 to 1190. In those frames the deferred tail's `mirror` slot, the desktop mirror's present (`crates/jc3vr-view/src/vr/tail.rs:272`), takes 17 to 40 ms where it normally takes about 0.3 ms. It is the top slot of 412 of the 804 single-pass play frames over one period, and of five of the ten single-pass hitches. Why the present blocks is not established; the host's compositor while the mirror window is visible is one guess.

### Single-pass hitches

Ten frames of 31 to 51 ms in `t` 12.9 to 990.4. Five are the mirror. Three are the runtime's swapchain release (49 to 51 ms at `t` 355.98, 394.58, and 480.26, `submit_release` 42 to 44 ms, with a GPU period of 50 to 55 ms): the submit's sub-step the 15 December harvest could not name. One is the game's input job (`t` 984.71), which takes 21 to 26 ms in frames near a keyboard press, so it touches only the F11 comparison. One is 18.5 ms of `update_render_hook` that no sub-slot claims (`t` 246.17).

### Multipass and the menus

After the last switch to multipass, frames of 133, 113, 65, and 63 ms at `t` 1386.92 to 1388.40 are the runtime's swapchain release, with a matching GPU period. Opening and closing the map and the pause menu (`t` 1426.2 to 1438.5) cost frames of 34 to 117 ms in `engine_update_render`. Every in-game menu of the take was in multipass; on 15 December the pause menu held 75 Hz in single-pass.

### The F11 switch

Switching to multipass costs one frame of 143 to 166 ms, and switching to single-pass one of 330 to 361 ms, re-creating 910 shaders in 9 to 12 ms of it. The first switch, at `t` 990.44, held the frame for about 1.8 s over ten frames, the longest 946 ms in the runtime's swapchain release. In matched windows on either side of 21 switches, both modes hold 75 Hz: the median frame is 13.28 ms in single-pass against 13.37 ms in multipass, and the game thread's work 2.79 ms against 3.09 ms. Nothing records the graphics card's time per frame, so the 8.33 ms target of check 148 cannot be judged.

### Loading and the respawn

From `t` −8.4 to 0 the game ran 40 ms frames, 25 fps, as on 15 December. The worst boot frames are 431 ms (ending at `t` −7.98, the single-pass shader re-creation), 259 ms (−7.17, the room panel's placement and swapchain), 181 ms (−6.92, the recorder's eye views settling), and 94 ms (−6.78, the encoder opening). The main menu held 75 Hz (98.4 percent in one period), apart from an 81 ms first world frame at `t` 3.23. The respawn load (`t` 335.04 to 339.12) ran at 40 ms frames.

## The recorder

- It encoded at the display's rate, 2428×1206 from 1214-wide eyes, from `t` −6.86. Its 48 periodic `recorder:` lines show 0 frames dropped, 0 given up, and 0 queued; encoding averaged 4.0 to 5.3 ms a frame. The last, at `t` 1431.92, counts 107,893 stream frames written, 5,135 of them repeats.
- `frame_map.jsonl` holds 108,841 complete lines with no gaps. It lacks the last 1.06 s to the crash, against 3.2 s on 15 December, since it now flushes every second. The video lacks the last 0.35 s of the map, the encoder's queue at the crash, and `stream.json` has no stop time or exit code.
- The repeats: 4.77 percent of stream frames, with 2,512 game frames never captured. Only 336 of the 4,569 repeats in play follow a long game frame. The rest come in repeat-and-skip pairs in three waves, `t` 100 to 250, 600 to 800, and 1150 to 1300. The pacer counts stream frames on the performance counter (`crates/jc3vr-tooling/src/recorder/mod.rs:622`), while the game's frames come at the display's cadence, and the 40 ppm drift between the two clocks walks the frames' phase across a stream-frame boundary every few hundred seconds. The headset saw none of this.
- The sound: at 11 isolated gunshots, the audio's onset follows the video frame that shows the shot by 0.30 to 0.56 s (median 0.36 s). The recorder places the audio by the loopback's capture timestamps, so the gap is either the game's own output latency under wine and PulseAudio, which the player heard too, or an offset in those timestamps. The take cannot tell which.
- The view scan reports 1,450,865 frames and 0 flashes for a video of 108,815 frames. `scan` (`tools/tracking-synth/src/view_scan.rs:128`) decodes with no frame-rate mode, so ffmpeg emits the variable-rate container's nominal 1000 fps, and each real frame repeats 13 or 14 times. The detector scores a frame by its smaller difference to its neighbours, so a one- or two-frame flash cannot score. Separately, a flash's video time is its frame divided by a fixed 60 fps (`:42`, `:167`), so the [15 December scan](../2026-12-15_04-33/view-scan.md)'s times are half the true video times, and its recording times are wrong with them: doubled, its flashes fall on the wingsuit crash at `t` 308.4 and the respawn at 485.3. The fix is `-fps_mode passthrough`, with each frame's time taken from `frame_map.jsonl`.

## The previous round's checks

From [the 15 December 04:33 test plan](../2026-12-15_04-33/next-session.md), in its order. Checks 13 to 160 carry the 14 November list. The session checklist was not marked, so this is what the take covered.

| Check | This take | What the data shows |
|---|---|---|
| 1 | Partly | The legal and loading screens are held in the room (`room panel: the panel was placed` once at boot, `t` −7.39, and once in the respawn load, 335.08), fade in (opacity 0.21 to 1.0 from −7.17 to −6.65), and do not swing while the head turns from −31 to +22 degrees. The main menu (3.17 to 7.52) is first person from Rico's head, turns with the head, and its panel stays put. Continue loads with no hang, and the four log lines are present. Not exercised: the look-away fade, New game, and quit-to-menu. New: a five-frame camera cut as the menu starts, a dark slanted strip below the menu's list in both eyes, and a white flash at the end of the respawn load (see "Findings"). |
| 2 | Works, with residuals | The knees bend. In 12,505 IK-owned standing passes the drawn knee differs from the pre-IK knee by more than 2 degrees in 97 percent (median 20), against at most 0.05 on 15 December. All 18 `ik body: standing` summaries read `solve_step="full body"`, and the planted ankles sit on their targets (median gap under 0.01 mm). A crouch bends both knees forward (`t` 841.69). Looking down, the waist twists at most 34 degrees, against 70 to 85. The chest is as low in the landings and stops as in the idle. Residuals: deep knees on slopes, and 13.7 steps a standing minute. |
| 3 | Works, with residuals | All four fast-fall landings skip the kneel (`t` 80.84, 126.24, 169.71, and 913.45), and the view stays 1.5 to 1.76 m over the root. All eight get-ups are skipped (`getup: skipped the get-up after a ragdoll into the idle`), with no large-turn line at any. But `S_GETUP_POSEMATCHING` and `S_GETUP_BLENDIN` play for 0.5 s before the skip, and then the view rises 1 m in about 0.3 s while the body turns under it. |
| 4 | Partly | All 13 locks log `grapple lock: the entry redirects into a swing`, and all 12 releases `release handback gives the proxy` with 99 to 100 percent of the speed on the first tick. `firm ragdoll: out` peaks at 0.14 to 0.39 m with no guard trip, and nothing stretches or snaps back in 15 spells. But 5 of 13 swings run into the ground, the fall halves the horizontal speed within 0.5 s of a release, and the camera looks into Rico's collar in the lock. The longest lock (2.63 s) is too short to judge the damping. |
| 5 | Partly | `a steep reel keeps Rico near upright` holds the lean at exactly 30.0 degrees in all 10 steep reels. No hang. In ground reels the view holds at standing height and does not rise through the chest at the end, but it dips 0.5 to 0.9 m for 0.2 s as the reel launches (`t` 56.79, 1186.20, and 1215.99). |
| 6 | Partly | No suit opening came from a reel. The new lines work (`vertical_mps` and `height_m`, and `did not open the suit; asking again` at 244.46 and 273.66). The palms-to-the-wind brake engaged within a tick at 1066.11. The controls summary's text is not readable in the video. |
| 7 | Partly | No magazine pull was tried. Seven braces of the left hand on a handguard (`regions: the left hand braced the gun at its handguard`, from 5.9 to 12.9 cm), with the gun and the hand each moving half the way; the frames show the fist along the barrel. |
| 8 | Partly | The teeth never pulled a pin: three visits met the dwell with the fist closed, by a reconstruction from the recorded poses, and no `grenade: the teeth` line of any kind appears. One detonator, upright in the fist, from the empty pouch (`t` 734.4). The eject and well-catch clicks are firmer (0.47 and 0.39 for 70 ms). The seat requests are at info with their usage. The designed hand-over route (the brace slides onto the grip) worked once, at 1334.82. |
| 9 | Partly | A held ragdoll no longer flickers (`reversals=0`), but 20 of 22 ragdoll holds were torn from the hand after a median 0.98 s (see "Findings"). The grapple fist left body slots alone six times (`grip: a fist that held the grapple's line left a body slot alone`). Door re-grabs read `a door in reach`, the `the latch gave` lines carry the hinge limits, and `a held door sits at its hinge's largest angle` fired five times. No hood, and no landing on a held door. |
| 10 | Partly | Muzzle flashes are fixed: they sit on the drawn muzzle in both eyes (`t` 1126.3 to 1126.8). Explosion flames, smoke, dust, and rocket trails are not: they sit at one eye-local position in both eyes. The heat haze still breaks at each eye's centre column (421.15 to 421.35). The damage desaturation fills each eye to its edge (330.1 to 335). The map and the confirm box blur the whole view and the confirm box dims it, the pause root only softens the distance, and the pause menu has no bars; every menu was in multipass. The F11 switch works, except the first. The shadow A/B was not run. Boat spray, bike smoke, and blood did not come up. |
| 11 | Partly | The torso capsules were removed for the vehicle sequence before both seat locks (`t` 313.23 for the jet, 669.54 for the buggy). The wreck logged `occupied vehicle was incapacitated` (330.35). Both entry clips played, with the drawn hips within 3 cm of the clip's, and both entries' steps ended within 6 degrees, with `steps settled`, `banked the end`, and a re-base. The jumps off the haul truck (763.01) and off the moving train (1220.61) took the non-inverting jump. Not exercised: the F1 car, the bike, a hand climb onto a roof, and holding A onto a roof. |
| 12 | Works | 92 `frame hitch` lines, 48 `recorder:` lines, `timing` on every `frames.jsonl` line, `phase=loading`, `menu`, and `play` windows, a version 9 recording, and every new field in the dump. The debug panel's wait was not exercised. |
| 13 | Works | Walking and running while looking down 35 to 65 degrees, the sternum is as low in the view as standing, or lower. |
| 14 | Partly | When the root moves during IK standing, a planted ankle stays put in the world in 75 percent of foot-ticks; on 15 December the feet swung with the hips. The fast-fall landing no longer kneels. |
| 15 | Partly | The suit's openings turn the view at most 1.4 to 4.1 degrees a tick, and the canopy's opening out of the suit 5.9. Exceptions: a 19-degree step at the boost recovery into the suit (`t` 879.81), and the view's roll in the suit's turns. |
| 16 | Partly | One death (`t` 330.06), with the view's heading held. Roof landings do not dip the view. Wingsuit-crash ragdolls make single-frame jumps of 0.7 to 1.0 m. The ledge hang and a throw off a moving car were not tried. |
| 17, 18 | Works | The canopy out of a 34 m reel skipped its opening (`t` 278.95) with the roll under 2.1 degrees. The low suit crashes keep the view at grass level. |
| 19 | Not exercised | Both roofs stood on were parked; the train was grappled onto, not ridden. |
| 20 | Partly | The jet's and the buggy's entries stepped every half second instead of swinging, and the view rode the buggy as it drove off turning. The head was not held still. The one exit was a parachute bail, whose steps ran on under the canopy. |
| 21 | Works, as revised | The respawn load holds the room panel (the 15 December answer), with no grab circles. No fast travel. |
| 22 | Partly | No discontinuity at the lock, and the line holds and drags on touching down (`t` 74.11 to 74.47). The level hook (894.92) swung into the ground. Releases carry the speed, then decay. No release by jump. |
| 23, 24 | Not exercised | No hang, no helicopter, no re-fire during a reel, and no grapple from the suit. |
| 25 | Not exercised | No ragdoll snatch. The other snatches caught 8 of 8. |
| 26, 27 | Not exercised | |
| 28 | Not fixed | All seven trigger presses with a charge in hand set off the placed charges, and each time the held charge left the hand 0.2 s later (`the object is gone`). The 14 November answer was that it stays. |
| 29 | Not exercised | |
| 30 | Partly | Belt reloads after each eject of the split SMG pair. The pair was not split again after the respawn: the left hip stayed empty from `t` 337.87 to 991.69. |
| 31 | Works | Four knock-outs at 2.1 to 3.0 m/s. The threshold was not probed. |
| 32 | Not exercised | |
| 33 | Works | Six line fists left a body slot alone; no gun was drawn into a line fist. |
| 34 | Partly | Thirteen grabs toppled allies into holds, but the held soldiers do not hang: 20 of 22 holds were torn in about a second. |
| 35 to 38 | Not exercised | |
| 39 | Partly | Seven door openings by the handle on three vehicles. The armoured jeep's rear left door was torn from the hand at its stop (`t` 1418.97). |
| 40 | Not exercised | |
| 41 | Works in the data | Four hand climbs take the climbing legs, with the feet braced on the face 35 to 88 percent of each. |
| 42 | Not verifiable | The pause menu was driven to the exit, but nothing logs the cursor. |
| 43 | Partly | Glances were not isolated; only 8 of the take's 108 steps are by the twist rule. |
| 44 to 47 | Not exercised | |
| 48 | Partly | Both eyes side by side with the HUD, 0 dropped. The repeat waves and the late sound are new (see "The recorder"). |
| 49 | Works | The view keeps its heading, and the body faces within about 20 degrees of it within 0.5 to 1 s of each skipped get-up. |
| 50, 51 | Not exercised | |
| 52 | Partly | A heavy weapon was snatched off a rack into the right hand (`t` 1282.99). No tripod. |
| 53 | Partly | Three trigger pins, each `resourced=true`. No grenade was put back. |
| 54 | Works | In seven acts the game's detonator sat 3.4 to 3.9 cm from the grip, in the fist. |
| 55 | Not exercised | |
| 56 | Partly | The canopy out of a reel does not swing. The suit from a reel was not tried. |
| 57 | Not exercised | |
| 58 | Partly | Every take of a canopy handle came through the extended reach, 329 to 403 mm from the handle, after a miss. |
| 59 | Not exercised | |
| 60 | Partly | `firm ragdoll: in` and `out` once per spell (13 on the line, 2 under the canopy). No holster was used in a spell. |
| 61 | Partly | Two-handed holds use point joints, with no ring between the hands. |
| 62 to 64 | Not exercised | |
| 65 | Works, with a caveat | Out of the suit the view takes the neutral head over the root, with no clipping. The suit's 45-degree bank carries into the canopy and unwinds over 0.2 s. |
| 66 | Works | Ten standing states missing from the idle list are named. |
| 67 | Partly | The stand, crouch, steps, walk hand-over, jump, and fall all ran. Residuals: the slope knees and the step rate. |
| 68 | Not exercised | The estimator was never switched off; it costs 0.02 ms a frame. |
| 69, 70 | Not exercised | No helicopter. The jet's stick and throttle were in reach (grabs at 23 to 86 mm). |
| 71 to 73 | Not exercised | |
| 74 | Not as intended | One held soldier went into his get-up under the hands (the warnings at `t` 622.64 to 625.87). |
| 75, 76 | Not exercised | |
| 77 | Partly | 13.7 steps a standing minute against the replay's prediction of about 4. The climbing legs work. No driven deck. |
| 78, 79 | Not exercised | |
| 80 | Partly | One punch cracked a pane of the jet's canopy (`t` 300.60). |
| 81, 82 | Not exercised | |
| 83 | Partly | The parked jet's canopy opened from outside by hand three times, but let go at its stop it fell shut, twice. |
| 84 to 88 | Not exercised | |
| 89, 90 | Not verifiable | The draw and holster sounds are logged at debug only. |
| 91, 92 | Works | No sound request at the ejects and knock-outs; 18 seat requests with their usage. |
| 93 | Partly | The red pin ring shows on the grenade's top (`t` 457.0). Its brightening was not checked. |
| 94 | Not exercised | |
| 95 | Works | A grenade passed to the other hand kept its pin until the trigger. |
| 96 | Not exercised | |
| 97 | Not working | Three visits to the mouth with the other fist closed pulled nothing (inferred from the recorded poses). |
| 98 | Works | Three trigger pins. |
| 99 to 106 | Not exercised | |
| 107 | Works | Rifles taken off soldiers at `t` 602.86 and 620.24. |
| 108 | Answered | Both times the grip took the rifle over the soldier. |
| 109, 110 | Works | Grabs of standing soldiers struck none; a gun taken in one hand left the other's alone. |
| 111 to 113 | Not exercised | |
| 114 | Partly | The heavy weapon came off a rack by the snatch, into a hand. |
| 115 to 117 | Not exercised | |
| 118 | Partly | The brake took within one tick and flared from 34.9 to 6.3 m/s, but 70 m up, not low over the ground. |
| 119 | Not exercised | |
| 120, 121 | Works | The brake held with the palms rolled on, and released when they flattened. |
| 122 to 145 | Not exercised | Entering the buggy through a door the hand had opened worked (133). |
| 146 | Partly | The mod started with no missing-registration error. It was never ejected, and F11 was the only F-key pressed. |
| 147 | Not exercised | |
| 148 | Partly | Both modes hold 75 Hz (see "The F11 switch"). The modes differ: in single-pass the darks of distant terrain and trees are lighter, increasingly toward each eye's inner edge (finding 8), and the rocket's debris and smoke sit alike in both eyes (finding 7). The capture harness was not run. |
| 149 | Not exercised | Anti-aliasing stayed off. |
| 150 | Partly | One recenter, the automatic one on gameplay resume (`t` 12.86), still logged as `cause=Manual`. Neither the respawn nor the menus recentered. |
| 151, 152 | Not exercised | Climbs and doors were used, but nothing was compared with the earlier feel. |
| 153 | Partly | Catches, dual pistols, the foregrip, trigger pins, the detonator, and the pouches work. Docking drops the gun while Rico starts to run, and the teeth do not pull. |
| 154 to 157 | Not exercised | |
| 158 | Not exercised | No turn-in-place state played; standing turns are the IK body's steps. |
| 159 | Works | The arm steering is not mirrored and is proportional: 17 to 37 degrees a second left, 3 to 11 right, and pitch both ways. |
| 160 | Partly | The handles sit at the edge of the reach (58). The right pull steered within 0.4 s; the left built up over 2.7 s. |

## Warnings and errors

The log has seven warnings and no errors.

- Settings, 1 (`t` −9.71): the five `controllers.physical_hands.grab_view.*` keys this build does not know, as on 15 December.
- Single-pass, 2 (`t` 3.22, the main menu's first world frame): `per-eye reconstruction declined` for a pass bound to a 256-pixel viewport, and `baked-cb per-eye intercept declined`. They are the same two, at the same moment, as on 15 December, and again the second is the only `baked-cb` line of the session, so the intercept never ran. Nothing visible ties to either.
- Physical hands, 3 (`t` 622.64, 625.66, and 625.87): `the game's get-up ended a hand's hold of a ragdoll`, all one allied soldier on a train wagon. The get-up did not end the holds: the player's release ended the first, and tears at a lag of 0.7 m the other two. The warning fires whenever the character is getting up as a hold ends, whatever ended it (`crates/jc3vr-physical/src/controllers/physical_hands/pickup/held_ragdolls.rs:86`), so its wording overstates. But the soldier did start his get-up while the hand wrote his ragdolling timers every tick, which check 74 says should not happen. ea4f7ebb2's get-up skip is not involved: it runs only for the player (`crates/jc3vr-body/src/hooks/animation/getup.rs:83`).
- Mode, 1 (`t` 699.57): `the seat tables put the character in a vehicle entry or exit, but the mode is not a vehicle` for `S_EXIT_VEHICLE_PARA_DETACHED` under the parachute, after a long press of A bailed out of the buggy at 22 m/s. The mode is right; the seat tables count the detached half of the exit as exiting (`crates/jc3vr-body/src/controllers/roomscale/seat.rs:359`), and that phase lasts until 701.14. Its cost is in "Findings".

INFO lines that report a fault:

- `body frame: the skeleton is not a plausible body`: 109 (the shoulders' width 59, the spine's length 44, and the head beyond the neck's reach 6), against 80 on 15 December. Each lasts a median of 0.11 s, in the grapple lock, jumps, ragdolls, and right after the get-up skips.
- `rig: the root jumped`: 51, against 23, by a median of 8 cm beyond the expected and at most 37 cm (`t` 27.71, a grapple landing).
- `hold: refused: hold: the animation forbids it`: 34, in four bursts, each ending with a gun dropped (see "Findings").
- `physical hands: pickup: a hold was lost: it was torn from the hand`: 22 (20 ragdolls, a door, and a 1,032 kg car body taken as a prop at `t` 60.60), against 1.
- `wingsuit gestures: the last opening request did not open the suit; asking again`: 2 (`t` 244.5 and 273.7), each opening the suit on the retry.
- `snatch: cancelled`: 2 (`t` 522.82 and 727.17), both by opening the grip.

The log's volume: `cb13 eyes` is down to 137 lines, one every 10 s. Now `single_pass:` is 35 percent of the lines and 47 percent of the bytes, most of it the bring-up diagnostics logged every 120th frame (`DIAGNOSTIC_FRAME_CADENCE`, `crates/jc3vr-render/src/stereo/single_pass/mod.rs:514`: 2,531 `pass range` lines of about 1,400 characters each), and `shadows: cascade refits` is 17 percent of the bytes, one line a second in motion. Its levels list also prints two garbage entries past the active cascades.

## Against earlier feedback

What the reviewer has raised in more than one session, or raised last time and is still open, with this take's status. The sessions are named by date; "15 Dec" is [2026-12-15_04-33](../2026-12-15_04-33/philpax_feedback.md), "14 Nov" [2026-11-14_02-05](../2026-11-14_02-05/philpax_feedback.md), and so on.

| Area | Issue | Raised | This take |
|---|---|---|---|
| Body | Straight, unsolved, sliding legs | 14 Nov, 15 Dec | Fixed: the knees bend in 97 percent of standing passes, and the feet stay planted. New residuals: deep knees on slopes and a high step rate. |
| Body | The camera and the head detaching at landings and get-ups | 14 Nov, 15 Dec | Fixed: the fast-fall kneel and the get-up are skipped. New: the get-up's blend-in still plays, then the view rises 1 m in a third of a second. |
| Body | The camera inside the body | 9 Nov, 10 Nov, 14 Nov, 15 Dec | Much reduced on foot, in falls, in ground reels, and in get-ups (falls: about 1 percent of frames, against 34 percent). Still open in ragdolls and locked reels. |
| Body | The waist twisting against the view; more chest in view after landings | 9 Nov, 10 Nov, 14 Nov, 15 Dec | Fixed in the data: the twist peaks at 34 degrees looking down, and the chest sits as low in landings and stops as in the idle. |
| Body | Death and ragdolls seen from inside | 14 Nov, 15 Dec | Still open, with shards in the near-field collapse (`t` 882 to 883). |
| Flight | Speed lost entering a swing; lurches at the lock | 7 Nov, 9 Nov, 10 Nov, 14 Nov, 15 Dec | Fixed: the redirect keeps the speed on 7 of 13 locks and caps it on short lines, with no discontinuity. |
| Flight | Speed lost at the release | 7 Nov, 9 Nov, 14 Nov, 15 Dec | Partly: the release keeps the speed for 0.2 s, then the fall halves it within 0.5 s. |
| Flight | The body stretching and teleporting on the line and canopy | 15 Dec | Fixed: nothing stretches in 15 spells. |
| Flight | Swings driven into the ground | 14 Nov | Recurs, in 5 of 13 locks. |
| Flight | The camera clipping into the body on the line | 14 Nov, 15 Dec | Recurs: the view rides the animated head into the collar. |
| Flight | The overhead hang, inverted or frozen | 10 Nov, 14 Nov, 15 Dec | Not exercised; the steep reel's lean is capped at 30 degrees. |
| Flight | The grapple into the wingsuit: failing, slow, or losing speed | 9 Nov, 10 Nov, 14 Nov, 15 Dec | Not exercised from a reel. Eight of ten suit flights crashed, most from low openings. |
| Flight | The view's pitch and roll at the suit's and canopy's openings | 9 Nov, 10 Nov, 14 Nov | Mostly fixed (at most 6 degrees a tick). New: the suit's bank rolls the view up to 92 degrees beyond the head. |
| Flight | Snatch failures | 9 Nov, 10 Nov, 14 Nov | Fixed: 8 of 8 caught. |
| Flight | The air brake not discoverable | 15 Dec | Works (`t` 1066.11). |
| Hands | Holding and dragging soldiers | 7 Nov, 9 Nov (both), 10 Nov 17:07, 14 Nov, 15 Dec | The flicker is fixed, but the holds are now torn in about a second: a regression in use. |
| Hands | Guns dropped when holstering is refused | 9 Nov, 10 Nov, 14 Nov, 15 Dec | Still open: four drops, each while Rico started or stopped a run. |
| Hands | Two detonators, off the hand, or upside down | 9 Nov, 10 Nov, 14 Nov, 15 Dec | Fixed: one detonator, in the fist. |
| Hands | The charge in hand staying after a detonation | 14 Nov | Not met: gone after each of seven. |
| Hands | The grenade's pin by the teeth | 15 Dec | Not working (inferred). |
| Hands | The grapple fist drawing holstered guns | 14 Nov, 15 Dec | Fixed. |
| Hands | The magazine pull | 9 Nov, 10 Nov, 14 Nov, 15 Dec | Not exercised; knock-outs work. |
| Hands | Car doors and hoods | 7 Nov, 10 Nov, 14 Nov, 15 Dec | Doors work by the handle; one torn at its stop. No hood. |
| Vehicles | The view through entries and exits | 9 Nov, 14 Nov, 15 Dec | Entries fixed as far as exercised (2.5 and 5.3 degrees off at the end). New: the parachute bail's steps chase the head under the canopy. |
| Vehicles | The stunt position or a roof turning the view | 9 Nov, 10 Nov, 14 Nov, 15 Dec | Recurs by a new path: a grapple reel onto the train's roof turns the view 140 degrees. A jump onto a roof keeps the heading. |
| Vehicles | Vehicles sinking or exploding under the player | 15 Dec | The capsules' part is fixed. The jet's explosion came from the player's own missile. No F1 car or bike. |
| Vehicles | Cockpit controls out of reach | 7 Nov, 9 Nov, 10 Nov, 14 Nov | The jet's were in reach. A missed throttle grab drew the hip SMG instead. |
| Rendering | Single-pass particle placement and the distortion around explosions | 15 Dec | Muzzle flashes fixed. Explosions and the heat haze not fixed. |
| Rendering | Shadows detached from their objects, or changing with the view | 10 Nov, 14 Nov, 15 Dec | Detached shadows: not exercised, and not explained by finding 8 (those takes were multipass). The 15 December bridge shadow changing with the view (a single-pass take) may be finding 8. The every-frame shadow A/B has still not been run. |
| Rendering | The menu's bars, its dim on the panel only, and no blur behind it | 15 Dec | The pause menu's bars are gone and the confirm box dims the whole view. The map and the confirm box blur; the pause root only softens the distance. A dark strip remains below the main menu's list. |
| Rendering | The desaturation only in the centre | 15 Dec | Fixed. |
| Frontend | The loading panel following the head, and its swing | 14 Nov, 15 Dec | Fixed: held in the room with no swing. |
| Frontend | The main menu inverted and in third person | 15 Dec | Fixed: first person, turning with the head. |
| Timing | Loading frame drops | 15 Dec | The game still loads at 25 fps; the panel is now in the room. |
| Timing | Hitches in play | 7 Nov, 10 Nov, 15 Dec | Fewer and shorter in single-pass. New: the desktop mirror's stalls, and multipass hitches. |
| Tooling | An easy switch between single-pass and multipass | 15 Dec | Done: F11, used 35 times. |

## Findings in the take

What the data shows that the reviewer may or may not have noticed, by area, the likeliest to have been noticed first.

### Hands

1. **Soldiers cannot be held: 20 of 22 ragdoll holds were torn after a median 0.98 s** (`t` 571 to 635, 724). The grabbed bone barely moves while the hand's lag grows to 0.6 to 1.0 m, with the drive at 5 to 40 percent of its strength (`max_injected_mps=1.8`). The likely cap is `constrained_slack_m = 0.06` in `data/hands/bodies.toml`, from the 15 December flicker fix (2cb365f5c), which limits the pull on an assembly to roughly 160 N; the strain rule then tears the hold after 0.4 s (`crates/jc3vr-physical/src/controllers/physical_hands/grasp.rs:222`). That the cap is the cause is inferred. On 15 December the flickering hold of a rider lasted 4.9 s. The reviewer grabbed the same two soldiers on the wagon 11 times in 41 s.
2. **Letting a gun go at a holster while Rico starts or stops a run drops it** (`t` 133.4, 174.1, 1133.6, and 1257.1). The socket draws the gun in, the dock is refused on every tick for 0.24 to 0.37 s because [`Inventory::GetAnimationAllowsHolstering`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/character::inventory::Inventory##func-GetAnimationAllowsHolstering) is false in `S_RUN_START_0`, `S_MOVE_NON_COMBAT`, and `S_RUN_TO_STOP_TURN_0`, and the gun falls. The player grappled three back.
3. **The grenade's pin never comes out by the teeth** (`t` 457.14, 469.98, and 472.91). A reconstruction from the recorded head and grip poses puts the pin within the mouth's radius for 0.23 to 0.59 s on each visit, with the other fist closed, which by `crates/jc3vr-weapons/src/controllers/weapons/grenade/pin.rs:203` should pull it, yet no `grenade: the teeth` line of any kind appears. All three were with a grenade passed from the other hand. Inferred, since the reconstruction uses the raw grip poses.
4. **A charge in the hand disappears with every detonation**, seven of seven from `t` 420.55: the act's detonator shows in the fist, and afterwards the hand is empty.
5. **The pistol pair was not split again after the respawn** (`t` 337.87): `the respawn of one pistol` bound only the right hip, and the left stayed empty until the first F11 switch's loadout reset at 991.69.
6. **Three missed grabs at the C4 pouch while standing** (`t` 705.77 to 708.17), each 60 to 85 mm short.

### Rendering and the frontend

7. **In single-pass, explosion particles sit at one eye-local position in both eyes.** At `t` 1348.40 to 1348.94 the rocket's smoke trails are at the same place in both eyes, within 5 px, while the clouds behind shift 120 to 160 px, and the smoke is much denser in the right eye; in multipass at 1349.3 to 1349.9 they shift with the scene and match. The C4 flames at 735.4 and the dust at 421.45 behave the same. The particle range's draw counts do not change with the smoke on screen, so these draws are outside the routed ranges or reach an unhooked entry point. One candidate, not established, is the engine's low-resolution particle pass ([`LRParticleRenderPass::Draw`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/graphics_engine::render_pass::LRParticleRenderPass##func-Draw), in [`RP_PARTICLE_LOWRES`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/graphics_engine::render_engine::RenderPassId##variant-RP_PARTICLE_LOWRES)), which nothing in the render crate names. This is the comparison the reviewer toggled over fastest.
8. **In single-pass, distant terrain and trees are shaded lighter toward each eye's inner edge.** The reviewer's comparisons at `t` 997 and 1237 straddle switches (see "Reviewer's answers"). The shadows themselves do not change: their shapes, positions, resolution, and cascade boundaries match, the cascade fit, the shadow maps, and the PCF patch are the same in both modes, and every `shadows: cascade refits` line reads alike. What changes is the shading of distant and mid-distance terrain and vegetation: in single-pass their darks (shadowed slopes, canopies, and the ground under trees) are up to about 7 grey levels lighter, with about a quarter less contrast, growing from nothing at each eye's outer edge to the most at its inner edge, so the two eyes disagree about the same distant point. The sky, the near ground, and lit faces do not change, and multipass keeps a tracked patch's contrast across the eye. The pattern fits light added along each pixel's view ray with a ray that is right at the outer edge and increasingly wrong toward the seam; the leading suspect is the volumetric fog's per-eye split (`crates/jc3vr-render/src/hooks/graphics_engine/screen/fog_volume.rs:103`), and the atmospheric scattering is less likely because it shades the sky too. Which pass it is has not been established; the capture harness, comparing the eyes after each pass at the 997 lake view, would name it.
9. **The heat haze still breaks at each eye's centre column** (`t` 421.15 to 421.35), and at 735.4 it shows a striped copy of a container, although the pixel-shader rewrite logs its shaders at startup and at each switch.
10. **The first F11 switch stalled for about 1.8 s and released every weapon.** At `t` 991.593 the controller state published `scheme: "gamepad"` for one frame, which set off `inventory: released every weapon why="the controllers are not in use"` and a loadout reset. The guns were holstered, so nothing was lost. The other 34 switches did neither.
11. **A white flash at the end of the respawn load** (`t` 339.21 to 339.33): the world overexposed to near white for a few frames, with the loading image drawn over it for about 0.1 s after the panel went back to following the head.
12. **The main menu's first frames cut through another viewpoint** (`t` 3.226 to 3.311, the camera moving 2.5 m in a frame and showing the menu scene's red car), and **a dark slanted strip** remains below the menu's list in both eyes (`t` 4).
13. **A world marker's teal backdrop shows in the right eye only** ("VAL DE MAR", `t` 1233.9), in both modes.
14. **The pause root's blur leaves the near ground sharp** (`t` 1439.5): the distance is softened and the dim is light, while the map and the confirm box blur the whole view.

### Body and the camera

15. **A 176-degree view swing in 0.45 s at the wingsuit's recovery from a ragdoll** (`t` 879.80 to 880.29), with the head still. The thrown body's held heading was released 163 degrees from Rico's, and a recenter rebased the cockpit by 158 degrees. No large-turn line fired, because no single tick passed 25 degrees.
16. **Ragdolls are still seen from inside**, 33 of the 87 near-field lines. At `t` 876.9 to 883.9 the jacket and pack fill the view, and at 882 to 883 stretched dark triangles converge on a point, which looks like the near-field collapse (`crates/jc3vr-body/src/controllers/locomotion/near_field.rs`) pulling some vertices and not their neighbours. Inferred: nothing records whether the hide was on.
17. **The get-up skip plays the blend-in first, then lifts the view 1 m in 0.26 to 0.37 s** while the body turns up to 150 degrees under it (`t` 62.8, 201.0, and 883.8). During the blend-in the eye comes within 4 to 9 cm of the neck.
18. **Single-frame view jumps of 0.7 to 1.0 m** in wingsuit-crash ragdolls (`t` 292.33, 292.69, 934.17, 934.57, and 940.47).
19. **Deep knees on slopes**: a planted foot whose target sits 15 to 28 cm above the root's floor bends its knee 60 to 85 degrees for whole spells while the player stands upright (`t` 951 to 975, 1158 to 1168), and at 1227 to 1237 both knees bend with no drop in the pelvis.
20. **The standing body steps 13.7 times a standing minute**, and up to 63 on a slope (`t` 976.7 to 989.3), against the replay's prediction of about 4.

### Flight

21. **A low lock's redirect drives Rico into the ground** in 5 of 13 locks (`t` 32.44, 72.78, 809.45, 894.92, and 1186.58). Entered 3 to 7 m up with the hook 4 to 51 degrees above level, the arc under the hook bottoms out 10 to 25 m below the ground, and Rico hits it within 0.35 to 1.6 s, falling from 31 to about 13 m/s. The redirect plans the arc from the line and the bearable acceleration alone (`crates/jc3vr-grapple/src/grapple/physical/lock/redirect.rs:74`).
22. **In the lock the view rides the animated head into Rico's collar** (`t` 180.60; 13 near-field lines in locks, down to 1.4 cm). The lock is among the cases that hold the view over the root (`crates/jc3vr-body/src/controllers/body/procedural/authority.rs:203`), yet in 13 locks the view never switched to the root. Why is not established.
23. **The wingsuit's view banks with Rico, up to 92 degrees beyond the player's head** (`t` 191.27 to 191.80; 52 degrees at 1071.3, carried into the canopy).
24. **A release keeps its speed for 0.2 s, then the fall halves it within 0.5 s** (`t` 84.04: 30.8 to 12.9 m/s in 0.38 s), and rising releases lose vertical speed at about twice gravity. The carried cap does not explain it; the fall's drag likely does (inferred).
25. **The view rises 1.2 to 2.2 m relative to Rico just after a release** (`t` 157.24 to 157.96, 78.31 to 78.90), as `S_JC_REEL_IN_TO_FALLING_*` lifts the head from the reel's low pose.
26. **The suit's close gesture was refused with no log line** (`t` 192.52), probably by the game's speed and height gate, and the steering read zero for 2.8 s before the crash at 197.86. Eight of ten suit flights crashed; four of them opened from small jumps 2.6 to 3.8 m up and crashed about a second later.
27. **The canopy's handles are reachable only at the edge of the extended reach**, 329 to 403 mm from the handle's centre, each after a miss.

### Vehicles

28. **A grapple reel onto the moving train's roof swings the view about 140 degrees in 1.1 s** (`t` 1216.67 to 1217.75), with neither stick touched until 1217.52 and the head nearly still. The reel's end turned Rico 124 degrees, and the grapple's view filter blended that turn back into the view over its release, because the hand-off that turns the body under the held view instead runs only for an on-foot landing (`crates/jc3vr-grapple/src/grapple/mod.rs:107`, `:152`). The reel onto the parked jet (295.6) drifted 13 degrees the same way.
29. **After the parachute bail, the view's entry and exit steps chase the head under the canopy** (`t` 699.70 to 701.21): +7, +24, +28, and −19.5 degrees as the player looked around, with the HUD panel fading and snapping twice, because the steps follow the seat phase that outlives the vehicle (`crates/jc3vr-gameplay/src/controllers/register_head_pose.rs:95`).
30. **The jet's canopy slams shut when let go at its stop** (`t` 302.26 to 302.93 and 305.10 to 306.55), at 164 and 254 degrees a second, with no hand near. Inferred: let go past its stop, it rebounds, the rebound reads as a hard closing, and the support yields.
31. **Reaching for the jet's throttle drew the hip SMG**, which the hand then threw out of the cockpit (`t` 321.97 to 322.79): the fist missed the throttle by 21 mm and the closed hand took the left hip socket at 198 mm.
32. **The jet rolled and exploded from the player's own missile.** The left B fired its secondary weapon into a barrier in front of it at `t` 320.60, the blast pushed it to 6.7 m/s in one step, and it rolled down a slope onto its back and exploded at 330.06. No mod body was in the world. The jet's applied steering (acceleration, brake, and turn) then read (−1, +1, 0) for 2.3 s after the hand let go of the throttle (323.85 to 326.14), which may be a hand-driven control latching its last value. The buggy also stopped dead twice from about 7 m/s while steered by hand (675.79, 683.21), cause not established.

## Questions for the reviewer

- At the comparisons at `t` 990 to 1038 (the lake), 1204 (a road), and 1234 to 1241 (over the base), what were you comparing? The video shows no difference there. At 1349 to 1381, was it the rocket's smoke and trails?
- The soldiers on the wagon (`t` 594 to 635): were you holding them up or dragging them, and should one hand drag a 100 kg body? That decides between a stronger pull and a gentler tear rule.
- Were `t` 457, 470, and 473 attempts to pull the pin with your teeth?
- At the low locks (`t` 32.44, 72.78, 809.45, and 894.92), what should the swing do about the ground: lift its arc, shorten the line, skip the redirect, or skid?
- Was the wingsuit's roll in turns (about 90 degrees at `t` 191.3) bearable, and should the view keep any of Rico's bank?
- Landing on the train facing backward (`t` 1216.7): should the view keep where you looked, with Rico turning under it, or turn with Rico?
- After the get-up skips (`t` 62.8, 201.0, and 883.8), was the 1 m rise with the body turning under you uncomfortable, and did you see the dark shards at 882 to 883?
- At `t` 945 to 978, was the desktop mirror's window in view on the monitor, and did the headset judder? And did the game's sound feel late?

## Reviewer's answers

Given on 18 December, after the questions above.

- **The F11 comparisons.** The reviewer compared the distant shadows of the landscape and the rock on the left at `t` 997.048 and 997.198, probably shadows at 1204, the landscape's and the trees' shadows at 1237.30 and 1237.40 (most visible in the centre third of the view), and the places of the smoke, grenades, and explosions at 1348.96 and 1349.06 and at 1380.077 and 1380.177. Each pair straddles a switch. Through the stream frame Rerun shows at each time (`locate.py`, "The time base"), 997.048 shows the frozen image of multipass game frame 73617 and 997.198 single-pass frame 73623, and 1237.30 shows the frozen multipass frame 91211 and 1237.40 single-pass frame 91219; at 1204 Rerun shows single-pass, just before the switch to multipass at 1204.36. The first reading of these pairs mapped the times through a fixed video offset and took both frames of each pair for multipass; that was wrong. The difference the reviewer saw is finding 8: the shadows match, and single-pass lightens the darks of distant terrain and trees toward each eye's inner edge, which is the centre third of the view. The 1380 pair (multipass game frame 101555, single-pass 101564) confirms finding 7: the rocket's debris and flash sit about 55 px apart between the eyes in multipass, as distant objects should, and at the same eye-local place in both eyes in single-pass.
- **Holding soldiers.** One hand should be able to drag a soldier (at 594 the reviewer was pulling one off the wagon), and two hands should be able to carry one; carrying did not work with any consistency. The fix is therefore a stronger pull on a held assembly, not only a gentler tear rule.
- **The teeth.** `t` 457, 470, and 473 were attempts, and nothing happened: the teeth path is broken, not merely hard to trigger (finding 3).
- **Low swings.** To be discussed. The reviewer sees the lock doing double duty: a pendulum from a fixed point, and an accelerated, Spider-Man-style swing. One proposal is to let the wingsuit's thrusters boost a swing.
- **The wingsuit's roll.** All of it is fine; finding 23 needs no change.
- **The train roof.** The reviewer asks why Rico turns around at all, and expects to stay facing about where he was looking. The game has no authored facing for a stunt area: the reel's turn ([`NStateTask_ReelIn::UpdateMotion`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/equipment::grappling_hook::NStateTask_ReelIn##func-UpdateMotion)) aims Rico along the reel's own direction, toward the entry the game chooses on the area each tick ([`VehicleGrapplePointProxy::UpdateVehicleReelInEntrySelection`](https://ferrobrew.github.io/pyxis/#/JustCause3_Steam_20206564/item/equipment::grapple_point_proxy::VehicleGrapplePointProxy##func-UpdateVehicleReelInEntrySelection)), and the landing keeps the yaw he arrives with. On the train he crossed the roof at 28.6 m/s relative to the car and passed the entry, the entry was chosen again behind him, and the reel pulled him 12.6 m back along the roof, turning him to face it. Done: while the view is held through a reel onto a vehicle other than a helicopter, the reel's turn takes the view's held heading at the reel's elevation, so Rico lands facing where the view does and the release has nothing to hand back ([grapple.md, "Comfort"](../../mod/grapple/grapple.md#comfort)). The reel's path is still the game's, so an overshoot still carries him back along the roof, now facing the view. The analysis is in `scratchpad/analysis/session1218/stunt-facing/notes.md`, with draft bindings for the entry selection.
- **The get-up.** The rise, the body turning under the view, and the shards at 882 to 883 were all noticed. The reviewer asks for an instant recovery, keeping the ragdoll with the view on its head. Done: the blend-in's first update is given the whole blend, with its destination stood upright facing where the body is steered, and the machine leaves the blend-in for the idle on that tick; the view cuts to the root as the case leaves the ragdoll's head and holds it there while the idle's pose rises under it ([locomotion.md, "Authored motions that are skipped"](../../mod/body/locomotion.md#authored-motions-that-are-skipped)). The ragdoll and its pose matching still play. The shards are not addressed.
- **The mirror and the sound.** Neither was noticed. The reviewer wondered whether `t` 945 to 978 was the F11 toggling; it came just before it, at the lake lookout, as the first press was at 990.44. What made the mirror's present block there is not established.

Given later on 18 December, to the follow-up questions.

- **The charge after a detonation.** Fine as it is: the charge in the hand need not stay (finding 4 needs no change).
- **The jet's canopy.** The reviewer let go of it expecting it to stay open, so its slamming shut (finding 30) is a fault in the canopy's support.
- **The view under the parachute after the buggy bail.** Its snapping bothered the reviewer (finding 29).
- **The train's roof.** The backward slide after an overshoot is worth fixing, beyond the facing.
- **The low wingsuit openings.** They are annoying: the opening seems to add downward velocity, which feels bad in the headset, and should be suppressed. The view's transition is poor too: at `t` 922 the camera clips into the body and its pitch moves oddly. The head's pitch should hold steady through the transition, compensating for the head's frame turning between upright and prone.
- **Carrying a soldier.** One hand drags; two hands lift the body clear of the ground.
- **Swinging from where Rico is.** Undecided. One idea: reuse the game's tether between two objects, where the line stays on the wrist until a second target is picked; jumping into the air in that state would stiffen the line into a swing. It would have a switch.
- **Priorities.** None: all of the open items are to be worked on. The reviewer writes `philpax_feedback.md` before the area reports and the next checklist.

Given on 19 December, with the feedback, to the design questions it raised.

- **The camera and the body.** Where the game's animation drives the body (a reel's fall, the wingsuit and its openings, a ragdoll), the view rides the body's pitch, eased; yaw and roll stay as they are. In a ragdoll the view also follows the head's position tightly, so the throw and the tumble are felt.
- **The main menu.** Rico stands in the idle with the IK body following the player rather than leaning in the front end's pose, and the menu's panel recentres in front of the view once loaded.
- **Throwing.** Measure the releases against where the throws landed first, then add a mild assist.
- **Glass.** Intact glass stops the hand, with a contact buzz; only a strike above a speed threshold cracks or breaks it.
- **Doors.** A grip on a door's top edge or window frame climbs rather than swings the door, and walking into an open doorway, facing in, enters the vehicle, with the door-opening clip skipped when the door is already open.
- **Long heavy props.** A long prop's moment limits one hand: held near one end, the far end drags or pivots down, and two hands spread along it lift it.
- **The end of a load.** The follow panel's leftover loading movie is dropped the moment gameplay starts; no fade.
- **Logs and recordings.** Per-frame and per-tick streams (presentation joints, animation keyframes, and the like) go to the tracking recording only; the session log keeps events, changes, warnings, and periodic summaries.
- **Directional walking from the estimate.** An offline research spike first: replay takes with the estimate driving the legs while walking, and report feasibility before any runtime change.

## Logging gaps

- **Frame timing.** The mirror's stalls show only in its slot: log the present's time when it exceeds a display period, with the window's state. Nothing records the graphics card's time per frame: write the frame marker's GPU period into `frames.jsonl`. The stereo mode is not on the frame: add it to each `frames.jsonl` line and `active=` to every shader reload line.
- **Clocks.** The tracking, the pacer, and the audio run on the performance counter and the log on UTC, 40 ppm apart. Write the tracking's `time_ns` on each `frames.jsonl` line, and pace the stream on the display's predicted time, which also removes the repeat waves. Log the loopback's latency at the take's start.
- **The camera against the body.** The camera and the drawn pose come from different ticks, which at 30 m/s is about 1 m of error, and the controller state's `root.position` stays frozen in the air (stale in 47 percent of jump frames and 74 percent of traversal frames). Carry the pose pass on the controller state, or the tick's camera on the `Final` pose event, and record the character's position for the camera's tick.
- **View swings.** The large-turn line fires per tick at 25 degrees and misses sustained swings like `t` 879.8: add a windowed line for more than 90 degrees in 0.5 s without the head. Log the grapple filter's release (the held yaw returned, and why the hand-off did not run), the root hold's eligibility in the lock, and a line when the eye's roll exceeds the headset's by 30 degrees.
- **The near-field hide.** Record whether the collapse is on and which bones it collapsed.
- **Holds.** A tear logs no measure: add the lag, the approach speed, and which rule tore it. Log an NPC's get-up state when a hold begins and when it rises during one. Log a holster refusal once per attraction with the body state, instead of on every tick.
- **The teeth and the gun sounds.** Raise the teeth's `Passed` outcome and `hold: played the gun's sound` to info, with the visit's closest distance.
- **The charge after a detonation.** Log the pouch count and where the held charge went.
- **The wingsuit and the canopy.** Log a refused close like a refused opening, the end of a suit flight with its reason, and the canopy handles' offsets and peak pulls.
- **Vehicles.** Log the player's vehicle (model, class, and seat) on every entry, exit, and roof; the canopy support's state changes; a door tear's angle and limit; the seat phase and clip state on each view step; and a sudden velocity change of the occupied vehicle.
- **Rendering.** On each F11 press, save a full-resolution eye pair from before and after the switch. Log the particle draws the detours see per shader and pass, record an `effect spawned` event for explosions with their world position, add the pass to `per-eye reconstruction declined`, log the depth of field's distances with the menu override, and print the cascade levels only up to `active`.
- **Noise.** Throttle the single-pass bring-up lines and the shadow refits, and log `a weapon's pickup credited its stored rounds` only when the reserve changes (86 lines in 2 s).
- **The view scan.** Decode with `-fps_mode passthrough` and take each frame's time from `frame_map.jsonl`.
