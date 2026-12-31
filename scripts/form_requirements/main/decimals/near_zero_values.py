"""The values a column must be tested on when the other side is a constant."""

from __future__ import annotations

from scripts.form_requirements._helpers.decimals import decimal_text, largest_steps
from scripts.form_requirements.constants import NEAR_ZERO_STEPS
from scripts.form_requirements.main.decimals.decimal_extremes import decimal_extremes
from scripts.form_requirements.models import DecimalType


def near_zero_values(kind: DecimalType) -> tuple[str | None, ...]:
    """Every extreme, then the values nearest zero on both sides, whose answers round every way."""
    values: list[str | None] = [extreme.value for extreme in decimal_extremes(kind)]
    for steps in range(1, min(NEAR_ZERO_STEPS, largest_steps(kind)) + 1):
        values += [decimal_text(steps=sign * steps, kind=kind) for sign in (1, -1)]
    return tuple(dict.fromkeys(values))
