"""The pairs every add and subtract must be tested on."""

from __future__ import annotations

from itertools import product

from scripts.form_requirements._helpers.steps import signed_pairs, step_sizes
from scripts.form_requirements.constants import SIGNED_128_LIMIT
from scripts.form_requirements.models import DecimalType


def sum_pairs(
    *, left: DecimalType, right: DecimalType, result: DecimalType, rights: tuple[int, ...] = ()
) -> tuple[tuple[int, int], ...]:
    """The same for an add or subtract, and sides past the answer's type that cancel out."""
    scale: int = max(left.scale, right.scale)
    left_unit, right_unit = 10 ** (scale - left.scale), 10 ** (scale - right.scale)
    limit: int = 10 ** (result.precision - result.scale + scale)
    dropped: int = scale - result.scale
    half: int = 5 * 10 ** (dropped - 1) if dropped > 0 else 0
    pairs: set[tuple[int, int]] = set()
    for step in rights or (0, *step_sizes(right)):
        moved: int = step * right_unit
        for target in (limit, SIGNED_128_LIMIT, half, 3 * half):
            for total in (target, target - moved, target + moved):
                pairs |= {(total // left_unit + more, step) for more in (-1, 0, 1)}
    if not rights:
        for target, step in product((limit, SIGNED_128_LIMIT, half, 3 * half), (0, 1)):
            pairs |= {(step, target // right_unit + more) for more in (-1, 0, 1)}
    return signed_pairs(pairs=pairs, left=left, right=right)
