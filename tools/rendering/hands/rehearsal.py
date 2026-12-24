"""A rehearsal: a stage whose script works the player's hands, and what must come of it.

A rehearsal file is TOML: a `[stage]` table as the payload reads it (`docs/mod/testing/scripted-hands.md`
documents its `[stage.hands]`), beside `expect`, the lines the report must hold in this order, and
`never`, the lines it must not hold. Each is a part of a report line. What changes in one tick is
reported in no particular order, so lines of one moment may be expected in any.
"""

import json
import tomllib
from dataclasses import dataclass, field
from pathlib import Path

from tools.rendering.protocol.base import Command, ProtocolError, valid_request_id


@dataclass(frozen=True)
class Event:
    """One line of the payload's report: seconds since the script began, and what happened."""
    at_s: float
    what: str


@dataclass(frozen=True)
class Rehearsal:
    name: str
    stage: dict
    expect: tuple[str, ...] = ()
    never: tuple[str, ...] = ()

    @classmethod
    def load(cls, path: Path) -> "Rehearsal":
        value = tomllib.loads(Path(path).read_text())
        unknown = set(value) - {"stage", "expect", "never"}
        if unknown:
            raise ProtocolError(f"rehearsal: {path} has unknown keys {sorted(unknown)}")
        if "hands" not in value.get("stage", {}):
            raise ProtocolError(f"rehearsal: {path} has no [stage.hands]")
        lines = {}
        for key in ("expect", "never"):
            lines[key] = value.get(key, [])
            if (not isinstance(lines[key], list)
                    or not all(isinstance(line, str) and line for line in lines[key])):
                raise ProtocolError(f"rehearsal: {path}: {key} must be an array of nonempty strings")
        return cls(Path(path).stem, value["stage"], tuple(lines["expect"]), tuple(lines["never"]))

    def check(self, events) -> list[str]:
        """What the report lacks, or holds and must not."""
        problems = []
        left = list(events)
        since = None
        for line in self.expect:
            found = next((event for event in left if line in event.what
                          and (since is None or event.at_s >= since)), None)
            if found is None:
                problems.append(f"expected{'' if since is None else f' from {since:.2f} s'}: {line}")
            else:
                left.remove(found)
                since = found.at_s
        for line in self.never:
            problems.extend(f"must not happen, at {event.at_s:.2f} s: {event.what}"
                            for event in events if line in event.what)
        return problems


@dataclass(frozen=True)
class RehearsalRequest:
    """The stage request of a rehearsal, written as the payload reads it."""
    id: str
    stage: dict
    command: Command = field(default=Command.STAGE, init=False)
    # The channel validates these on configuration acknowledgements only.
    pose = None
    motion = None

    def __post_init__(self):
        if not valid_request_id(self.id):
            raise ProtocolError(f"rehearsal: invalid request ID {self.id!r}")

    def to_toml(self) -> str:
        return (f"command = {_toml(self.command.value)}\nid = {_toml(self.id)}\n"
                f"stage = {_toml(self.stage)}\n")


def read_events(result) -> list[Event]:
    """The events of a staged result's report."""
    hands = result.get("hands")
    if not isinstance(hands, dict) or not isinstance(hands.get("events"), list):
        raise ProtocolError("rehearsal: the result has no report of the hands")
    if hands.get("dropped"):
        raise ProtocolError(f"rehearsal: the report dropped {hands['dropped']} events")
    return [Event(float(event["at_s"]), event["what"]) for event in hands["events"]]


def _toml(value) -> str:
    """`value` as a TOML value on one line."""
    if isinstance(value, dict):
        return "{ " + ", ".join(f"{key} = {_toml(item)}" for key, item in value.items()) + " }"
    if isinstance(value, list):
        return "[" + ", ".join(_toml(item) for item in value) + "]"
    # A JSON string, number, or boolean is a TOML one.
    return json.dumps(value)
