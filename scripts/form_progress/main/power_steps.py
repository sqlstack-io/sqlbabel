"""How far a warehouse's power may be from the exact one, which is what was measured on it."""

from __future__ import annotations

import math
import struct

from scripts.form_progress.constants import NEAR_ONE


def power_steps(*, base: float, usual: int, near_one: int) -> int:
    """The limit for this base, counted in neighbouring 64-bit numbers."""
    return near_one if abs(abs(base) - 1) <= NEAR_ONE else usual


def is_within(*, left: float, right: float, steps: int) -> bool:
    """Whether two finite numbers with one sign are this close. Zero is close only to itself."""
    if not (math.isfinite(left) and math.isfinite(right)) or left * math.copysign(1, right) <= 0:
        return False
    return right != 0 and abs(_place(left) - _place(right)) <= steps


def _place(number: float) -> int:
    """The place of a number's size among all 64-bit ones."""
    place: int = struct.unpack("<q", struct.pack("<d", abs(number)))[0]
    return place
