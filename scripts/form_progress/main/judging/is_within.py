"""Whether two answers of a power are close enough."""

from __future__ import annotations

import math
import struct
import sys

from scripts.form_progress.models import Allowance


def is_within(*, left: float, right: float, allowed: Allowance) -> bool:
    """Whether two numbers with one sign are this close. Zero is close only to itself."""
    if right == math.inf:
        return allowed.steps > 0 and left == sys.float_info.max
    if math.isfinite(left) and abs(left - right) <= allowed.gap and left and right:
        return True
    if not (math.isfinite(left) and math.isfinite(right)) or left * math.copysign(1, right) <= 0:
        return False
    return right != 0 and abs(_place(left) - _place(right)) <= allowed.steps


def _place(number: float) -> int:
    """The place of a number's size among all 64-bit ones."""
    place: int = struct.unpack("<q", struct.pack("<d", abs(number)))[0]
    return place
