"""Typed values for the visual harness's `visual_stage` request, which moves the player to a
location, spawns objects, and lets the world settle before a configuration freezes it."""

import json
import math
from dataclasses import dataclass, field

from tools.rendering.protocol.base import (
    AckOutcome,
    Command,
    ProtocolError,
    integer,
    object_value,
    text,
    valid_request_id,
)

# Mirrors `MAX_SETTLE_SECONDS`, `MAX_SPAWNS`, `MAX_EXPLOSIONS`, and `MAX_REUSE_METRES` in
# `crates/jc3vr-tooling/src/testing/stage.rs`, and `MAX_BEFORE_END_S` in
# `crates/jc3vr-capture/src/testing/visual/explosion.rs`.
MAX_SETTLE_SECONDS = 300.0
MAX_SPAWNS = 16
MAX_EXPLOSIONS = 8
MAX_REUSE_METRES = 50.0
MAX_BEFORE_END_S = 60.0
EXPLOSION_WEAPONS = ("grenade", "planted_explosive")


def _position(value, context) -> tuple[float, float, float]:
    if (not isinstance(value, (list, tuple)) or len(value) != 3 or
            any(type(item) not in (int, float) or not math.isfinite(item) for item in value)):
        raise ProtocolError(f"visual stage: {context} must be three finite numbers")
    return tuple(float(item) for item in value)


def _yaw(value, context) -> float:
    if type(value) not in (int, float) or not math.isfinite(value):
        raise ProtocolError(f"visual stage: {context} must be a finite number")
    return float(value)


@dataclass(frozen=True)
class Placement:
    """A world position and a heading in degrees about world up, from +Z toward +X."""
    position: tuple[float, float, float]
    yaw_deg: float = 0.0

    def __post_init__(self):
        object.__setattr__(self, "position", _position(self.position, "position"))
        object.__setattr__(self, "yaw_deg", _yaw(self.yaw_deg, "yaw_deg"))

    def toml_body(self) -> str:
        return (f"position = {json.dumps(list(self.position))}\n"
                f"yaw_deg = {json.dumps(self.yaw_deg)}\n")


@dataclass(frozen=True)
class StageSpawn:
    tags: str
    placement: Placement

    def __post_init__(self):
        if not isinstance(self.tags, str) or not self.tags.strip() or "\0" in self.tags:
            raise ProtocolError("visual stage: a spawn needs a nonempty tag string")


@dataclass(frozen=True)
class StageExplosion:
    """A blast set off during the settle, `before_end_s` before it ends, copied from the template
    blast of a weapon the player carries."""
    position: tuple[float, float, float]
    before_end_s: float
    weapon: str = "grenade"

    def __post_init__(self):
        object.__setattr__(self, "position", _position(self.position, "explosion position"))
        if (type(self.before_end_s) not in (int, float) or not math.isfinite(self.before_end_s)
                or not 0 <= self.before_end_s <= MAX_BEFORE_END_S):
            raise ProtocolError(
                f"visual stage: an explosion's before_end_s must be within [0, {MAX_BEFORE_END_S}]")
        object.__setattr__(self, "before_end_s", float(self.before_end_s))
        if self.weapon not in EXPLOSION_WEAPONS:
            raise ProtocolError(
                f"visual stage: an explosion's weapon must be one of {list(EXPLOSION_WEAPONS)}")

    def toml_body(self) -> str:
        return (f"position = {json.dumps(list(self.position))}\n"
                f"before_end_s = {json.dumps(self.before_end_s)}\n"
                f"weapon = {json.dumps(self.weapon)}\n")


@dataclass(frozen=True)
class StageRequest:
    id: str
    settle_seconds: float
    location: Placement | None = None
    spawns: tuple[StageSpawn, ...] = ()
    # Set and pinned before the teleport, without holding the day cycle, so the weather has run for
    # the whole settle. An experiment fills it from its scene's environment.
    environment: "EnvironmentRequest | None" = None
    # Skip the teleport, the spawns, and the settle when the player already stands this close to
    # the location; set when this session staged the same scene last (see `tools.rendering.fast`).
    # The payload never reuses a stage with explosions.
    reuse_within_m: float | None = None
    explosions: tuple[StageExplosion, ...] = ()
    command: Command = field(default=Command.STAGE, init=False)
    # The channel validates these on configuration acknowledgements only.
    pose = None
    motion = None

    def __post_init__(self):
        if not valid_request_id(self.id):
            raise ProtocolError("visual stage: invalid request ID")
        if (type(self.settle_seconds) not in (int, float) or not math.isfinite(self.settle_seconds) or
                not 0 <= self.settle_seconds <= MAX_SETTLE_SECONDS):
            raise ProtocolError(f"visual stage: settle_seconds must be within [0, {MAX_SETTLE_SECONDS}]")
        object.__setattr__(self, "settle_seconds", float(self.settle_seconds))
        object.__setattr__(self, "spawns", tuple(self.spawns))
        if len(self.spawns) > MAX_SPAWNS:
            raise ProtocolError(f"visual stage: at most {MAX_SPAWNS} spawns")
        if self.location is None and not self.spawns:
            raise ProtocolError("visual stage: a stage names a location, a spawn, or both")
        object.__setattr__(self, "explosions", tuple(self.explosions))
        if len(self.explosions) > MAX_EXPLOSIONS:
            raise ProtocolError(f"visual stage: at most {MAX_EXPLOSIONS} explosions")
        if any(explosion.before_end_s > self.settle_seconds for explosion in self.explosions):
            raise ProtocolError("visual stage: an explosion's before_end_s exceeds the settle")
        if self.reuse_within_m is not None and (
                self.location is None or type(self.reuse_within_m) not in (int, float)
                or not 0 < self.reuse_within_m <= MAX_REUSE_METRES):
            raise ProtocolError(f"visual stage: reuse_within_m needs a location and must be within "
                                f"(0, {MAX_REUSE_METRES}]")

    def to_toml(self) -> str:
        result = (f"command = {json.dumps(self.command.value)}\n"
                  f"id = {json.dumps(self.id)}\n\n"
                  "[stage]\n"
                  f"settle_seconds = {json.dumps(self.settle_seconds)}\n")
        if self.reuse_within_m is not None:
            result += f"reuse_within_m = {json.dumps(float(self.reuse_within_m))}\n"
        if self.location is not None:
            result += "\n[stage.location]\n" + self.location.toml_body()
        if self.environment is not None:
            result += self.environment.to_toml().replace("[environment]", "\n[stage.environment]", 1)
        for spawn in self.spawns:
            result += ("\n[[stage.spawn]]\n"
                       f"tags = {json.dumps(spawn.tags)}\n" + spawn.placement.toml_body())
        for explosion in self.explosions:
            result += "\n[[stage.explosion]]\n" + explosion.toml_body()
        return result

    @classmethod
    def from_toml(cls, request_id: str, value, context="scene.stage") -> "StageRequest":
        """Read an experiment's `[scene.stage]` table into a request with the given ID."""
        if not isinstance(value, dict):
            raise ProtocolError(f"visual stage: {context} must be a table")
        unknown = set(value) - {"settle_seconds", "location", "spawn", "explosion"}
        if unknown:
            raise ProtocolError(f"visual stage: {context} has unknown keys {sorted(unknown)}")
        location = value.get("location")
        if location is not None:
            location = _placement(location, f"{context}.location")
        spawns = value.get("spawn", [])
        if not isinstance(spawns, list):
            raise ProtocolError(f"visual stage: {context}.spawn must be an array of tables")
        parsed = []
        for index, spawn in enumerate(spawns):
            item = f"{context}.spawn[{index}]"
            if not isinstance(spawn, dict) or "tags" not in spawn:
                raise ProtocolError(f"visual stage: {item} must be a table with tags")
            parsed.append(StageSpawn(spawn["tags"], _placement(
                {key: item_value for key, item_value in spawn.items() if key != "tags"}, item)))
        explosions = value.get("explosion", [])
        if not isinstance(explosions, list):
            raise ProtocolError(f"visual stage: {context}.explosion must be an array of tables")
        blasts = []
        for index, explosion in enumerate(explosions):
            item = f"{context}.explosion[{index}]"
            if (not isinstance(explosion, dict) or not {"position", "before_end_s"} <= set(explosion)
                    or set(explosion) - {"position", "before_end_s", "weapon"}):
                raise ProtocolError(
                    f"visual stage: {item} must be a table of position, before_end_s, and weapon")
            blasts.append(StageExplosion(explosion["position"], explosion["before_end_s"],
                                         explosion.get("weapon", "grenade")))
        if "settle_seconds" not in value:
            raise ProtocolError(f"visual stage: {context} needs settle_seconds")
        return cls(request_id, value["settle_seconds"], location, tuple(parsed),
                   explosions=tuple(blasts))


def _placement(value, context) -> Placement:
    if not isinstance(value, dict) or "position" not in value or set(value) - {"position", "yaw_deg"}:
        raise ProtocolError(f"visual stage: {context} must be a table of position and yaw_deg")
    try:
        return Placement(value["position"], value.get("yaw_deg", 0.0))
    except ProtocolError as error:
        raise ProtocolError(f"{error} in {context}") from error


@dataclass(frozen=True)
class StageAck:
    id: str
    player_position: tuple[float, float, float] | None
    distance_m: float | None
    spawns_submitted: int
    spawns_present: int
    reused: bool = False
    outcome: AckOutcome = field(default=AckOutcome.STAGED, init=False)

    @classmethod
    def from_wire(cls, value):
        object_value(value)
        position = value.get("player_position")
        if position is not None:
            position = _position(position, "player_position")
        distance = value.get("distance_m")
        if distance is not None and (type(distance) not in (int, float) or not math.isfinite(distance) or
                                     distance < 0):
            raise ProtocolError("visual stage: invalid distance_m")
        return cls(text(value, "id"), position, None if distance is None else float(distance),
                   integer(value, "spawns_submitted", minimum=0),
                   integer(value, "spawns_present", minimum=0), value.get("reused") is True)
