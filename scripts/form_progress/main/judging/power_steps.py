"""How far a warehouse's power may be from the exact one, which is what was measured on it."""

from __future__ import annotations

from scripts.form_progress.constants import NEAR_ONE


def power_steps(*, base: float, usual: int, near_one: int) -> int:
    """The limit for this base, counted in neighbouring 64-bit numbers."""
    return near_one if abs(abs(base) - 1) <= NEAR_ONE else usual
