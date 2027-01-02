"""How many decimals PostgreSQL keeps for one pair of numbers."""

from __future__ import annotations

import math

from scripts.form_requirements.constants import (
    GROUP,
    GROUP_DIGITS,
    MOST_DECIMALS,
    POWER_GROUPS,
    SIGNIFICANT_DIGITS,
    SIGNIFICANT_POWER_DIGITS,
    SIGNIFICANT_ROOT_DIGITS,
)
from scripts.form_requirements.models import DecimalType, RoundingPair


def postgres_decimals(*, pair: RoundingPair, dividend: DecimalType, divisor: DecimalType) -> int:
    """`select_div_scale` of PostgreSQL's numeric.c, for two numbers above zero."""
    left_place, left_digit = _first_group(steps=pair.dividend, scale=dividend.scale)
    right_place, right_digit = _first_group(steps=pair.divisor, scale=divisor.scale)
    place: int = left_place - right_place - (1 if left_digit <= right_digit else 0)
    decimals: int = SIGNIFICANT_DIGITS - place * GROUP_DIGITS
    return min(max(decimals, dividend.scale, divisor.scale, 0), MOST_DECIMALS)


def postgres_root_decimals(*, steps: int, kind: DecimalType) -> int:
    """`numeric_sqrt` of PostgreSQL's numeric.c, for a number that is not below zero."""
    place: int = _first_group(steps=steps, scale=kind.scale)[0] if steps else 0
    return max(SIGNIFICANT_ROOT_DIGITS - place * GROUP_DIGITS // 2, kind.scale)


def postgres_power_decimals(*, steps: int, kind: DecimalType, exponent: int) -> int:
    """`power_var_int` of PostgreSQL's numeric.c, which sizes a power by its first 4 groups."""
    if not steps:
        return SIGNIFICANT_POWER_DIGITS
    padding: int = -kind.scale % GROUP_DIGITS
    first: int = abs(steps) * 10**padding
    place: int = -(kind.scale + padding)
    while first % GROUP == 0 or first >= GROUP**POWER_GROUPS:
        first //= GROUP
        place += GROUP_DIGITS
    size: int = int(exponent * (math.log10(first) + place))
    return max(SIGNIFICANT_POWER_DIGITS - size, kind.scale)


def _first_group(*, steps: int, scale: int) -> tuple[int, int]:
    """The place and value of the first digit of `steps` / 10**`scale` in base 10000."""
    padding: int = -scale % GROUP_DIGITS
    whole: int = steps * 10**padding
    place: int = -(scale + padding) // GROUP_DIGITS
    while whole >= GROUP:
        whole //= GROUP
        place += 1
    return place, whole
