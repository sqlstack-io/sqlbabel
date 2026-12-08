"""Reading the Unicode Character Database files the case sets come from."""

from __future__ import annotations

import hashlib
from pathlib import Path

from scripts.bigquery_case_sets.constants import (
    CAPITAL_SIGMA,
    HEX_BASE,
    LOWER_FIELD,
    PINNED_SHA256,
    SPECIAL_CASING,
    UNICODE_DATA,
    UPPER_FIELD,
)


def pinned_text(*, ucd: Path, version: str, name: str) -> str:
    """The file `<name stem>-<version>.txt` under `ucd`, which must hash to its pinned SHA-256."""
    path: Path = ucd / f"{Path(name).stem}-{version}.txt"
    data: bytes = path.read_bytes()
    if hashlib.sha256(data).hexdigest() != PINNED_SHA256[(version, name)]:
        raise SystemExit(f"case sets: {path} is not Unicode {version}'s {name}")
    return data.decode()


def simple_mappings(*, text: str, field: int) -> dict[int, int]:
    """Each code point's simple case mapping in the UnicodeData field `field`."""
    mappings: dict[int, int] = {}
    for line in text.splitlines():
        fields: list[str] = line.split(";")
        if fields[field]:
            mappings[int(fields[0], HEX_BASE)] = int(fields[field], HEX_BASE)
    return mappings


def changed(*, base: dict[int, int], latest: dict[int, int]) -> set[int]:
    """The code points whose simple mapping differs between two versions."""
    return {point for point in base.keys() | latest.keys() if base.get(point) != latest.get(point)}


def special(
    *, text: str, base_upper: dict[int, int], base_lower: dict[int, int]
) -> tuple[set[int], set[int]]:
    """SpecialCasing's unconditional entries unlike the base simple mapping, with final sigma."""
    upper: set[int] = set()
    lower: set[int] = {CAPITAL_SIGMA}
    for line in text.splitlines():
        data: str = line.split("#")[0].strip()
        if not data:
            continue
        fields: list[str] = [field.strip() for field in data.split(";")]
        point: int = int(fields[0], HEX_BASE)
        if fields[4]:
            continue
        if [int(code, HEX_BASE) for code in fields[3].split()] != [base_upper.get(point, point)]:
            upper.add(point)
        if [int(code, HEX_BASE) for code in fields[1].split()] != [base_lower.get(point, point)]:
            lower.add(point)
    return upper, lower


def case_sets(*, ucd: Path, base: str, latest: str) -> tuple[set[int], set[int]]:
    """The UPPER and LOWER sets: special casing and simple mappings changed since `base`."""
    base_text: str = pinned_text(ucd=ucd, version=base, name=UNICODE_DATA)
    latest_text: str = pinned_text(ucd=ucd, version=latest, name=UNICODE_DATA)
    base_upper: dict[int, int] = simple_mappings(text=base_text, field=UPPER_FIELD)
    base_lower: dict[int, int] = simple_mappings(text=base_text, field=LOWER_FIELD)
    upper: set[int]
    lower: set[int]
    upper, lower = special(
        text=pinned_text(ucd=ucd, version=latest, name=SPECIAL_CASING),
        base_upper=base_upper,
        base_lower=base_lower,
    )
    upper |= changed(base=base_upper, latest=simple_mappings(text=latest_text, field=UPPER_FIELD))
    lower |= changed(base=base_lower, latest=simple_mappings(text=latest_text, field=LOWER_FIELD))
    return upper, lower


def ranges(points: set[int]) -> list[tuple[int, int]]:
    """The points as sorted inclusive ranges of consecutive code points."""
    runs: list[tuple[int, int]] = []
    for point in sorted(points):
        if runs and runs[-1][1] + 1 == point:
            runs[-1] = (runs[-1][0], point)
        else:
            runs.append((point, point))
    return runs
