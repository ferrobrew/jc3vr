"""Writes the generated data tables under ``data/`` as TOML.

The tables are arrays of records, so a file is a header comment, then one ``[[<array>]]`` table per
record. A record is a dict of scalars, lists, and at most one level of nested dicts, which become
``[<array>.<key>]`` sub-tables. A value of ``None`` is left out of the file, which the Rust side
reads as an absent optional key.

The layout is the one ``tools/tuning-docs`` writes, so that its check passes on a fresh file without
a rewrite: the header and the comment above the first record are the docs of the Rust types that
read the file, wrapped at the same width, and the keys inside a record carry no comments. The caller
passes those two texts; ``scripts/tuning_docs.sh check`` reports any that differ from the docs.

Standard library only: Python has ``tomllib`` for reading TOML but no writer, and these tables need
only the few forms below.
"""

import json
import math
from collections.abc import Iterable
from pathlib import Path

# The column the comments wrap at, as in tools/tuning-docs.
WIDTH = 100


def write(path: Path, header: str, array: str, record_doc: str, records: Iterable[dict]) -> None:
    """Write ``records`` to ``path``: ``header`` above the file, ``record_doc`` above the first
    ``[[array]]`` table."""
    path.write_text(render(header, array, record_doc, records))


def render(header: str, array: str, record_doc: str, records: Iterable[dict]) -> str:
    out = [_comment(header), "\n", _comment(record_doc)]
    first = True
    for record in records:
        if not first:
            out.append("\n")
        first = False
        out.append(f"[[{array}]]\n")
        tables = []
        for key, value in record.items():
            if value is None:
                continue
            if isinstance(value, dict):
                tables.append((key, value))
            else:
                out.append(f"{_key(key)} = {_value(value)}\n")
        for key, table in tables:
            fields = [(k, v) for k, v in table.items() if v is not None]
            if not fields:
                continue
            out.append(f"\n[{array}.{_key(key)}]\n")
            for k, v in fields:
                out.append(f"{_key(k)} = {_value(v)}\n")
    return "".join(out)


def _comment(text: str) -> str:
    """``text`` wrapped into ``# `` lines the way tools/tuning-docs wraps a comment."""
    lines = []
    line = ""
    for word in text.split():
        if line and len(line) + 1 + len(word) > WIDTH - 2:
            lines.append(line)
            line = ""
        line = f"{line} {word}" if line else word
    if line:
        lines.append(line)
    return "".join(f"# {line}\n" for line in lines)


def _key(key: str) -> str:
    if key and all(c.isascii() and (c.isalnum() or c in "-_") for c in key):
        return key
    return json.dumps(key, ensure_ascii=False)


def _value(value, *, lines: bool = True) -> str:
    """``value`` as a TOML value. A list of lists takes a line per item when ``lines``, such as an
    outline's segments; inside such an item everything stays on its line."""
    if isinstance(value, bool):
        return "true" if value else "false"
    if isinstance(value, int):
        return str(value)
    if isinstance(value, float):
        if math.isnan(value):
            return "nan"
        if math.isinf(value):
            return "inf" if value > 0 else "-inf"
        return repr(value)
    if isinstance(value, str):
        return json.dumps(value, ensure_ascii=False)
    if isinstance(value, (list, tuple)):
        if lines and value and all(isinstance(item, (list, tuple)) for item in value):
            return "[\n" + "".join(f"    {_value(item, lines=False)},\n" for item in value) + "]"
        return "[" + ", ".join(_value(item, lines=False) for item in value) + "]"
    raise TypeError(f"cannot write {value!r} as TOML")
