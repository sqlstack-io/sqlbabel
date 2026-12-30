"""The divisions whose answers come closest to a last decimal, or to half way between two."""

from __future__ import annotations

from math import gcd

from scripts.form_requirements._helpers.decimals import largest_steps
from scripts.form_requirements.models import DecimalType, RoundingPair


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
