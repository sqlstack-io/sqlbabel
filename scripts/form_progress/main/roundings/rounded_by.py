"""A rounding to decimals or tens as the written SQL does it, which a known difference names."""

from __future__ import annotations

from dataclasses import replace

from scripts.form_progress.constants import (
    ANY_TEXT,
    EVEN_BY,
    ROUND_DECIMALS,
    ROUND_TENS,
    ROUNDED_HALVES,
    ROUNDING,
    ROUNDS_BY,
    RULE,
    TENS_BY,
    TENS_EVEN_BY,
    ZERO,
)
from scripts.form_progress.models import Requirement, Step
from scripts.form_progress.types import Operand
from scripts.form_requirements.constants import HALF_TO_EVEN


def rounded_by(
    *, requirement: Requirement, warehouse: str, differences: list[str]
) -> Requirement | None:
    """`requirement` in the target's own way, or `None` unless it is named and the last step."""
    asked: Operand = requirement.asks
    if ROUNDED_HALVES not in differences or not isinstance(asked, Step):
        return None
    settings: dict[str, object] = {**asked.settings}
    to_even: bool = asked.settings.get(ROUNDING) == HALF_TO_EVEN
    if asked.operation == ROUND_TENS and asked.settings[RULE] == ANY_TEXT:
        settings[RULE] = (TENS_EVEN_BY if to_even else TENS_BY)[warehouse]
    elif asked.operation == ROUND_DECIMALS:
        settings[RULE], settings[ZERO] = (EVEN_BY if to_even else ROUNDS_BY)[warehouse]
    else:
        return None
    return replace(requirement, asks=replace(asked, settings=settings))
