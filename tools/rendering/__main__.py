"""Command-line entry point for the rendering tooling."""

import importlib
import sys

USAGE = """usage: python -m tools.rendering <command> [options]

commands:
  run        run a configured rendering comparison
  fast       run scenes' GPU comparisons against a live session
  iterate    build, re-inject the payload, and run scenes' GPU comparisons
  benchmark  record per-frame timings of the live game in each render mode
  launch     run the visual capture harness
  session    launch and serve a private session until interrupted
  compare    compare frozen-camera captures
  stages     write native stage diagnostics for a suite manifest
  constants  write native constants diagnostics for a suite manifest
  census     print a capture's draw census with its shaders named
  car-shadow measure parked cars' sun shadows against where the sun puts them
  rehearse   work the player's hands from scripts and check what the mod makes of them
  pause-probe
             open the pause menu in a live session and keep its first frames
  fsr-motion check the motion vectors FSR is handed against the camera's motion
  fsr-jitter check the image FSR is handed moves by the jitter FSR is told
  fsr-quality
             measure FSR's image against the game's anti-aliasing and a reference
  viewer     serve the local capture preview
"""

COMMANDS = {
    "run": "tools.rendering.experiment",
    "fast": "tools.rendering.fast.cli",
    "iterate": "tools.rendering.fast.cli",
    "benchmark": "tools.rendering.benchmark.cli",
    "launch": "tools.rendering.capture.harness",
    "session": "tools.rendering.session.cli",
    "compare": "tools.rendering.comparison.images",
    "stages": "tools.rendering.comparison.stages",
    "constants": "tools.rendering.comparison.constants",
    "census": "tools.rendering.comparison.draw_census",
    "car-shadow": "tools.rendering.comparison.car_shadow",
    "rehearse": "tools.rendering.hands.cli",
    "pause-probe": "tools.rendering.session.pause_probe",
    "fsr-motion": "tools.rendering.comparison.fsr_motion",
    "fsr-jitter": "tools.rendering.comparison.fsr_jitter",
    "fsr-quality": "tools.rendering.comparison.fsr_quality",
    "viewer": "tools.rendering.viewer.server",
}


def main(argv=None):
    argv = list(sys.argv[1:] if argv is None else argv)
    if not argv or argv[0] in ("-h", "--help"):
        print(USAGE, end="")
        return 0
    command, *rest = argv
    target = COMMANDS.get(command)
    if target is None:
        print(f"tools.rendering: unknown command {command!r}", file=sys.stderr)
        print(USAGE, end="", file=sys.stderr)
        return 2
    module = importlib.import_module(target)
    if command == "launch" and rest and rest[0] == "_child":
        importlib.import_module("tools.rendering.session.launch").child_main(rest[1:])
        return 0
    if command == "iterate":
        return module.iterate_main(rest)
    return module.main(rest)


if __name__ == "__main__":
    sys.exit(main())
