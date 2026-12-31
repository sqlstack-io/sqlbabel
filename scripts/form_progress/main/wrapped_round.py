"""What Snowflake and ClickHouse give for a rounded number past 38 digits, as measured on both."""

from __future__ import annotations

from fractions import Fraction

from scripts.form_progress.constants import DIGITS, PAST, ROUNDING, WRAPS
from scripts.form_progress.models import Step
from scripts.form_requirements._helpers.rounded import signed_rounded
from scripts.form_requirements.constants import (
    DOWN,
    HALF_TO_EVEN,
    SIGNED_128_LIMIT,
    UP,
)


def wrapped_round(*, step: Step, number: Fraction, decimals: int) -> Fraction:
    """ClickHouse wraps the answer. Snowflake wraps what it adds to round, then cuts digits off."""
    unit: int = 10 ** (decimals - step.settings[DIGITS])
    steps: int = int(number * 10**decimals)
    rounding: str = step.settings[ROUNDING]
    if step.settings[PAST] == WRAPS or rounding in (DOWN, UP):
        right: Fraction = signed_rounded(
            value=number, decimals=step.settings[DIGITS], rounding=rounding
        )
        return Fraction(_wrapped(int(right * 10**decimals)), 10**decimals)
    moved: int = _wrapped(steps + (unit // 2 if steps >= 0 else -(unit // 2)))
    units: int = abs(moved) // unit
    is_tie: bool = 2 * (abs(steps) % unit) == unit
    if rounding == HALF_TO_EVEN and is_tie and units % 2:
        units -= 1
    return Fraction(units * unit * (1 if moved >= 0 else -1), 10**decimals)


def _wrapped(number: int) -> int:
    return (number + SIGNED_128_LIMIT) % (2 * SIGNED_128_LIMIT) - SIGNED_128_LIMIT
