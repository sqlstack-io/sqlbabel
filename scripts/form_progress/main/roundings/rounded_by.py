"""A rounding to decimals as the target does it, which a known difference names."""

from __future__ import annotations

from dataclasses import replace

from scripts.form_progress.constants import (
    ROUND_DECIMALS,
    ROUNDED_HALVES,
    ROUNDS_BY,
    RULE,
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
    if asked.operation != ROUND_DECIMALS:
        return None
    rule, zero = ROUNDS_BY[warehouse]
    settings: dict[str, object] = {**asked.settings, RULE: rule, ZERO: zero}
    return replace(requirement, asks=replace(asked, settings=settings))
