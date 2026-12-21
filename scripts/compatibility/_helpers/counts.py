"""Count statement references independently of their citations."""

import json
from collections import Counter
from pathlib import Path

from scripts.compatibility.constants import (
    BOUNDED,
    CASE_REFUSALS,
    EFFECT,
    MATCH,
    MET,
    MISSING,
    REFUSED,
    ROWS,
    SOURCE_ERROR,
    SOURCES,
    UNMEASURED,
)
from scripts.compatibility.exceptions import InputMismatch
from scripts.compatibility.types import Row


def assessed_states(*, forms: dict[str, str], receipts: dict[str, Row]) -> Counter[str]:
    """A standalone refusal cannot replace a matching session read."""
    outcomes: dict[str, str] = forms.copy()
    for form, item in receipts.items():
        if forms[form] != MATCH:
            outcomes[form] = item["outcome"]
    return Counter(outcomes.values())


def fraction(*, numerator: int, denominator: int) -> Row:
    return {
        "count": numerator,
        "total": denominator,
        "percent": round(100 * numerator / denominator, 2) if denominator else None,
    }


def read_cases(*, results: Path, hashes: list[Row], outcomes: dict[str, str]) -> dict[str, Row]:
    cases: dict[str, Row] = {}
    for item in hashes:
        ref, key = item["case_reference"], item["case_hash"]
        if ref.endswith("~canonical"):
            continue
        if ref in cases or ref not in outcomes:
            raise InputMismatch(f"unexpected case: {ref}")
        path: Path = results / f"{key}.json"
        receipt: Row = (
            json.loads(path.read_text())
            if path.exists()
            else {"outcome": "missing", "case_hash": key}
        )
        source: str = receipt["outcome"]
        outcome: str = outcomes[ref]
        if receipt["case_hash"] != key or (source == MISSING) != outcome.startswith("unrecorded_"):
            raise InputMismatch(f"receipt mismatch: {ref}")
        if source not in SOURCES or (outcome in (MATCH, BOUNDED) and source not in (ROWS, EFFECT)):
            raise InputMismatch(f"incompatible source outcome: {ref}")
        cases[ref] = {
            "hash": key,
            "source": source,
            "outcome": outcome,
            "rows": receipt["row_count"] if source == ROWS else None,
        }
    if cases.keys() != outcomes.keys():
        raise InputMismatch("statement baseline has stale references")
    return cases


def query_counts(cases: dict[str, Row]) -> Row:
    successful: list[Row] = [case for case in cases.values() if case["source"] == ROWS]
    matched: list[Row] = [case for case in successful if case["outcome"] == MATCH]
    return {
        "matching": fraction(numerator=len(matched), denominator=len(successful)),
        "empty_matches": sum(case["rows"] == 0 for case in matched),
        "distinct_row_hashes": len({case["hash"] for case in successful}),
        "sources": dict(Counter(case["source"] for case in cases.values())),
        "row_outcomes": dict(Counter(case["outcome"] for case in successful)),
    }


def witnesses(*, baseline: Row, obligations: list[Row], cases: dict[str, Row]) -> dict[str, Row]:
    if {item["id"] for item in obligations} != baseline["obligations"].keys():
        raise InputMismatch("stale obligation baseline")
    found: dict[str, Row] = {}
    for item in obligations:
        form: str = item["form"]
        if (
            not item["required"]
            or baseline["obligations"][item["id"]] != MET
            or form in baseline["not_translatable"]
        ):
            continue
        for citation in item["cases"]:
            ref: str = citation.removeprefix("cases/")
            case: Row = cases[ref]
            if case["outcome"] == MATCH and case["rows"]:
                found.setdefault(
                    form,
                    {"obligation": item["id"], "reference": ref, "state": baseline["forms"][form]},
                )
                break
    return found


def case_refusals(
    *, baseline: Row, obligations: list[Row], cases: dict[str, Row]
) -> dict[str, Row]:
    """The required examples refuse, even where another construct blocked them first."""
    found: dict[str, Row] = {}
    for form, reason in CASE_REFUSALS.items():
        required: set[str] = set()
        for item in obligations:
            if item["form"] == form and item["required"]:
                required.update(ref.removeprefix("cases/") for ref in item["cases"])
        refs: list[str] = sorted(required)
        if (
            baseline["forms"].get(form) != UNMEASURED
            or not refs
            or any(
                cases[ref]["outcome"] != REFUSED or cases[ref]["source"] not in (ROWS, SOURCE_ERROR)
                for ref in refs
            )
        ):
            raise InputMismatch(f"review the recorded refusals for {form}")
        found[form] = {
            "outcome": REFUSED,
            "reason": reason,
            "references": refs,
            "sources": dict(Counter(cases[ref]["source"] for ref in refs)),
        }
    return found
