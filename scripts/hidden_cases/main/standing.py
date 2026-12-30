"""Where a form's hidden cases stand."""

from __future__ import annotations

from scripts.hidden_cases.constants import ATTEMPT, FAILED, NONE, PASSED, PENDING, RESULT, STALE
from scripts.hidden_cases.models import Recorded


def standing(*, record: tuple[Recorded, ...], source: str) -> str:
    """Judged by the last attempt alone, so an older pass never stands in for it."""
    attempts: list[Recorded] = [entry for entry in record if entry.kind == ATTEMPT]
    if not attempts:
        return NONE
    results: list[Recorded] = [
        entry
        for entry in record[record.index(attempts[-1]) :]
        if entry.kind == RESULT and entry.sealed == attempts[-1].sealed
    ]
    if not results:
        return PENDING
    if any(result.outcome != PASSED for result in results):
        return FAILED
    return PASSED if results[-1].source == source else STALE
