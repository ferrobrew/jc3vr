"""Open the pause menu in a live private session and keep its first frames.

The game's own input opens the menu: the probe presses Escape in the session's private display
(never the host's), waits, and presses it again to close the menu. The session's video stream
records from launch, so from it the probe extracts the frames around the moment the floating panel latched
for the menu (the session log's `placement changed from=Some(Follow) to=Latched`) and measures, per
frame and eye, the centre of the view against its surround: a frame that draws a dark rectangle over
the panel reads a centre much darker than its surround compared with the frames beside it.

Usage: python3 -m tools.rendering pause-probe --runner target/harness-probe/N/runner.json
           [--output DIR] [--open-seconds S]
"""

import argparse
import json
import logging
import os
import re
import shutil
import subprocess
import sys
import time
from dataclasses import dataclass
from datetime import datetime, timezone
from pathlib import Path

import numpy as np
from PIL import Image

from tools.rendering.session.errors import SessionError

LOG = logging.getLogger("pause-probe")

# The log line the floating panel writes when an in-game menu latches it.
LATCH = re.compile(r"^(\S+Z)\s+INFO hud: hud: the panel's placement changed from=Some\(Follow\) "
                   r"to=Latched")
# How long a key is held: the XR frame loop can sample input less often than a short press lasts.
HOLD_SECONDS = 0.3
# How far past the closing press the stream's frame log must run before the video is read.
CAUGHT_UP_SECONDS = 2.0
# The frames kept before and after the latch frame.
FRAMES_BEFORE = 2
FRAMES_AFTER = 8
# The centre of an eye the panel covers, as fractions of its width and height, and the surround's
# inner edge: the ring between the two is compared with the centre.
CENTRE = 0.4
SURROUND = 0.6


@dataclass(frozen=True)
class FrameReading:
    """One kept frame: its game frame, its stream frame, and each eye's centre over surround."""
    game_frame: int
    stream_frame: int
    ratios: tuple[float, float]


def latch_times(log_text: str, after_ms: float) -> list[float]:
    """The Unix times, milliseconds, of the menu latches the log records after `after_ms`."""
    times = []
    for line in log_text.splitlines():
        match = LATCH.match(line)
        if not match:
            continue
        stamp = datetime.fromisoformat(match.group(1).replace("Z", "+00:00"))
        ms = stamp.astimezone(timezone.utc).timestamp() * 1000.0
        if ms >= after_ms:
            times.append(ms)
    return times


def frames_around(frames: list[dict], frame_map: list[dict], latch_ms: float) -> list[tuple[int, int]]:
    """The (game frame, stream frame) pairs to keep: the first stream frame of each game frame from
    `FRAMES_BEFORE` before the first game frame stamped at or after the latch to `FRAMES_AFTER` after
    it."""
    stamps = {frame["frame"]: frame["unix_ms"] for frame in frames if "unix_ms" in frame}
    latched = min((frame for frame, ms in stamps.items() if ms >= latch_ms), default=None)
    if latched is None:
        return []
    wanted = set(range(latched - FRAMES_BEFORE, latched + FRAMES_AFTER + 1))
    first = {}
    for entry in frame_map:
        if entry["frame"] in wanted and entry["frame"] not in first:
            first[entry["frame"]] = entry["stream_frame"]
    return sorted(first.items())


def centre_ratio(eye) -> float:
    """The mean luminance of an eye image's centre over that of the ring around it. `eye` is an
    array of shape (height, width, 3)."""
    height, width = eye.shape[:2]
    luminance = eye[..., :3].astype(np.float64) @ np.array([0.2126, 0.7152, 0.0722])
    ys, xs = np.mgrid[0:height, 0:width]
    dx = np.abs(xs - width / 2) / (width / 2)
    dy = np.abs(ys - height / 2) / (height / 2)
    reach = np.maximum(dx, dy)
    centre = luminance[reach < CENTRE].mean()
    surround = luminance[(reach >= SURROUND) & (reach < 1.0)].mean()
    return float(centre / max(surround, 1e-6))


def main(argv=None) -> int:
    parser = argparse.ArgumentParser(prog="python3 -m tools.rendering pause-probe")
    parser.add_argument("--runner", type=Path, required=True, help="the session's runner.json")
    parser.add_argument("--output", type=Path, help="where the kept frames go")
    parser.add_argument("--open-seconds", type=float, default=4.0,
                        help="how long the menu stays open")
    parser.add_argument("--recording", type=Path,
                        help="measure the last menu latch in this session stream instead of "
                             "opening the menu")
    args = parser.parse_args(argv)
    logging.basicConfig(level=logging.INFO, format="%(asctime)s %(levelname)s %(message)s")
    try:
        if args.recording is not None:
            readings, folder = reread(args.runner, args.recording, args.output)
        else:
            readings, folder = run(args.runner, args.output, args.open_seconds)
    except SessionError as error:
        LOG.error("%s", error)
        return 2
    for reading in readings:
        print(f"game frame {reading.game_frame:>7} stream {reading.stream_frame:>6}  centre/surround "
              f"left {reading.ratios[0]:.3f} right {reading.ratios[1]:.3f}")
    print(f"frames: {folder}")
    return 0


def run(runner: Path, output: Path | None, open_seconds: float):
    state = json.loads(runner.read_text())
    sessions_dir = Path(state["sessions_dir"])
    env = private_display(Path(state["display_file"]))
    xdotool = find_xdotool()
    started_ms = time.time() * 1000.0
    press(xdotool, env, "Escape")
    time.sleep(open_seconds)
    press(xdotool, env, "Escape")
    recording = caught_up_stream(sessions_dir, time.time() * 1000.0)
    return reread(runner, recording, output, started_ms)


def reread(runner: Path, recording: Path, output: Path | None, after_ms: float | None = None):
    """Measure the frames around the first menu latch the log records after `after_ms`, or the
    last one the log records when it is not given."""
    sessions_dir = Path(json.loads(runner.read_text())["sessions_dir"])
    if after_ms is None:
        after_ms = 0.0
    log = newest(sessions_dir.glob("*/session.log"))
    latches = latch_times(log.read_text(errors="replace"), after_ms)
    if not latches:
        raise SessionError("pause probe: the log records no menu latch after the press")
    folder = output or recording / "pause-probe"
    folder.mkdir(parents=True, exist_ok=True)
    latch = latches[0] if after_ms else latches[-1]
    return extract(recording, latch, folder), folder


def private_display(display_file: Path) -> dict:
    """The environment that reaches the session's private display, refusing the host's."""
    try:
        display = json.loads(display_file.read_text())
    except (OSError, ValueError) as error:
        raise SessionError(f"pause probe: could not read the private display {display_file}: "
                           f"{error}") from error
    name = display.get("DISPLAY", "")
    if not re.fullmatch(r":\d+(?:\.\d+)?", name) or name == os.environ.get("DISPLAY"):
        raise SessionError(f"pause probe: {name!r} is not a private display")
    env = {key: value for key, value in os.environ.items()
           if key not in ("DISPLAY", "XAUTHORITY", "WAYLAND_DISPLAY")}
    env["DISPLAY"] = name
    if "XAUTHORITY" in display:
        env["XAUTHORITY"] = display["XAUTHORITY"]
    return env


def find_xdotool() -> str:
    path = shutil.which("xdotool")
    if path is None:
        candidates = sorted(Path("/nix/store").glob("*-xdotool-*/bin/xdotool"))
        path = str(candidates[-1]) if candidates else None
    if path is None or not os.access(path, os.X_OK):
        raise SessionError("pause probe: xdotool is unavailable")
    return path


def press(xdotool: str, env: dict, key: str) -> None:
    """Focus the game's window in the private display and hold `key` for a moment."""
    def run_xdotool(*arguments):
        return subprocess.run([xdotool, *arguments], env=env, timeout=2.0, check=False,
                              stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
                              stderr=subprocess.STDOUT, text=True)
    windows = set()
    for selector in ("--class", "--name"):
        result = run_xdotool("search", "--onlyvisible", selector, "[Jj]ust.?[Cc]ause")
        windows.update(line for line in result.stdout.splitlines() if line.isdecimal())
    if not windows:
        raise SessionError("pause probe: the game's window is not in the private display")
    window = str(max(int(window) for window in windows))
    run_xdotool("windowfocus", window)
    run_xdotool("keydown", key)
    time.sleep(HOLD_SECONDS)
    run_xdotool("keyup", key)
    LOG.info("pressed %s in the private game window %s", key, window)


def caught_up_stream(sessions_dir: Path, after_ms: float, timeout: float = 60.0) -> Path:
    """The session's video stream recording, once its frame log has passed `after_ms` and the
    encoder has had a moment to write the frames."""
    end = time.monotonic() + timeout
    while time.monotonic() < end:
        for stream in sessions_dir.glob("*/recordings/*/stream.json"):
            frames = stream.parent / "frames.jsonl"
            try:
                last = json.loads(frames.read_text().splitlines()[-1])
            except (OSError, ValueError, IndexError):
                continue
            if last.get("unix_ms", 0) >= after_ms + 1000.0 * CAUGHT_UP_SECONDS:
                return stream.parent
        time.sleep(0.5)
    raise SessionError("pause probe: no session video stream caught up with the presses")


def newest(paths) -> Path:
    paths = sorted(paths, key=lambda path: path.stat().st_mtime)
    if not paths:
        raise SessionError("pause probe: no session log")
    return paths[-1]


def extract(recording: Path, latch_ms: float, folder: Path) -> list[FrameReading]:
    """Decode the frames around the latch, write each as a PNG, and measure each eye."""
    stream = json.loads((recording / "stream.json").read_text())
    rate = stream["stream"]["frame_rate"]
    frames = [json.loads(line) for line in (recording / "frames.jsonl").read_text().splitlines()
              if line.strip()]
    frame_map = [json.loads(line) for line in
                 (recording / "frame_map.jsonl").read_text().splitlines() if line.strip()]
    readings = []
    for game_frame, stream_frame in frames_around(frames, frame_map, latch_ms):
        png = folder / f"frame_{game_frame}.png"
        subprocess.run(["ffmpeg", "-v", "error", "-y", "-ss", f"{(stream_frame + 0.5) / rate:.4f}",
                        "-i", str(recording / stream["video"]), "-frames:v", "1", str(png)],
                       check=True, timeout=60)
        image = np.asarray(Image.open(png).convert("RGB"))
        eyes = [image[eye["y"]:eye["y"] + eye["height"], eye["x"]:eye["x"] + eye["width"]]
                for eye in stream["stream"]["eyes"]]
        readings.append(FrameReading(game_frame, stream_frame,
                                     (centre_ratio(eyes[0]), centre_ratio(eyes[1]))))
    return readings


if __name__ == "__main__":
    sys.exit(main())
