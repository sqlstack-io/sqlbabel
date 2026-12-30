"""Divisions whose answers fall between two last decimals."""

from __future__ import annotations

from scripts.form_requirements._helpers.decimals import largest_steps
from scripts.form_requirements.exceptions import FewerDecimalsError
from scripts.form_requirements.models import DecimalType, RoundingPair


def rounding_pairs(
    *, dividend: DecimalType, divisor: DecimalType, decimals: int
) -> tuple[RoundingPair, ...]:
    """Answers a third and two thirds past a decimal, and exactly half when the types allow one."""
    shift: int = decimals + divisor.scale - dividend.scale
    if shift < 0:
        raise FewerDecimalsError(f"{decimals} decimals from {dividend} / {divisor}")
    pairs: tuple[RoundingPair, ...] = (
        RoundingPair("a third past", 1, 3),
        RoundingPair("two thirds past", 2, 3),
    )
    halving: int = 2 ** (shift + 1)
    if halving > largest_steps(divisor):
        return pairs
    return (
        *pairs,
        RoundingPair("half past an even digit", 1, halving),
        RoundingPair("half past an odd digit", 3, halving),
    )
