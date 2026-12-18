#!/usr/bin/env python3
"""Find what Rerun showed at a recording time: the video's time, the stream frame, and the game
frame that image depicts.

The reviewer writes feedback in Rerun's `t`, and Rerun places the video by the wall clock: the
tracked frame at `t` has a predicted display time, `frames.jsonl` stamps that display time with the
wall clock, and the stream frame shown is the latest whose `video_start_unix_ms + n / rate` is at or
before that wall clock (`tools/tracking-synth/src/rerun_export/video.rs`). That is not
`t` plus a fixed offset: the wall clock drifts against the tracking clock by tens of ppm. And the
image a stream frame carries is the game frame `frame_map.jsonl` names for it, which the recorder's
readback ring makes a few frames older than the frame in flight; during a stall the stream repeats
the last image it read back, from before the stall.

So to see what the reviewer saw at `t`, extract the stream frame this prints (`-ss` at its video
time), and to know which game frame (and so which stereo mode or state) it shows, read its game
frame, not `t`.

Usage (from the repo root):
    python3 -I .agents/skills/session-analysis/scripts/locate.py <take folder> <t> [<t>...]
"""

import bisect
import json
import subprocess
import sys

TOOL = "target/x86_64-unknown-linux-gnu/release/tracking-synth"


def main(argv):
    if len(argv) < 2:
        sys.exit(__doc__)
    take, times = argv[0].rstrip("/"), [float(t) for t in argv[1:]]
    stream = json.load(open(f"{take}/stream.json"))
    rate = stream["stream"]["frame_rate"]
    start = stream["video_start_unix_ms"]

    display, wall, by_frame = [], [], {}
    with open(f"{take}/frames.jsonl") as frames:
        for line in frames:
            record = json.loads(line)
            if "unix_ms" not in record or "frame" not in record:
                continue
            by_frame[record["frame"]] = record["unix_ms"]
            if record.get("predicted_display_time_ns") is not None:
                display.append(record["predicted_display_time_ns"])
                wall.append(record["unix_ms"])
    order = sorted(range(len(display)), key=display.__getitem__)
    display = [display[i] for i in order]
    wall = [wall[i] for i in order]

    shown = {}
    with open(f"{take}/frame_map.jsonl") as frame_map:
        for line in frame_map:
            try:
                record = json.loads(line)
            except json.JSONDecodeError:
                break
            shown[record["stream_frame"]] = (record["frame"], record["repeat"])

    print("t | video s | stream frame | game frame shown | repeat | that frame's wall clock - t's")
    for t in times:
        display_ns = display_time_at(take, t)
        if display_ns is None:
            print(f"{t} | no tracked frame near this time")
            continue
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
