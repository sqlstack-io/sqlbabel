"""A rounding to decimals or tens as the written SQL does it, which a known difference names."""

from __future__ import annotations

from dataclasses import replace

from scripts.form_progress.constants import (
    EXACT_NUMBER,
    ROUND_DECIMALS,
    ROUND_TENS,
    ROUNDED_HALVES,
    ROUNDS_BY,
    RULE,
    SHORTEST_TEXT,
    ZERO,
)
from scripts.form_progress.models import Requirement, Step
from scripts.form_progress.types import Operand


def rounded_by(
    *, requirement: Requirement, warehouse: str, differences: list[str]
) -> Requirement | None:
    """`requirement` in the target's own way, or `None` unless it is named and the last step."""
    asked: Operand = requirement.asks
    if ROUNDED_HALVES not in differences or not isinstance(asked, Step):
        return None
    settings: dict[str, object] = {**asked.settings}
    if asked.operation == ROUND_TENS and asked.settings[RULE] == SHORTEST_TEXT:
        settings[RULE] = EXACT_NUMBER
    elif asked.operation == ROUND_DECIMALS:
        settings[RULE], settings[ZERO] = ROUNDS_BY[warehouse]
    else:
        return None
    return replace(requirement, asks=replace(asked, settings=settings))
