#!/usr/bin/env python3
"""Find what Rerun showed at a recording time: the stream frame, its video time, and the game
frame that image depicts.

The reviewer writes feedback in Rerun's `t`. Since the export placed each stream frame at the game
frame it shows (`tools/tracking-synth/src/rerun_export/video.rs`), Rerun's image at `t` depicts the
game frame tracked at `t`: the export puts a stream frame at the recording time of the game frame
`frame_map.jsonl` names for it, and puts no frame for a stream frame that repeats the one before
(the viewer keeps showing the earlier image). So at `t` Rerun shows the latest placed stream frame
whose game frame is at or before the one tracked at `t`. That frame is older than the tracked one
only where the recorder never captured the tracked frame (the game frames it skipped) or where it
repeated an image through a stall; the "stale by" column counts how many game frames.

A take exported before that change (the 15 and 18 December takes' `take.rrd`) placed each stream
frame by its index instead: `video_start_unix_ms + n / rate` on the wall clock, which drifts against
the tracking clock by tens of parts per million and puts the image 80 to 110 ms ahead of the
tracking it depicts. `--wall-clock` reproduces that placement for such an export.

Either way, to know the state an image shows (a stereo mode, a menu), read its game frame, never `t`.

Usage (from the repo root):
    python3 -I .agents/skills/session-analysis/scripts/locate.py [--wall-clock] <take folder> <t> [<t>...]
"""

import bisect
import json
import subprocess
import sys

TOOL = "target/x86_64-unknown-linux-gnu/release/tracking-synth"


def main(argv):
    wall_clock = "--wall-clock" in argv
    argv = [a for a in argv if a != "--wall-clock"]
    if len(argv) < 2:
        sys.exit(__doc__)
    take, times = argv[0].rstrip("/"), [float(t) for t in argv[1:]]
    stream = json.load(open(f"{take}/stream.json"))
    rate = stream["stream"]["frame_rate"]
    start = stream["video_start_unix_ms"]

    games, display, wall, by_frame = [], [], [], {}
    with open(f"{take}/frames.jsonl") as frames:
        for line in frames:
            record = json.loads(line)
            if "unix_ms" not in record or "frame" not in record:
                continue
            by_frame[record["frame"]] = record["unix_ms"]
            if record.get("predicted_display_time_ns") is not None:
                games.append(record["frame"])
                display.append(record["predicted_display_time_ns"])
                wall.append(record["unix_ms"])
    order = sorted(range(len(display)), key=display.__getitem__)
    games = [games[i] for i in order]
    display = [display[i] for i in order]
    wall = [wall[i] for i in order]

    shown = {}
    first_stream = {}
    with open(f"{take}/frame_map.jsonl") as frame_map:
        for line in frame_map:
            try:
                record = json.loads(line)
            except json.JSONDecodeError:
                break
            shown[record["stream_frame"]] = (record["frame"], record["repeat"])
            if not record["repeat"]:
                first_stream.setdefault(record["frame"], record["stream_frame"])
    placed_games = sorted(first_stream)

    if wall_clock:
        print("t | video s | stream frame | game frame shown | repeat | that frame's wall clock - t's (the wall-clock placement)")
    else:
        print("t | game frame tracked | stream frame shown | video s | game frame it depicts | stale by (game frames)")
    for t in times:
        display_ns = display_time_at(take, t)
        if display_ns is None:
            print(f"{t} | no tracked frame near this time")
            continue
        if wall_clock:
            unix_ms = interpolate(display, wall, display_ns)
            video_s = (unix_ms - start) / 1000
            stream_frame = int(video_s * rate)
            game, repeat = shown.get(stream_frame, (None, None))
            lag = (
                f"{by_frame[game] - unix_ms:+.0f} ms"
                if game is not None and game in by_frame
                else "-"
            )
            print(f"{t} | {video_s:.3f} | {stream_frame} | {game} | {repeat} | {lag}")
            continue
        index = bisect.bisect_right(display, display_ns) - 1
        if index < 0:
            print(f"{t} | before the first game frame with a display time")
            continue
        tracked = games[index]
        at = bisect.bisect_right(placed_games, tracked) - 1
        if at < 0:
            print(f"{t} | {tracked} | no stream frame yet | - | - | -")
            continue
        depicted = placed_games[at]
        stream_frame = first_stream[depicted]
        print(
            f"{t} | {tracked} | {stream_frame} | {stream_frame / rate:.3f} | {depicted} | {tracked - depicted}"
        )


def display_time_at(take, t):
    """The tracked frames' display time at recording time `t`, interpolated."""
    dump = subprocess.run(
        [TOOL, "dump", "--json", "--from", str(t - 0.25), "--to", str(t + 0.25), f"{take}/tracking.jc3trk"],
        capture_output=True,
        text=True,
    )
    points = []
    for line in dump.stdout.splitlines():
        record = json.loads(line)
        if "display_time_ns" in record and "time_ns" in record:
            points.append((record["time_ns"], record["display_time_ns"]))
    if not points:
        return None
    points.sort()
    return interpolate([p[0] for p in points], [p[1] for p in points], t * 1e9)


def interpolate(xs, ys, x):
    i = bisect.bisect_left(xs, x)
    if i <= 0:
        return ys[0] + (x - xs[0]) * (ys[1] - ys[0]) / (xs[1] - xs[0]) if len(xs) > 1 else ys[0]
    if i >= len(xs):
        i = len(xs) - 1
    x0, x1, y0, y1 = xs[i - 1], xs[i], ys[i - 1], ys[i]
    return y0 if x1 == x0 else y0 + (y1 - y0) * (x - x0) / (x1 - x0)


if __name__ == "__main__":
    main(sys.argv[1:])
