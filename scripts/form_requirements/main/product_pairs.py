"""The pairs every multiply must be tested on."""

from __future__ import annotations

from scripts.form_requirements._helpers.steps import signed_pairs, step_sizes
from scripts.form_requirements.constants import SIGNED_128_LIMIT
from scripts.form_requirements.models import DecimalType


def product_pairs(
    *, left: DecimalType, right: DecimalType, result: DecimalType, rights: tuple[int, ...] = ()
) -> tuple[tuple[int, int], ...]:
    """In steps of last decimals: answers at the largest that fits, at 128 bits and at a half."""
    limit: int = 10 ** (result.precision - result.scale + left.scale + right.scale)
    dropped: int = left.scale + right.scale - result.scale
    half: int = 5 * 10 ** (dropped - 1) if dropped > 0 else 0
    pairs: set[tuple[int, int]] = set()
    for step in rights or step_sizes(right):
        for target in (limit, SIGNED_128_LIMIT, half, 3 * half):
            pairs |= {(target // step + more, step) for more in (-1, 0, 1)}
    if half and not rights:
        zeros: int = min(dropped - 1, right.precision - 1)
        near: int = half // 10**zeros
        pairs |= {(near + more, 10**zeros) for more in (-1, 0, 1)}
    return signed_pairs(pairs=pairs, left=left, right=right)
