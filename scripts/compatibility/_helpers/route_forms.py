"""Apply the pilot witness rule only after accounting for every linked case."""

from collections import defaultdict

from scripts.compatibility.constants import (
    CANDIDATE,
    EFFECT,
    EMPTY,
    EXCLUDED,
    MATCH,
    MATCHING_ERROR,
    MET,
    REJECTION,
    ROWS,
    UNMEASURED,
)
from scripts.compatibility.exceptions import InputMismatch
from scripts.compatibility.types import Row


def route_forms(
    *, index: Row, cases: dict[str, Row], proven: frozenset[str] = frozenset()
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
            **({"unproven_steps": unproven} if unproven else {}),
        }
    return result


def unproven_steps(*, linked: set[str], cases: dict[str, Row], proven: frozenset[str]) -> list[str]:
    """Return the steps the linked cases' conversions use that the writer has not proven."""
    used: set[str] = set()
    for ref in linked:
        used.update(cases[ref].get("steps", ()))
    return sorted(used - proven)
