"""The floating-point numbers a rounding to a whole one must be tested on."""

from __future__ import annotations

import struct

from scripts.form_requirements.constants import DIGITS_OF, STORED_AS
from scripts.form_requirements.models import FloatType


def float_rounding(kind: FloatType) -> tuple[str, ...]:
    """Both signs of numbers beside each half, near zero and where numbers stop having halves."""
    last: int = 2 ** (DIGITS_OF[kind.bits] - 1)
    found: list[float] = []
    for whole in (0, 1, 2, 3, last - 2, last - 1):
        half: float = whole + 0.5
        found += [
            float(whole),
            _beside(number=float(whole), steps=1, kind=kind),
            _beside(number=half, steps=-1, kind=kind),
            half,
            _beside(number=half, steps=1, kind=kind),
            _beside(number=float(whole + 1), steps=-1, kind=kind),
        ]
    found += [float(last), float(last + 1)]
    signed: list[str] = []
    for number in found:
        signed += [repr(number), repr(-number)]
    return tuple(dict.fromkeys(signed))


def _beside(*, number: float, steps: int, kind: FloatType) -> float:
    """The number of `kind` that many steps further from zero than a positive one or zero."""
    as_float, as_bits = STORED_AS[kind.bits]
    (bits,) = struct.unpack(as_bits, struct.pack(as_float, number))
    (found,) = struct.unpack(as_float, struct.pack(as_bits, bits + steps))
    return float(found)
