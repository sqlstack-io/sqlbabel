"""The divisions whose answers come closest to a last decimal, or to half way between two."""

from __future__ import annotations

import math
from fractions import Fraction
from math import gcd

from scripts.form_requirements._helpers.decimals import decimal_text, largest_steps
from scripts.form_requirements._helpers.floats import largest_float
from scripts.form_requirements._helpers.wholes import whole_limits
from scripts.form_requirements.models import DecimalType, FloatType, ListType, RoundingPair
from scripts.form_requirements.types import NumberType


def nearest_pairs(
    *, dividend: DecimalType, divisor: DecimalType, decimals: int
) -> tuple[RoundingPair, ...]:
    """With the largest divisor that allows it: a larger divisor lands closer."""
    shift: int = decimals + divisor.scale - dividend.scale
    if shift < 0:
        steps: int = min(largest_steps(divisor), largest_steps(dividend) // 10**-shift)
    else:
        steps = 10 ** min(dividend.precision, divisor.precision) - 1
    return nearest_to(dividend=dividend, divisor_steps=steps, shift=shift)


def nearest_to(
    *, dividend: DecimalType, divisor_steps: int, shift: int
) -> tuple[RoundingPair, ...]:
    """The same for one divisor. `shift` moves a quotient of steps to steps of its last decimal."""
    if not divisor_steps or (shift >= 0 and gcd(divisor_steps, 10) > 1):
        return ()
    pairs: list[RoundingPair] = []
    for name, point in (("a last decimal", 1), ("half way", 2)):
        if shift < 0:
            at: int = divisor_steps * 10**-shift // point
            below, above = at - 1, at + 1
        else:
            one_past: int = pow(point * 10**shift, -1, divisor_steps) if divisor_steps > 1 else 0
            below, above = divisor_steps - one_past, one_past
        pairs += [
            RoundingPair(f"closest below {name}", below, divisor_steps),
            RoundingPair(f"closest above {name}", above, divisor_steps),
        ]
    return tuple(pair for pair in pairs if 0 < pair.dividend <= largest_steps(dividend))


def shared_numbers(kinds: tuple[NumberType, NumberType]) -> list[Fraction]:
    """One, the largest number both types have exactly, and both below zero."""
    unit: int = 10 ** min(_scale(kind) for kind in kinds)
    largest: Fraction = min(_largest(kind) for kind in kinds)
    whole: Fraction = Fraction(math.floor(largest * unit), unit)
    return [Fraction(1), Fraction(-1), whole, -whole]


def numbers_around(*, number: Fraction, kind: NumberType) -> list[str]:
    """The type's last number at or below `number`, and the one on either side of that."""
    if isinstance(kind, FloatType):
        found: float = float(number)
        near: tuple[float, ...] = (
            math.nextafter(found, -math.inf),
            found,
            math.nextafter(found, math.inf),
        )
        return [repr(one) for one in near]
    steps: int = math.floor(number * 10 ** _scale(kind))
    if isinstance(kind, DecimalType):
        return [decimal_text(steps=one, kind=kind) for one in (steps - 1, steps, steps + 1)]
    return [str(one) for one in (steps - 1, steps, steps + 1)]


def _scale(kind: NumberType) -> int:
    return kind.scale if isinstance(kind, DecimalType) else 0


def _largest(kind: NumberType) -> Fraction:
    if isinstance(kind, (FloatType, ListType)):
        return Fraction(largest_float(FloatType(kind.bits)))
    if isinstance(kind, DecimalType):
        return Fraction(largest_steps(kind), 10**kind.scale)
    return Fraction(whole_limits(kind)[1])
