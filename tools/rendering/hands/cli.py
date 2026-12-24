"""Rehearse hand scripts in a private session, print what the mod made of them, and check it.

Usage: python3 -m tools.rendering rehearse --list | [NAME|FILE ...] [session options]

Without a name, every script beside this file (`scripts/`) is rehearsed. The session starts with the
controllers on and the player unhurt by anything. The reports are kept in the output directory.
"""

import json
import math
import sys
import time
from pathlib import Path

from tools.rendering.hands.rehearsal import Rehearsal, RehearsalRequest, read_events
from tools.rendering.protocol.base import ProtocolError
from tools.rendering.session.errors import SessionError
from tools.rendering.session.launch import RenderingSession
from tools.rendering.session.options import parse_args

SCRIPTS = Path(__file__).parent / "scripts"
# How often a stage is tried while the game is still loading in, and how long between.
WARM_UP_TRIES = 40
WARM_UP_SECONDS = 3.0


def find(names) -> list[Rehearsal]:
    paths = ([Path(name) if name.endswith(".toml") else SCRIPTS / f"{name}.toml" for name in names]
             or sorted(SCRIPTS.glob("*.toml")))
    return [Rehearsal.load(path) for path in paths]


def warm_up(session, rehearsal):
    """Stage the first rehearsal's place alone until the game is in play."""
    stage = {key: value for key, value in rehearsal.stage.items() if key in ("location", "environment")}
    for attempt in range(WARM_UP_TRIES):
        _, result = perform(session, f"warmup_{attempt}", {**stage, "settle_seconds": 5.0})
        if result.get("state") != "failed":
            return
        time.sleep(WARM_UP_SECONDS)
    raise SessionError(f"rehearse: the game never came into play: {result.get('error')}")


def perform(session, request_id, stage):
    session.issue(RehearsalRequest(request_id, stage))
    path = session.config_dir / "visual" / f"{request_id}.json"
    return path, json.loads(path.read_text())


def rehearse(session, rehearsals, output) -> bool:
    good = True
    for index, rehearsal in enumerate(rehearsals):
        # Numbered, since a script may be named more than once to see whether it is steady.
        name = f"{index}_{rehearsal.name}"
        _, result = perform(session, f"hands_{name}", rehearsal.stage)
        (output / f"{name}.json").write_text(json.dumps(result, indent=1) + "\n")
        if result.get("state") == "failed":
            problems = [result.get("error", "the stage failed")]
        else:
            events = read_events(result)
            print(f"\n{rehearsal.name}")
            for event in events:
                print(f"{event.at_s:8.2f}  {event.what}")
            problems = rehearsal.check(events)
        for problem in problems:
            print(f"{rehearsal.name}: {problem}")
        print(f"{rehearsal.name}: {'FAILED' if problems else 'as expected'}", flush=True)
        good = good and not problems
    return good


def split_names(argv) -> tuple[list[str], list[str]]:
    """The script names, which come first, and the session options after them."""
    first = next((index for index, item in enumerate(argv) if item.startswith("-")), len(argv))
    return argv[:first], argv[first:]


def main(argv=None):
    names, rest = split_names(list(sys.argv[1:] if argv is None else argv))
    if rest[:1] in (["-h"], ["--help"]):
        print(__doc__)
        return 0
    if rest[:1] == ["--list"]:
        for path in sorted(SCRIPTS.glob("*.toml")):
            print(path.stem)
        return 0
    try:
        rehearsals = find(names)
    except (OSError, ProtocolError, ValueError) as error:
        print(error, file=sys.stderr)
        return 2
    options = parse_args(rest, keep_alive=True)
    options.controllers = True
    session = RenderingSession(options)
    session.start()
    try:
        session.inject_until_ready()
        # Each stage has a budget of its own from here.
        session.deadline = math.inf
        warm_up(session, rehearsals[0])
        return 0 if rehearse(session, rehearsals, session.output) else 1
    finally:
        session.close()
