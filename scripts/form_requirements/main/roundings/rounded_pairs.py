"""The pairs a rounding of their floating-point sum or quotient must be tested on."""

from __future__ import annotations

from scripts.form_requirements._helpers.decimals import decimal_text
from scripts.form_requirements._helpers.floats import float_beside
from scripts.form_requirements.constants import ADD, HALVES_TESTED, QUOTIENT
from scripts.form_requirements.models import DecimalType, FloatType
from scripts.form_requirements.types import NumberType


def rounded_pairs(*, operator: str, kind: NumberType) -> tuple[tuple[str, str], ...]:
    """Two columns of this type whose answer is at, beside or only just reaches a half."""
    pairs: list[tuple[str, str]] = []
    if operator == QUOTIENT:
        pairs = _quotients(kind)
    elif operator == ADD:
        pairs = _sums(kind)
    return tuple(dict.fromkeys(pairs))


def _quotients(kind: NumberType) -> list[tuple[str, str]]:
    """Both signs of whole numbers and halves up to 3.5, and the quotients next to them."""
    pairs: list[tuple[str, str]] = []
    for twice in range(HALVES_TESTED):
        if isinstance(kind, FloatType):
            above: float = float_beside(number=twice, steps=1, kind=kind)
            below: float = float_beside(number=twice, steps=-1, kind=kind) if twice else -above
            near: list[float] = [below, float(twice), above]
            for number in near:
                pairs += [(repr(number), "2.0"), (repr(-number), "2.0")]
        elif isinstance(kind, DecimalType):
            size: int = 10 ** (kind.precision - 2)
            divisor: str = decimal_text(steps=2 * size, kind=kind)
            for steps in (twice * size - 1, twice * size, twice * size + 1):
                pairs += [
                    (decimal_text(steps=steps, kind=kind), divisor),
                    (decimal_text(steps=-steps, kind=kind), divisor),
                ]
    return pairs


def _sums(kind: NumberType) -> list[tuple[str, str]]:
    """Both signs of sums at and beside whole numbers and halves, and those that only reach them."""
    if not isinstance(kind, FloatType):
        return []
    pairs: list[tuple[str, str]] = []
    for twice in range(1, HALVES_TESTED):
        half: float = twice / 2
        below: float = float_beside(number=half, steps=-1, kind=kind)
        above: float = float_beside(number=half, steps=1, kind=kind)
        for one, other in (
            (half, 0.0),
            (below, 0.0),
            (above, 0.0),
            (below, half - below),
            (half, (half - below) / 4),
            (half + 1, -1.0),
        ):
            pairs += [(repr(one), repr(other)), (repr(-one), repr(-other))]
    return pairs
