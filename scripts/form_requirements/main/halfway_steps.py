"""The exact numbers that show how a type is turned into floating point."""

from __future__ import annotations

from fractions import Fraction

from scripts.form_requirements._helpers.floats import nearest_float
from scripts.form_requirements.constants import (
    DIGITS_OF,
    HALFWAY_SEED,
    HALFWAY_SPREAD,
)
from scripts.form_requirements.models import FloatType


def halfway_steps(*, digits: int, decimals: int, kind: FloatType) -> tuple[int, ...]:
    """Numbers, in steps of the last decimal, whose digits or value are halfway between floats."""
    held: int = DIGITS_OF[kind.bits]
    steps: list[int] = []
    longest: int = (10**digits).bit_length() - 1
    lengths: set[int] = {*range(held + 1, longest, HALFWAY_SPREAD), longest}
    for place, length in enumerate(sorted(length for length in lengths if length > held)):
        odd: int = 1 << (held - 1) | (HALFWAY_SEED * (place + 1)) % (1 << (held - 1)) | 1
        for whole in (odd, odd + 1):
            middle: int = (2 * whole + 1) << (length - held - 1)
            steps += [middle - 1, middle, middle + 1]
        steps += _around(steps=odd << (length - held), decimals=decimals, kind=kind)
    return tuple(dict.fromkeys(step for step in steps if 0 < step < 10**digits))


def _around(*, steps: int, decimals: int, kind: FloatType) -> list[int]:
    """The last decimals on both sides of the middle between two floats near this number."""
    if not decimals:
        return []
    unit: int = 10**decimals
    low: Fraction = Fraction(nearest_float(value=Fraction(steps, unit), kind=kind))
    power: int = low.numerator.bit_length() - low.denominator.bit_length()
    gap: Fraction = Fraction(2) ** (power - DIGITS_OF[kind.bits])
    floor: int = int((low + gap / 2) * unit)
    return [floor, floor + 1]
