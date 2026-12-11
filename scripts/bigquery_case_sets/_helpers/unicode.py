"""Reading the Unicode Character Database files the case sets come from."""

from __future__ import annotations

import hashlib
from collections.abc import Iterator
from pathlib import Path

from scripts.bigquery_case_sets.constants import (
    ASCII_END,
    CAPITAL_SIGMA,
    CASE_FOLDING,
    COMBINING_FIELD,
    DECOMPOSITION_FIELD,
    HEX_BASE,
    LOWER_FIELD,
    NORMALIZATION_PROPS,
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


def normalized_since(*, ucd: Path, base: str, latest: str) -> set[int]:
    """Characters new since `base` that NFC may change or compose.

    Each has a combining class or a canonical decomposition, or is a part of another's after its
    first.
    """
    base_points: set[int] = {
        int(line.split(";")[0], HEX_BASE)
        for line in pinned_text(ucd=ucd, version=base, name=UNICODE_DATA).splitlines()
    }
    combining: set[int] = set()
    later_parts: set[int] = set()
    for line in pinned_text(ucd=ucd, version=latest, name=UNICODE_DATA).splitlines():
        fields: list[str] = line.split(";")
        point: int = int(fields[0], HEX_BASE)
        if fields[DECOMPOSITION_FIELD] and not fields[DECOMPOSITION_FIELD].startswith("<"):
            combining.add(point)
            later_parts.update(
                int(code, HEX_BASE) for code in fields[DECOMPOSITION_FIELD].split()[1:]
            )
        if fields[COMBINING_FIELD] != "0":
            combining.add(point)
    return (combining | later_parts) - base_points


def folded_into_ascii(*, ucd: Path, latest: str) -> set[int]:
    """Characters above ASCII that NFKC case folding may turn into ASCII text.

    Each folds to text holding ASCII or to nothing, or may compose with the character before it
    (NFKC_QC Maybe).
    """
    points: set[int] = set()
    for span, fields in property_spans(
        text=pinned_text(ucd=ucd, version=latest, name=NORMALIZATION_PROPS)
    ):
        if fields[1] == "NFKC_QC" and fields[2] == "M":
            points.update(span)
        if fields[1] == "NFKC_CF":
            mapping: str = fields[2] if len(fields) > 2 else ""
            folded: list[int] = [int(code, HEX_BASE) for code in mapping.split()]
            if not folded or any(code < ASCII_END for code in folded):
                points.update(span)
    return {point for point in points if point >= ASCII_END}


def property_spans(*, text: str) -> Iterator[tuple[range, list[str]]]:
    """Each data line of a derived property file: its code points and its fields."""
    for line in text.splitlines():
        data: str = line.split("#")[0].strip()
        if not data:
            continue
        fields: list[str] = [field.strip() for field in data.split(";")]
        low, _, high = fields[0].partition("..")
        yield range(int(low, HEX_BASE), int(high or low, HEX_BASE) + 1), fields


def compatibility_special(*, ucd: Path, latest: str) -> set[int]:
    """Characters NFKC maps unlike NFC.

    The full compatibility decomposition of each differs from its full canonical one.
    """
    mappings: dict[int, list[str]] = {}
    for line in pinned_text(ucd=ucd, version=latest, name=UNICODE_DATA).splitlines():
        fields: list[str] = line.split(";")
        if fields[DECOMPOSITION_FIELD]:
            mappings[int(fields[0], HEX_BASE)] = fields[DECOMPOSITION_FIELD].split()

    def full(point: int, *, compatibility: bool) -> list[int]:
        parts: list[str] | None = mappings.get(point)
        if not parts or (parts[0].startswith("<") and not compatibility):
            return [point]
        return [
            code
            for part in parts
            if not part.startswith("<")
            for code in full(int(part, HEX_BASE), compatibility=compatibility)
        ]

    return {
        point
        for point in mappings
        if full(point, compatibility=True) != full(point, compatibility=False)
    }


def casefold_special(*, ucd: Path, base: str, latest: str) -> set[int]:
    """Characters whose BigQuery case folding differs from DuckDB's lower.

    Each folds unlike its simple lowercase, or its simple lowercase changed since `base`.
    """
    base_lower: dict[int, int] = simple_mappings(
        text=pinned_text(ucd=ucd, version=base, name=UNICODE_DATA), field=LOWER_FIELD
    )
    latest_lower: dict[int, int] = simple_mappings(
        text=pinned_text(ucd=ucd, version=latest, name=UNICODE_DATA), field=LOWER_FIELD
    )
    folds: dict[int, list[int]] = {}
    for span, fields in property_spans(
        text=pinned_text(ucd=ucd, version=latest, name=CASE_FOLDING)
    ):
        if fields[1] in {"C", "F"}:
            folds[span.start] = [int(code, HEX_BASE) for code in fields[2].split()]
    folded: set[int] = {
        point
        for point in folds.keys() | latest_lower.keys()
        if folds.get(point, [point]) != [latest_lower.get(point, point)]
    }
    return folded | changed(base=base_lower, latest=latest_lower)


def quick_check_unstable(*, ucd: Path, latest: str, form: str) -> set[int]:
    """Characters normalizing to `form` may change, reorder or compose.

    Each has the quick check property `<form>_QC` No or Maybe, or a combining class; text holding
    none of them is already in that form.
    """
    points: set[int] = {
        int(fields[0], HEX_BASE)
        for fields in (
            line.split(";")
            for line in pinned_text(ucd=ucd, version=latest, name=UNICODE_DATA).splitlines()
        )
        if fields[COMBINING_FIELD] != "0"
    }
    for span, fields in property_spans(
        text=pinned_text(ucd=ucd, version=latest, name=NORMALIZATION_PROPS)
    ):
        if fields[1] == f"{form}_QC" and fields[2] in {"N", "M"}:
            points.update(span)
    return points


def ranges(points: set[int]) -> list[tuple[int, int]]:
    """The points as sorted inclusive ranges of consecutive code points."""
    runs: list[tuple[int, int]] = []
    for point in sorted(points):
        if runs and runs[-1][1] + 1 == point:
            runs[-1] = (runs[-1][0], point)
        else:
            runs.append((point, point))
    return runs
