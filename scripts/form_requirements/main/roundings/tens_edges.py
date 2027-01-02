"""The 64-bit floating-point numbers a rounding to tens must be tested on."""

from __future__ import annotations

from fractions import Fraction

from scripts.form_requirements._helpers.floats import both_beside, nearest_float
from scripts.form_requirements.constants import (
    DIGITS_OF,
    EVEN_TENS_LARGER,
    EVEN_TENS_TRIED,
    EXACT_NUMBER,
    HALF_TO_EVEN,
    LARGE_TENS,
    SHORTEST_TEXT,
    SPREAD,
    TENS_EACH,
    TENS_TRIED,
)
from scripts.form_requirements.main.roundings.rounded_decimals import rounded_decimals
from scripts.form_requirements.models import FloatType


def tens_edges(*, tens: int, rounding: str) -> tuple[str, ...]:
    """Both signs of halves, multiples and large numbers, and those whose text rounds elsewhere."""
    kind: FloatType = FloatType(64)
    power: int = 10**tens
    last: int = 2 ** DIGITS_OF[kind.bits]
    middles: list[int] = [times * power // 2 for times in range(1, TENS_EACH + 1)]
    middles += [(last // power + 1) * power, (last // power) * power - power // 2]
    middles += [2 ** (DIGITS_OF[kind.bits] + more) for more in range(TENS_EACH)]
    middles += [7 * power // 2] * (rounding == HALF_TO_EVEN)
    found: list[float] = [float(text) for text in LARGE_TENS]
    for middle in middles:
        found += both_beside(number=nearest_float(value=Fraction(middle), kind=kind), kind=kind)
    found += _told_apart(tens=tens, kind=kind, rounding=rounding)
    signed: list[str] = []
    for one in found:
        signed += [repr(one), repr(-one)]
    return tuple(dict.fromkeys(signed))


def _told_apart(*, tens: int, kind: FloatType, rounding: str) -> list[float]:
    """Numbers beside a half that their text rounds differently, if a power of ten has any."""
    half: int = 10**tens // 2
    to_even: bool = rounding == HALF_TO_EVEN
    first: int = 2 ** (DIGITS_OF[kind.bits] + tens - 1) // (2 * half) + 1
    first *= EVEN_TENS_LARGER if to_even else 1
    found: list[float] = []
    for number in range(1, (EVEN_TENS_TRIED if to_even else TENS_TRIED) + 1):
        written: int = (2 * (first + number * SPREAD) + 1) * half
        value: float = nearest_float(value=Fraction(written), kind=kind)
        by_exact, by_text = (
            rounded_decimals(value=value, decimals=-tens, rule=rule, rounding=rounding)
            for rule in (EXACT_NUMBER, SHORTEST_TEXT)
        )
        if by_exact != by_text and len(found) < TENS_EACH:
            found.append(value)
    return found
