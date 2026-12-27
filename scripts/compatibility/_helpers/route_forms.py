"""Apply the pilot witness rule only after accounting for every linked case."""

import json
from collections import defaultdict
from pathlib import Path

from scripts.compatibility.constants import (
    CANDIDATE,
    EFFECT,
    EMPTY,
    EMULATED,
    EXCLUDED,
    HELPER_SETUP,
    LOAD_H3,
    MATCH,
    MATCHING_ERROR,
    MET,
    NATIVE,
    REJECTION,
    ROWS,
    SPELLING_BLOCKS,
    STEPPED,
    UNMEASURED,
)
from scripts.compatibility.exceptions import InputMismatch
from scripts.compatibility.types import Row


def route_forms(
    *,
    index: Row,
    cases: dict[str, Row],
    proven: frozenset[str] = frozenset(),
    blocks: dict[str, str] | None = None,
) -> dict[str, Row]:
    required: dict[str, list[Row]] = defaultdict(list)
    refs: dict[str, set[str]] = defaultdict(set)
    effects: set[str] = set()
    for item in index["obligations"]:
        if item["required"]:
            required[item["form"]].append(item)
            if item["kind"] == EFFECT:
                effects.add(item["form"])
    for ref, links in index["forms"].items():
        for form in links:
            if form not in effects or cases[ref]["effect"]:
                refs[form].add(ref)
    result: dict[str, Row] = {}
    for entry in index["catalogue"]:
        if entry["state"] == EXCLUDED:
            continue
        key: str = entry["id"]
        linked: set[str] = refs[key]
        if len(linked) != entry["statements"]:
            raise InputMismatch(f"inconsistent form links: {key}")
        missing: list[str] = []
        for obligation in required[key]:
            cited: list[str] = [s.removeprefix("cases/") for s in obligation.get("cases", [])]
            if (
                not cited
                or index["states"][obligation["id"]] != MET
                or obligation.get("expects") == REJECTION
                or any(cases[r]["reason"] not in (ROWS, EMPTY, MATCHING_ERROR) for r in cited)
            ):
                missing.append(obligation["id"])
        gaps: list[str] = sorted(
            ref for ref in linked if cases[ref]["reason"] not in (ROWS, EMPTY, MATCHING_ERROR)
        )
        witnesses: int = sum(cases[ref]["reason"] == ROWS for ref in linked)
        unproven: list[str] = unproven_steps(linked=linked, cases=cases, proven=proven)
        state: str = "partial" if linked else UNMEASURED
        if (
            witnesses
            and not gaps
            and required[key]
            and not missing
            and not unproven
            and entry["state"].startswith(MATCH)
        ):
            state = CANDIDATE
        result[key] = {
            "reader_state": entry["state"],
            "linked_cases": sorted(linked),
            "state": state,
            "nonempty": witnesses,
            "missing_obligations": missing,
            "unmet_cases": gaps,
            "obligations": len(required[key]),
            "credit": credit(linked=linked, cases=cases, blocks=blocks or {}),
            **({"unproven_steps": unproven} if unproven else {}),
        }
    return result


def unproven_steps(*, linked: set[str], cases: dict[str, Row], proven: frozenset[str]) -> list[str]:
    """Return the steps the linked cases' conversions use that the writer has not proven."""
    used: set[str] = set()
    for ref in linked:
        used.update(cases[ref].get("steps", ()))
    return sorted(used - proven)


def credit(*, linked: set[str], cases: dict[str, Row], blocks: dict[str, str]) -> str:
    """Whether the linked cases' non-spelling blocks are none, all their own steps', or not."""
    emulated: bool = False
    for ref in linked:
        if cases[ref].get("scripted"):
            return EMULATED
        meaning: set[str] = set(cases[ref].get("blocks", ())) - SPELLING_BLOCKS
        stepped: set[str] = {
            blocks[name]
            for step in cases[ref].get("steps", ())
            if (name := step.split("(")[0]) in blocks
        }
        if meaning - stepped:
            return EMULATED
        emulated = emulated or bool(meaning)
    return STEPPED if emulated else NATIVE


def scripted(conversion: Row) -> bool:
    """Whether a conversion runs a script, Python or setup beyond the H3 load and helper macros."""
    setup: list[str] = conversion.get("setup") or []
    return bool(
        conversion.get("python")
        or conversion.get("statements")
        or any(s != LOAD_H3 and not s.startswith(HELPER_SETUP) for s in setup)
    )


def pin_losses(*, base: Path, head: Path) -> list[str]:
    """A different form gaining credit cannot offset a loss on the same source cases."""
    before: dict[tuple[str, str, str, str], dict[str, Row]] = {}
    with base.open() as stream:
        for line in stream:
            row: Row = json.loads(line)
            if row["credited"]:
                key: tuple[str, str, str, str] = (
                    row["writer"],
                    row["input"],
                    row["mode"],
                    row["form"],
                )
                before.setdefault(key, {})[row["case"]] = row
    if not before:
        raise InputMismatch(f"no baseline credit in {base}")
    changed: set[tuple[str, str, str, str]] = set()
    unchanged_failures: set[tuple[str, str, str, str]] = set()
    with head.open() as stream:
        for line in stream:
            row = json.loads(line)
            key = row["writer"], row["input"], row["mode"], row["form"]
            if key not in before:
                continue
            if row["credited"]:
                del before[key]
                continue
            old: Row = before[key].pop(row["case"], {})
            if (
                row["unproven_steps"]
                or row["missing_obligations"]
                or not row["obligations"]
                or not row["reader_state"].startswith(MATCH)
            ):
                unchanged_failures.add(key)
            if not row["case_passed"] or (not row["nonempty"] and old.get("reason") == ROWS):
                if (
                    old.get("source_hash")
                    and row["source_hash"]
                    and old["source_hash"] != row["source_hash"]
                ):
                    changed.add(key)
                else:
                    unchanged_failures.add(key)
    return [
        " / ".join(key)
        for key, missing in sorted(before.items())
        if missing or key not in changed or key in unchanged_failures
    ]
