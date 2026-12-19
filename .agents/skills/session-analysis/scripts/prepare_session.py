#!/usr/bin/env python3
"""Prepare a headset session for analysis: the time base, the annotated log, the dump, and the
feedback file.

The time base anchors `t`, the Rerun `recording` timeline, at the tracking recording's start: the
first tracked frame's predicted display time is looked up in the take's `frames.jsonl`, whose line
carries the wall clock it was written at. The video's time is `t` plus the offset between that
start and `stream.json`'s `video_start_unix_ms`.

Writes, for a session `sessions/<YYYY-MM-DD_HH-MM-SS_mmm>/` analysed as `<YYYY-MM-DD_HH-MM>`:

- `docs/sessions/<name>/log_annot.txt`: every `session.log` line prefixed with `t=` and `v=`
  (gitignored with the other `.txt` files there).
- `docs/sessions/<name>/view-scan.md`: the take's view scan, copied when present.
- `docs/sessions/<name>/body-scan.md`: the take's body scan (`tracking-synth scan-body`: the camera
  clipping into Rico's body and his body obscuring the view), copied from the take, which is
  scanned first when it has no `body-scan.md` and `body-scan.json`.
- `docs/sessions/<name>/philpax_feedback.md`: the reviewer's empty feedback file, unless it exists.
- `scratchpad/analysis/<name>/dump.txt`: the full `tracking-synth dump` of the take (about 450 KB
  per second of take), unless `--no-dump`.
- `scratchpad/analysis/<name>/timebase.json`: the time base and the paths, for other scripts.

Then prints a summary: the take, the build, the time base, the log's span, the crash, the take
markers, a sanity check of the view scan against the stream's frame map (its frame count and the
repeats it skipped), and the body scan's episode count with its most severe episodes.

Usage (from the repo root):
    python3 -I .agents/skills/session-analysis/scripts/prepare_session.py [<session folder>]
        [--take <stamp>] [--no-dump]

The session folder defaults to the newest under `sessions/`.
"""

import datetime
import json
import os
import re
import shutil
import subprocess
import sys

TOOL = "target/x86_64-unknown-linux-gnu/release/tracking-synth"
STAMP = re.compile(r"^(\d{4}-\d\d-\d\d)_(\d\d)-(\d\d)-\d\d_\d{3}$")
LOG_TIME = re.compile(r"^(\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d\.\d+)Z")
# How many of the body scan's most severe episodes the summary names.
BODY_SCAN_WORST = 5


def main(argv):
    args = [a for a in argv if not a.startswith("--")]
    no_dump = "--no-dump" in argv
    take_stamp = None
    if "--take" in argv:
        take_stamp = argv[argv.index("--take") + 1]
        args.remove(take_stamp)
    if not os.path.isfile("Cargo.toml") or not os.path.isdir("sessions"):
        sys.exit("prepare: run this from the jc3vr repo root (no sessions/ here)")

    session = args[0].rstrip("/") if args else newest("sessions")
    stamp = os.path.basename(session)
    m = STAMP.match(stamp)
    if not m:
        sys.exit(f"prepare: {session} is not a session folder (expected a YYYY-MM-DD_HH-MM-SS_mmm stamp)")
    name = f"{m.group(1)}_{m.group(2)}-{m.group(3)}"

    takes = sorted(
        d for d in os.listdir(f"{session}/recordings")
        if os.path.isfile(f"{session}/recordings/{d}/tracking.jc3trk")
    ) if os.path.isdir(f"{session}/recordings") else []
    if not takes:
        sys.exit(f"prepare: {session} has no take with a tracking.jc3trk")
    if take_stamp is None:
        if len(takes) > 1:
            print(f"prepare: {len(takes)} takes ({', '.join(takes)}); using the longest. Pass --take to choose.")
            takes.sort(key=lambda d: os.path.getsize(f"{session}/recordings/{d}/tracking.jc3trk"))
        take_stamp = takes[-1]
    take = f"{session}/recordings/{take_stamp}"
    recording = f"{take}/tracking.jc3trk"

    if not os.path.isfile(TOOL):
        print("prepare: building tracking-synth")
        subprocess.run(
            ["cargo", "build", "--release", "-p", "tracking-synth", "--target", "x86_64-unknown-linux-gnu"],
            check=True,
        )

    header = subprocess.run([TOOL, "dump", "--to", "0", recording], capture_output=True, text=True).stdout
    first = first_frame(recording)
    t0_unix_ms, sidecar_frame = anchor(take, first)
    stream = json.load(open(f"{take}/stream.json")) if os.path.isfile(f"{take}/stream.json") else None
    offset = (t0_unix_ms - stream["video_start_unix_ms"]) / 1000 if stream else None
    exact = frame_exact_offset(take, stream, t0_unix_ms) if stream else None

    docs = f"docs/sessions/{name}"
    scratch = f"scratchpad/analysis/{name}"
    os.makedirs(docs, exist_ok=True)
    os.makedirs(scratch, exist_ok=True)

    span = annotate(f"{session}/session.log", t0_unix_ms, offset or 0.0, f"{docs}/log_annot.txt")
    if os.path.isfile(f"{take}/view-scan.md"):
        shutil.copyfile(f"{take}/view-scan.md", f"{docs}/view-scan.md")
    body = body_scan(take, docs)
    feedback = f"{docs}/philpax_feedback.md"
    if not os.path.exists(feedback):
        write_feedback(feedback, name, offset)
    if not no_dump:
        with open(f"{scratch}/dump.txt", "w") as out:
            subprocess.run([TOOL, "dump", recording], stdout=out, stderr=subprocess.DEVNULL, check=True)

    t0 = datetime.datetime.fromtimestamp(round(t0_unix_ms) / 1000, datetime.UTC)
    timebase = {
        "session": session,
        "take": take,
        "docs": docs,
        "scratch": scratch,
        "t0_unix_ms": t0_unix_ms,
        "t0_utc": t0.isoformat(),
        "video_offset_s": offset,
        "video_offset_frame_exact_s": exact,
        "first_frame_time_ns": first["time_ns"],
        "first_frame_display_time_ns": first["display_time_ns"],
        "sidecar_frame": sidecar_frame,
    }
    json.dump(timebase, open(f"{scratch}/timebase.json", "w"), indent=2)

    print(header.strip())
    print(f"session: {session}")
    print(f"take: {take}")
    print(f"docs: {docs}   scratch: {scratch}")
    print(f"t0: {t0.strftime('%H:%M:%S.%f')[:-3]} UTC (frames.jsonl frame {sidecar_frame}); t = log UTC - t0")
    if offset is not None:
        print(f"video: v = t {'+' if offset >= 0 else '-'} {abs(offset):.3f} s; {describe_stream(stream)}")
    if exact is not None:
        print(f"video, frame-exact: the frame showing the game at t is at v = t + {exact:.3f} s (frame_map.jsonl, first 60 s)")
    print(f"session log: t {span[0]:.3f} to {span[1]:.3f}, {span[2]} lines")
    report_crash(session, t0_unix_ms)
    report_markers(f"{docs}/log_annot.txt")
    report_scan(take)
    report_body_scan(body)


def newest(root):
    entries = [e for e in os.listdir(root) if STAMP.match(e)]
    if not entries:
        sys.exit(f"prepare: no session folders under {root}/")
    return f"{root}/{max(entries)}"


def first_frame(recording):
    """The first frame record of the take's JSON dump, with its `time_ns` and `display_time_ns`."""
    dump = subprocess.Popen([TOOL, "dump", "--json", "--to", "5", recording], stdout=subprocess.PIPE, text=True)
    try:
        for line in dump.stdout:
            record = json.loads(line)
            if "display_time_ns" in record:
                return record
    finally:
        dump.kill()
    sys.exit(f"prepare: {recording} has no frame in its first 5 s")


def anchor(take, first):
    """The tracking start's wall clock, from the sidecar line that carries the first frame."""
    path = f"{take}/frames.jsonl"
    if not os.path.isfile(path):
        sys.exit(f"prepare: {take} has no frames.jsonl; anchor t0 by hand from a take marker or the log")
    with open(path) as frames:
        for line in frames:
            record = json.loads(line)
            if record.get("predicted_display_time_ns") == first["display_time_ns"]:
                return record["unix_ms"] - first["time_ns"] / 1e6, record["frame"]
    sys.exit(f"prepare: no frames.jsonl line carries the first frame's display time {first['display_time_ns']}")


def frame_exact_offset(take, stream, t0_unix_ms):
    """The median video time less `t` of the frames that show a game frame, over the first 60 s.

    `stream.json`'s start is when the stream began, not when its first frame was shown, so a
    frame-exact lookup goes through `frame_map.jsonl` (stream frame to game frame) and
    `frames.jsonl` (game frame to wall clock). Later in a take the wall clock drifts against the
    tracking clock by tens of ppm, so this is measured at the start, where the drift is negligible.
    """
    rate = stream["stream"].get("frame_rate")
    path = f"{take}/frame_map.jsonl"
    if not rate or not os.path.isfile(path):
        return None
    shown = {}
    with open(path) as frame_map:
        for line in frame_map:
            try:
                record = json.loads(line)
            except json.JSONDecodeError:
                break
            if record["stream_frame"] >= 60 * rate:
                break
            if not record.get("repeat"):
                shown[record["frame"]] = record["stream_frame"] / rate
    offsets = []
    with open(f"{take}/frames.jsonl") as frames:
        for line in frames:
            record = json.loads(line)
            if "frame" not in record or "unix_ms" not in record:
                continue
            if record["frame"] in shown:
                offsets.append(shown[record["frame"]] - (record["unix_ms"] - t0_unix_ms) / 1000)
            if record["frame"] > max(shown, default=-1):
                break
    offsets.sort()
    return offsets[len(offsets) // 2] if offsets else None


def annotate(log, t0_unix_ms, offset, out):
    """Prefixes each log line with `t` and `v`, and returns the first and last `t` and the count."""
    prefix, first, last, count = " " * 30 + "| ", None, None, 0
    with open(log, errors="replace") as src, open(out, "w") as dst:
        for line in src:
            m = LOG_TIME.match(line)
            if m:
                when = datetime.datetime.fromisoformat(m.group(1) + "+00:00")
                t = (when.timestamp() * 1000 - t0_unix_ms) / 1000
                first = t if first is None else first
                last = t
                prefix = f"t={t:9.3f} v={clock(t + offset)} | "
            dst.write(prefix + line)
            count += 1
    return first, last, count


def clock(seconds):
    sign = "-" if seconds < 0 else " "
    seconds = abs(seconds)
    return f"{sign}{int(seconds // 60):02d}:{seconds % 60:06.3f}"


def write_feedback(path, name, offset):
    day = datetime.datetime.strptime(name, "%Y-%m-%d_%H-%M")
    title = f"{day.day} {day.strftime('%B %Y')} {day.strftime('%H:%M')}"
    video = f"; the video's time is `t` + {offset:.3f} s" if offset is not None else ""
    with open(path, "w") as out:
        out.write(f"# Feedback from the {title} session\n\n")
        out.write(f"<!-- Times are the Rerun `recording` timeline's `t` (negative before the player existed){video}. -->\n\n")
        out.write("- \n")


def describe_stream(stream):
    s = stream["stream"]
    eyes = len(s.get("eyes", []))
    return f"{s['width']}x{s['height']} {s.get('layout', '')}, {eyes} eyes, {s.get('frame_rate')} fps, encoder {stream.get('encoder')}, stop {'recorded' if stream.get('stop_unix_ms') else 'missing'}"


def report_crash(session, t0_unix_ms):
    path = f"{session}/crash.log"
    if not os.path.isfile(path):
        print("crash: no crash.log")
        return
    text = open(path, errors="replace").read()
    m = re.search(r"^(\d{4}-\d\d-\d\d \d\d:\d\d:\d\d\.\d+) UTC exception.*\n\s+fault: module=(\S+)", text, re.M)
    if not m:
        print("crash: crash.log has no exception")
        return
    when = datetime.datetime.fromisoformat(m.group(1) + "+00:00")
    known = " (the known WaveWorks crash)" if m.group(2) == "cudart64_55.dll" and "gfsdk_waveworks" in text else ""
    print(f"crash: {m.group(2)} at t {(when.timestamp() * 1000 - t0_unix_ms) / 1000:.3f}{known}")


def report_markers(annotated):
    marks = [line for line in open(annotated, errors="replace") if "director: take marker" in line]
    checks = sum(1 for line in open(annotated, errors="replace") if "checklist" in line)
    print(f"take markers: {len(marks)}; checklist lines: {checks}")
    shown = marks if len(marks) <= 6 else marks[:3] + [None] + marks[-3:]
    for line in shown:
        print("  ..." if line is None else "  " + line.strip()[:140])


def body_scan(take, docs):
    """Copies the take's body scan into the docs session folder, scanning the take first when it
    has no report, and returns the scan's JSON, or None when the scan failed."""
    report, data = f"{take}/body-scan.md", f"{take}/body-scan.json"
    if not (os.path.isfile(report) and os.path.isfile(data)):
        print("prepare: scanning the take for the body in the view (tracking-synth scan-body)")
        scan = subprocess.run(
            [TOOL, "scan-body", "--out", report, "--json", data, f"{take}/tracking.jc3trk"],
            capture_output=True,
            text=True,
        )
        if scan.returncode != 0:
            print(f"body scan: the scan failed: {scan.stderr.strip()[-400:]}")
            return None
    shutil.copyfile(report, f"{docs}/body-scan.md")
    return json.load(open(data))


def report_body_scan(scan):
    """Prints the body scan's episode count by signal and its most severe episodes, with the stream
    frame the video shows at each one's worst sample. An episode's kind names every signal it
    holds, joined by `+`: clip, obscure, detached, and head."""
    if scan is None:
        return
    episodes = scan.get("episodes", [])
    kinds = {
        signal: sum(1 for e in episodes if signal in e["kind"].split("+"))
        for signal in ("clip", "obscure", "detached", "head")
    }
    measured, flagged = scan.get("measured", 0), scan.get("flagged", 0)
    share = 100 * flagged / measured if measured else 0.0
    print(
        f"body scan: {len(episodes)} episodes ({kinds['clip']} with a clip, {kinds['obscure']} obscuring, "
        f"{kinds['detached']} detached, {kinds['head']} through the head); {flagged} of {measured} "
        f"samples flagged ({share:.2f}%); body-scan.md lists them"
    )
    for episode in episodes[:BODY_SCAN_WORST]:
        worst, context = episode["worst"], episode["worst"]["context"]
        video = worst.get("video")
        at = f", video {video['video_s']:.3f} s (stream frame {video['stream_frame']})" if video else ""
        print(
            f"  t {episode['start_s']:.2f} to {episode['end_s']:.2f} {episode['kind']}, severity "
            f"{episode['severity']:.2f}: {context['mode']}, {context.get('rule_state') or 'no rule state'}, "
            f"worst at t {worst['t_s']:.2f}{at}"
        )


def report_scan(take):
    """Checks the take's view scan against its frame map: the scan must decode one image per stream
    frame (`-fps_mode passthrough`) and skip the stream's repeats, or its flash counts and times
    mean nothing. A scan that decoded the variable-rate container at its nominal 1000 fps reports
    about 13 times the stream's frames."""
    scan = f"{take}/view-scan.md"
    frame_map = f"{take}/frame_map.jsonl"
    if not os.path.isfile(scan) or not os.path.isfile(frame_map):
        return
    m = re.search(
        r"^(\d+) frames scanned(?:, (\d+) of them skipped as the repeat of the frame before)?; (\d+) flashes",
        open(scan).read(),
        re.M,
    )
    if not m:
        print("view scan: view-scan.md has no frame count; it is not a report this script knows")
        return
    scanned, skipped, flashes = int(m.group(1)), m.group(2), int(m.group(3))
    video_frames, repeats = 0, []
    with open(frame_map) as f:
        for line in f:
            try:
                repeats.append(json.loads(line)["repeat"])
            except (json.JSONDecodeError, KeyError):
                break  # a line the crash cut short
    video_frames = len(repeats)
    counts = abs(scanned - video_frames) <= max(100, video_frames // 100)
    if not counts:
        print(
            f"view scan: {scanned} frames scanned against {video_frames} stream frames in frame_map.jsonl: "
            "DOES NOT match; the scan's results are not trustworthy (an old scan decodes the variable-rate "
            "container at 1000 fps: rerun tracking-synth scan-view)"
        )
        return
    if skipped is None:
        print(
            f"view scan: {scanned} frames scanned, which matches the stream, but the report has no repeats "
            "clause: it predates the scan that skips repeats and times flashes through frame_map.jsonl; rerun "
            "tracking-synth scan-view"
        )
        return
    # The scan skips the map's repeats among the frames it decoded.
    expected = sum(repeats[:scanned])
    verdict = "matches" if int(skipped) == expected else f"DOES NOT match the map's {expected}"
    print(
        f"view scan: {scanned} frames scanned against {video_frames} stream frames in frame_map.jsonl: matches; "
        f"{skipped} repeats skipped, {verdict}; {flashes} flashes"
    )


if __name__ == "__main__":
    main(sys.argv[1:])
