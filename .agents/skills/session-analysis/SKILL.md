---
description: Analyse a jc3vr headset playtest session. Prepare the take (time base, annotated log, tracking dump), write the initial harvest against the previous round's checklist and the earlier sessions' feedback, preallocate the reviewer's feedback file, and later turn that feedback into area reports and the next session's checklist. Use when asked to analyse the latest session, a take, or the reviewer's session feedback.
polytoken:
  tags: [sessions, analysis, jc3]
---

# Analysing a headset session

A session is one launch of the game with the mod. It is played in the headset by the reviewer and
recorded, and its analysis lives in `docs/sessions/<YYYY-MM-DD_HH-MM>/`, named after the
session's stamp. The analysis runs in rounds:

1. **Prepare** the take: the time base, the annotated log, and the dump (below).
2. **Initial harvest**, before the reviewer's feedback exists: what the take shows, checked
   against the previous round's checklist and the earlier sessions' feedback. Write `README.md` and
   `timeline.txt`, and preallocate `philpax_feedback.md` for the reviewer to fill in.
3. **Feedback analysis**, once the reviewer has written `philpax_feedback.md`: one report per area
   in `feedback/<area>.md`, with the questions it raises answered by the reviewer.
4. **Fixes**, as ordinary commits.
5. **The checklist**: there is one, `docs/sessions/2026-12-18_03-26/next-session.md`, kept up to date
   rather than started again: take out what the take showed done or stale, add the new work, keep the
   route within two hours, and never renumber a check, since the marks are kept by number.

Each round is its own commit, after the user agrees (the `committing` skill). The sessions'
documents are not rewritten after their round, apart from the checklist and recording the reviewer's answers and the
fixes' status in the round's own files.

## Where things are

- `sessions/<YYYY-MM-DD_HH-MM-SS_mmm>/` (gitignored; layout in `docs/mod/sessions.md`):
  `session.log`, `crash.log`, and `recordings/<take stamp>/` with `tracking.jc3trk`,
  `frames.jsonl` (one line per game frame: wall clock, predicted display time, views, timing),
  `frame_map.jsonl` (video frame to game frame, with repeats), `stream.json`, `video.mkv`,
  `take.rrd`, `rerun.log`, and `view-scan.md`.
- `docs/sessions/<name>/`: `README.md` (the harvest, and later pointers to the reports),
  `philpax_feedback.md` (the reviewer's notes, verbatim), `feedback/<area>.md`,
  `next-session.md`, `view-scan.md`, and the uncommitted `timeline.txt` and `log_annot.txt`
  (`docs/sessions/.gitignore` ignores `*/*.txt`).
- `docs/sessions/2026-12-15_04-33/` is the most complete example of every file; read its
  `README.md` and one `feedback/` report before writing either.
- Scratch work goes in `scratchpad/analysis/<name>/` (excluded from git).

## Prepare

```sh
python3 -I .agents/skills/session-analysis/scripts/prepare_session.py [sessions/<stamp>] [--take <stamp>] [--no-dump]
```

It defaults to the newest session, builds `tracking-synth` if needed, and writes
`log_annot.txt`, the copied `view-scan.md`, the empty `philpax_feedback.md` (never overwritten),
`scratchpad/analysis/<name>/dump.txt` (the full text dump, about 450 KB per second of take), and
`timebase.json`. It prints the build, the time base, the log's span, the crash, the take markers,
the checklist lines, and whether the view scan's frame count matches the video's.

The full harvest of a 24-minute take with seven area subagents took about 25 minutes of wall
clock, each subagent running 15 to 27 minutes in parallel.

The time base, used everywhere in the docs:

- `t` is the Rerun `recording` timeline: seconds since the tracking recording's start. The script
  anchors it by finding the first tracked frame's display time in `frames.jsonl`. Negative `t` is
  loading, before the player existed; only the video, `frames.jsonl`, and the log cover it.
- The video's time is roughly `t` plus the printed offset (from `stream.json`'s
  `video_start_unix_ms`). Use it to find a stretch, never to decide which frame shows what.
- **The reviewer's times are Rerun's.** An export made from 18 December's overnight work on
  places each stream frame at the recording time of the game frame `frame_map.jsonl` names for it,
  so Rerun's image at `t` depicts the game frame tracked at `t` (or the latest earlier one the
  recorder captured: a stream frame that repeats the one before is not placed, so the viewer keeps
  the older image through a stall). Its `rerun.log` has the line `the video's frames are placed at
  the game frames they show`. An earlier export (the 15 and 18 December takes' `take.rrd`) placed
  each frame by its index on the wall clock, which drifts against the tracking clock by tens of
  ppm (57 ms over 24 minutes on 18 December) and shows an image from 80 to 110 ms after `t`, and
  through a stall (an F11 switch, a load) an image from before it; the recorder's readback ring
  holds two frames. Before reading anything into what the reviewer saw at a time, run
  `python3 -I .agents/skills/session-analysis/scripts/locate.py [--wall-clock] <take> <t>...`:
  it prints the stream frame and video time Rerun showed and the game frame that image depicts,
  and `--wall-clock` reproduces the old placement for an old export. Decide the state (a stereo
  mode, a menu) from that game frame. On 18 December a fixed offset put both frames of each
  single-pass/multipass pair in one mode, and the harvest wrongly told the reviewer that a
  difference they saw was not there.
- The script's "frame-exact" offset is the video time of the frame that shows the game at `t`,
  for the opposite question: where in the video a moment of the tracking is.
- A log line's `t` (UTC less t0) is off from the tracking's by the same drift.

Then check:

- **The build.** The log's `jc3vr startup build=` is a local build time. Find the commit with
  `git log --date=iso`; commits made just after a build were usually the tree it was built from.
  Name the commit in the README's first line, and cite code at that commit.
- **The crash.** An access violation in `cudart64_55.dll` under `gfsdk_waveworks.win64.dll` is the
  game's known WaveWorks crash (CONTRIBUTING.md): note it and move on. Anything else is a finding.
- **Take markers and checklist lines.** `director: take marker N` lines are the reviewer's F-key
  marks; the F11 ones flip single-pass and multipass stereo, so each cluster is an A/B comparison
  of something on screen and is worth frames from both sides. A marker names the mode switched
  to, and the switch lands on the next long frame (300 ms or so in `frames.jsonl`'s `timing`),
  whose own image is already in the new mode. Compare full-resolution crops of the same region
  well inside each mode's window; the A/B differences can be subtle (a few grey levels). Checklist lines (`checklist`) mean
  checks were marked deliberately; without them the checks table says what the take covered
  incidentally.
- **The view scan.** It decodes with `-fps_mode passthrough`, so its frame count is the video's:
  `prepare_session.py` checks it against `frame_map.jsonl`, and the scan's count of frames skipped
  as repeats against the map's. A count near the video's duration times 1000 means an old scan
  decoded the variable-rate container at its nominal 1000 fps, one image 13 or 14 times, and its
  flash counts are meaningless (every harvest from 15 December to the 18 December take's first
  scan; the 15 December times were also halved by a fixed 60 fps). A report with no "skipped as
  the repeat" clause is from the old scan: rerun `scripts/rerun_take.sh <take>` or `tracking-synth
  scan-view` (about a minute). Flash times are the game frame's recording time through the map, so
  a flash's recording time is Rerun's `t`. Look at the frames before believing a flash: a fast
  tumble in the wingsuit scored 32 on 18 December without being one.
- **The body scan.** `body-scan.md` (and `body-scan.json`) lists the episodes where the camera
  clipped into Rico's body, the body filled the view, the eye was detached from the drawn head, or
  the camera looked through the head; see "The camera and the body" below. The
  prepare script copies it beside the view scan, running `tracking-synth scan-body` when the take
  has none, and prints the episode count and the worst few.

## The camera and the body

The reviewer has reported the camera inside Rico's body, or the body in the way of the view, in
nearly every session (9, 10, and 14 November, 15 December). Treat it as a standing check of every
take, not only of the moments the reviewer names.

**Detecting it.** `tracking-synth scan-body` (`docs/mod/testing/rerun.md`, "Scanning for the body
in the view"; `scripts/rerun_take.sh` runs it after the view scan) builds Rico's drawn body as
capsules along the recorded `Final` bones, leaves out the head and neck where the camera lives,
and measures each input tick's camera against the pose pass of the same tick. It flags four
signals; an episode names each one it holds in its kind, joined by `+` (`clip+obscure`,
`detached+head`):

- **Clip:** the eye inside the torso, a leg, or an upper arm while looking into it.
- **Obscure:** the torso or the legs filling part of the central view where seeing one's own body
  is not ordinary: near or above the horizon, from the inside, within a hand's width, or the
  torso's back. Looking down at one's own chest and legs while standing does not count.
- **Detached:** the eye 0.5 m or more from the drawn head's eyes (12 cm up and 6.5 cm forward of
  the head bone, in the bone's frame). The body is somewhere else than the view: a canopy's opening
  that pulls the body 1.2 m off the eye (18 December, `t` 1071.83), a landing slide after a reel, a
  get-up, a drawn body stretched past the format's range. The reviewer describes it as the body or
  legs off to one side of the frame, or "strange things about the placement of my head".
- **Head:** the eye at the collar (within 18 cm of the upper torso's joints) with the camera 50
  degrees or more from the drawn head's facing. The head is not drawn around an eye there, so the
  camera looks through its inside or past its back: the wingsuit climb at 192.443 on 18 December
  (55 degrees), the fast-fall landings of 15 December. The reviewer reports it as camera-body
  clipping where the other signals see nothing in the view.

Each episode carries its start and end `t`, kind, least clearance and segment, peak obscured
share and what caused it, the peak eye distance from the drawn head's eyes and the peak head
angle, the body's, the camera's, and the drawn head's pitch at the worst sample, the mode,
traversal, follow mode, rule state, and hand-over case, and the worst sample's video time and
stream frame (the same frame `locate.py` gives). The report counts episodes by mode and by rule
state first. Tuned on the 15 and 18 December takes, it catches the reported cases and flags 0.03
percent of the plain on-foot samples (the hand-over case `on foot`, no traversal) by clip or
obscure, 0.3 by detached (the landing slide after a reel), and 0.06 by head on the 18 December
take (1.2 and 0.9 on the 15 December take, in its fast-fall landings), so look at the top
episodes' frames before believing them. The new signals rank low by severity (a reported
detachment was the 23rd of 95 episodes and a reported head case the 58th): find the reviewer's
`t` in the list, as the "Not in the feedback" pass does, rather than reading the top. Passes whose
bones fell outside the format's range (a stretched firm ragdoll) have no body and are skipped; the
report counts them, and the scan cannot see those moments. `scan-body --samples` writes every
sample, with the eye in the head bone's frame and the head angle, for tuning a threshold against a
take.

**The usual cause.** The view keeps a level horizon (the head held over the root, or the followed
head kept upright) while the body moves into it: the body pitches up in a reel, a swing, a
ragdoll, a get-up, or a wingsuit opening; the legs swing up in front; or the camera ends up inside
or behind the torso as the body turns or rises under it. Group the episodes by rule state and case:
a state that recurs is one cause.

**Fixing it, case by case.** The default fix is to let the camera ride the body's motion: when a
movement pitches the body violently, the head and the view pitch with it, so the body stays where
the eyes expect it instead of swinging through a level view. Size it from the episode's body pitch
against the camera's. Where the motion is neither the player's nor needed for what it does to the
game, skipping the authored motion (as the fast-fall kneel and the get-up are skipped) or holding
the view over the root are the alternatives; the near-field hide is a last resort for what remains
within centimetres.

**In the analysis.** The body area owns the scan in the harvest: each episode cluster is a
finding with its cause, and the "Against earlier feedback" row for the camera inside the body uses
the scan's counts by state. In the feedback analysis, match each report of clipping to the scan's
episode at that time, and list the episodes the reviewer did not report under "Not in the
feedback". A fix's headset check names the rule state and the scan's episode to compare against.

## The initial harvest

Split the work by area and give each area to a subagent (`task_spawn`, `subagent_type`
`general`), in parallel. Write a brief to `scratchpad/analysis/<name>/brief.md` first, holding the
paths, the time base, the tools, the take markers, the checklist to evaluate, and the style, so
each prompt only adds its area. The areas that have worked:

| Area | Covers |
|---|---|
| timing | The take's facts, frame timing by phase and its hitches, the recorder, the view scan, the warnings and errors, and the log's volume. Single-pass against multipass frame time at the F11 toggles. |
| timeline | `timeline.txt` in the previous one's format: phases from the controller mode, vehicles, the grapple, menus, and markers, each frame-checked on contact sheets (marked `*`). A medium model suffices. |
| rendering | Single-pass stereo and its artifacts, post effects, shadows, the F11 comparisons' frames, and the frontend (loading, panels, menus, recentering). |
| body | The IK body, the estimate, the legs, the camera against Rico's head and the body scan's episodes, and the skipped authored motions. |
| flight | The grapple, the wingsuit, and the parachute. |
| hands | Holds, weapons, reloads, grenades, C4, throws, glass, and their haptics and sounds. |
| vehicles | Entries, exits, seats, the view's steps, the roof and stunt position, driving, mounted guns, and aircraft. |

Assign every check of the previous `next-session.md` to exactly one area, by number, so none is
dropped. Give each subagent the previous session's report for its area (`feedback/<area>.md`) and
the list of fixes made since (`git log` between the two builds). Ask each to write
`scratchpad/analysis/<name>/<area>/notes.md` with the sections "Checks", "Findings in the take",
"Against earlier feedback", "Questions for the reviewer", and "Logging gaps", and to reply with a
summary of at most 60 lines.

Evidence comes from the tracking data, the video, and the code, not only from the log: look at
frames before concluding anything visual. Every verdict carries `t` and what the data shows.
Tell the subagents what earlier runs learned about the data:

- The controller state's `root.position` is the rig's last root tick and stays frozen in the air;
  measure falls, jumps, and traversals against the `pose` event's character position.
- The camera and the drawn pose come from different events. Pair the controller state's camera
  tick pose (`CameraState::current`) with the latest `Final` pose pass of the same tick, as
  `scan-body` does; the view's `rendered_camera` trails the passes by about 40 ms, which puts the
  eye 20 to 50 cm behind the head at speed.
- The text dump has positions only for the head and the grips; anything about orientation needs
  `dump --json` over a short window.

When the area notes disagree (two agents reading the same frames differently), settle it with a
frame of your own before writing the README.

Then write `README.md`, with `docs/sessions/2026-12-15_04-33/README.md` as the model:

1. `# Analysis of the <D Month YYYY HH:MM> session`, then a paragraph with the commit, the time
   base, the take's path, that this is the initial harvest, and the list of files.
2. "Summary": a table of items and verdicts.
3. "The take", "The time base", "Frame timing" (loading, menus, play, hitches), and "The recorder".
4. "The previous round's checks": a table of check, what this take did (Fixed, Partly, Not fixed,
   Regressed, or Not exercised), and what the data shows, in the checklist's order, with runs of
   unexercised checks compressed.
5. "Warnings and errors": every WARN and ERROR, and the INFO lines that report a fault, counted.
6. "Against earlier feedback": the issues the reviewer has raised in more than one session or that
   remain open, by area, with the sessions each came up in and this take's status. Read every
   earlier `philpax_feedback.md`, not only the last.
7. "Findings in the take": faults the data shows, most severe first, for the reviewer to confirm.
8. "Questions for the reviewer" (few, and only where the answer changes a priority), and "Logging
   gaps" (each with a concrete proposal).

## The feedback analysis

Once `philpax_feedback.md` is filled in, assign each bullet to one area and write
`feedback/<area>.md`, with `docs/sessions/2026-12-15_04-33/feedback/body.md` as the model: a
provenance paragraph (the take, the commit, the time base, the evidence used), a "Summary" table of
item and verdict, then one section per item (`## <t>: <what>`, with "What the design says", "What
happened", "Root cause", and "Fix"), then "Questions for the reviewer", "Reviewer's answers",
"Logging gaps", and "Outside this area". The harvest's findings go into the report of their area.
Add the list of reports to the README's preamble, and record the reviewer's answers in the README
and the reports as they arrive.

## The next checklist

`next-session.md` is titled `# After the <date> session` and holds `## Checks in the headset`, a
numbered list in the order of the reviewer's feedback, each check saying what to do, what should
happen, and the log lines that confirm it. The UI crate's build script embeds the newest session's
list into the in-game session checklist (`crates/jc3vr-ui/build.rs`, `docs/mod/debug-ui.md`), so
keep that heading and the plain numbered list. Carry the previous list's unmarked checks over after
the new ones, keeping their original numbers in the text. End with `## Deferred and still open`.

## Tools

- `target/x86_64-unknown-linux-gnu/release/tracking-synth`: `dump [--json] [--from s] [--to s]`
  (`--json` over a short window gives the full records), `rig-eval --weights
  data/body/egoposer.safetensors --ik`, `estimate-body`, `scan-view`, `scan-body` (`--samples
  <csv>` writes every sample's measures, for tuning), and `export-rerun`
  (`docs/mod/testing/rerun.md`). `scripts/rerun_take.sh <take>` reruns the export and both scans.
  To test a change to the export, export a short stretch (`--from`, `--to`) to a scratch `.rrd`
  and read it with `rerun rrd print -vvv`, rather than re-exporting the whole take.
- Grep the dump's `event diagnostic` lines too: they are finer-grained than the session log. The
  log holds what happened (events, changes, refusals, warnings, periodic summaries) and the
  recording holds what ran: every per-frame and per-tick stream is in the dump only, as typed
  events (`event drawn_arms` since version 10, `event pose`, `event rig`) or as `diagnostic`
  samples of a stream (`headpose` large turns, the steep reel's ticks, the snatch's watch), of
  which the log names only the first of a run. A take from before version 10 has the drawn arms as
  `event diagnostic` `presentation: drawn arm joints` lines, 100,000 of them in 18 December's.
- The video is H.264 at the display's rate in a variable-rate container. One frame:
  `ffmpeg -v error -ss <video s> -i video.mkv -frames:v 1 -q:v 3 out.jpg` (about 2 s a seek); a
  contact sheet: add `-t <s> -vf "fps=2,scale=607:-1,tile=4x2"`. The left eye is on the left.
- Write the docs in the house style (CONTRIBUTING.md): pyxis symbols, never the game's addresses
  or constants; `path:line` at the named commit; times as `t` 123.45.
