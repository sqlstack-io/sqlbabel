"""Divisions whose answers fall between two last decimals."""

from __future__ import annotations

from scripts.form_requirements._helpers.decimals import largest_steps
from scripts.form_requirements._helpers.nearest import nearest_pairs
from scripts.form_requirements._helpers.quotients import postgres_decimals
from scripts.form_requirements.constants import BY_VALUE_DECIMALS
from scripts.form_requirements.models import DecimalType, RoundingPair


def rounding_pairs(
    *, dividend: DecimalType, divisor: DecimalType, decimals: int
) -> tuple[RoundingPair, ...]:
    """Answers a third, half and two thirds past a decimal, and as close to one as can be."""
    shift: int = decimals + divisor.scale - dividend.scale
    one: int = 10 ** max(-shift, 0)
    pairs: list[RoundingPair] = [
        RoundingPair("a third past", one, 3),
        RoundingPair("two thirds past", 2 * one, 3),
    ]
    half: RoundingPair = (
        RoundingPair("half past an even digit", 1, 2 ** (shift + 1))
        if shift >= 0
        else RoundingPair("half past an even digit", one // 2, 1)
    )
    pairs += [
        half,
        RoundingPair("half past an odd digit", 3 * half.dividend, half.divisor),
        *nearest_pairs(dividend=dividend, divisor=divisor, decimals=decimals),
    ]
    return tuple(
        pair
        for pair in pairs
        if pair.dividend <= largest_steps(dividend) and pair.divisor <= largest_steps(divisor)
    )


def by_value_rounding_pairs(
    *, dividend: DecimalType, divisor: DecimalType
) -> tuple[RoundingPair, ...]:
    """The same pairs at the first number of decimals PostgreSQL keeps for the pair itself."""
    pairs: dict[str, RoundingPair] = {}
    for decimals in BY_VALUE_DECIMALS:
        for pair in rounding_pairs(dividend=dividend, divisor=divisor, decimals=decimals):
            if postgres_decimals(pair=pair, dividend=dividend, divisor=divisor) == decimals:
                pairs.setdefault(pair.name, pair)
    return tuple(pairs.values())
