"""How far a warehouse's answer may be from the exact one, which is what was measured on it."""

from __future__ import annotations

from scripts.form_progress.constants import MATHS_LIMITS, NEAR_ONE, POWER_LIMITS
from scripts.form_progress.models import WorkedFloat


def last_steps(*, worked: WorkedFloat, warehouse: str) -> int:
    """The limit counted in neighbouring 64-bit numbers, for a power by its base. 0 is exact."""
    if worked.function is not None:
        return MATHS_LIMITS[worked.function][warehouse]
    if worked.base is None:
        return 0
    usual, near_one = POWER_LIMITS[warehouse]
    return near_one if abs(abs(worked.base) - 1) <= NEAR_ONE else usual
