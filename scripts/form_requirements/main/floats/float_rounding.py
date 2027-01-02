"""The floating-point numbers a rounding to a whole one must be tested on."""

from __future__ import annotations

from scripts.form_requirements._helpers.floats import float_beside
from scripts.form_requirements.constants import DIGITS_OF
from scripts.form_requirements.models import FloatType


def float_rounding(kind: FloatType) -> tuple[str, ...]:
    """Both signs of numbers beside each half, near zero and where numbers stop having halves."""
    last: int = 2 ** (DIGITS_OF[kind.bits] - 1)
    found: list[float] = []
    for whole in (0, 1, 2, 3, last - 2, last - 1):
        half: float = whole + 0.5
        found += [
            float(whole),
            float_beside(number=float(whole), steps=1, kind=kind),
            float_beside(number=half, steps=-1, kind=kind),
            half,
            float_beside(number=half, steps=1, kind=kind),
            float_beside(number=float(whole + 1), steps=-1, kind=kind),
        ]
    found += [float(last), float(last + 1)]
    signed: list[str] = []
    for number in found:
        signed += [repr(number), repr(-number)]
    return tuple(dict.fromkeys(signed))
