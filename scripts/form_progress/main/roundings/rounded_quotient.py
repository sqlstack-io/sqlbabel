"""A divide rounded to a number of digits, once or as PostgreSQL does it."""

from __future__ import annotations

from fractions import Fraction

from scripts.form_progress._helpers.steps import decimal_of
from scripts.form_progress.constants import DIGITS, ROUNDING
from scripts.form_progress.models import Requirement, Step
from scripts.form_requirements._helpers.quotients import postgres_decimals
from scripts.form_requirements._helpers.rounded import signed_rounded
from scripts.form_requirements.constants import HALF_AWAY_FROM_ZERO
from scripts.form_requirements.models import DecimalType, RoundingPair


def rounded_quotient(
    *, requirement: Requirement, step: Step, sides: tuple[Fraction, Fraction], twice: bool
) -> Fraction:
    """`twice` rounds first to the decimals that PostgreSQL picks from the two values."""
    (divide,) = step.operands
    left, right = sides
    quotient: Fraction = left / right
    if twice and quotient and isinstance(divide, Step):
        dividend, divisor = (
            decimal_of(operand=one, requirement=requirement) for one in divide.operands
        )
        decimals: int = postgres_decimals(
            pair=RoundingPair(
                name=requirement.sql,
                dividend=_steps(number=left, kind=dividend),
                divisor=_steps(number=right, kind=divisor),
            ),
            dividend=dividend,
            divisor=divisor,
        )
        quotient = signed_rounded(value=quotient, decimals=decimals, rounding=HALF_AWAY_FROM_ZERO)
    return signed_rounded(
        value=quotient, decimals=step.settings[DIGITS], rounding=step.settings[ROUNDING]
    )


def _steps(*, number: Fraction, kind: DecimalType) -> int:
    return int(abs(number) * 10**kind.scale)
