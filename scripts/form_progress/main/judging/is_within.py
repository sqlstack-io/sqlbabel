"""Whether two answers of a power are close enough."""

from __future__ import annotations

import math
import struct
import sys


def is_within(*, left: float, right: float, steps: int) -> bool:
    """Whether two numbers with one sign are this close. Zero is close only to itself."""
    if right == math.inf:
        return steps > 0 and left == sys.float_info.max
    if not (math.isfinite(left) and math.isfinite(right)) or left * math.copysign(1, right) <= 0:
        return False
    return right != 0 and abs(_place(left) - _place(right)) <= steps


def _place(number: float) -> int:
    """The place of a number's size among all 64-bit ones."""
    place: int = struct.unpack("<q", struct.pack("<d", abs(number)))[0]
    return place
