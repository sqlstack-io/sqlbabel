"""How far a warehouse's answer may be from the exact one, which is what was measured on it."""

from __future__ import annotations

import math

from scripts.form_progress.constants import (
    COSECANT,
    LOG_GAMMA,
    LOG_GAMMA_GAP,
    LONG_SIDE,
    MATHS_LIMITS,
    NEAR_ONE,
    POLE_LIMITS,
    POLE_WAREHOUSES,
    POWER_LIMITS,
    SECANT,
)
from scripts.form_progress.models import Allowance, WorkedFloat


def last_steps(*, worked: WorkedFloat, warehouse: str) -> Allowance:
    """The limit counted in neighbouring 64-bit numbers, for a power by its base. 0 is exact."""
    if worked.steps_past is not None:
        most: int = MATHS_LIMITS[LONG_SIDE][warehouse]
        return Allowance(steps=most if worked.steps_past <= most else 0)
    if worked.steps:
        return Allowance(steps=worked.steps)
    if worked.function is not None:
        usual_steps: int = MATHS_LIMITS[worked.function][warehouse]
        if worked.function == LOG_GAMMA and (worked.base or 0) < 0:
            return Allowance(steps=usual_steps, gap=LOG_GAMMA_GAP)
        is_wave: bool = worked.function in (SECANT, COSECANT)
        if not is_wave or warehouse not in POLE_WAREHOUSES or abs(worked.base or 0) <= 1:
            return Allowance(steps=usual_steps)
        size: float = abs(worked.number or 0)
        return Allowance(
            steps=next((steps for least, steps in POLE_LIMITS if size >= least), usual_steps)
        )
    if worked.base is None or math.isinf(worked.number or 0):
        return Allowance()
    usual, near_one = POWER_LIMITS[warehouse]
    return Allowance(steps=near_one if abs(abs(worked.base) - 1) <= NEAR_ONE else usual)
