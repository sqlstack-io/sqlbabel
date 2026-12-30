"""The divisions whose answers are the largest their type holds, or just too large."""

from __future__ import annotations

from scripts.form_requirements._helpers.decimals import largest_steps
from scripts.form_requirements.models import DecimalType, RoundingPair


def largest_answers(
    *, dividend: DecimalType, divisor: DecimalType, result: DecimalType
) -> tuple[RoundingPair, ...]:
    """Over the smallest divisor. Some engines check their storage, which holds up to 1.7 times."""
    places: int = result.precision - result.scale + dividend.scale - divisor.scale
    if places < 0:
        return ()
    first: int = 10**places
    pairs: tuple[RoundingPair, ...] = (
        RoundingPair("largest answer that fits", first - 1, 1),
        RoundingPair("first answer too large", first, 1),
        RoundingPair("answer half as large again", first + first // 2, 1),
        RoundingPair("answer twice as large", 2 * first, 1),
    )
    return tuple(pair for pair in pairs if 0 < pair.dividend <= largest_steps(dividend))
