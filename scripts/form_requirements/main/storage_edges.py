"""The pairs a calculation behind a minus sign must be tested on."""

from __future__ import annotations

from scripts.form_requirements._helpers.decimals import largest_steps
from scripts.form_requirements._helpers.steps import signed_pairs
from scripts.form_requirements.constants import MULTIPLY, STORAGE_BITS
from scripts.form_requirements.models import DecimalType


def storage_edges(
    *, operator: str, left: DecimalType, right: DecimalType, result: DecimalType
) -> tuple[tuple[int, int], ...]:
    """In steps of last decimals: answers at the smallest number each storage holds, and near it."""
    is_product: bool = operator == MULTIPLY
    scale: int = left.scale + right.scale if is_product else max(left.scale, right.scale)
    unit: int = 10 ** max(scale - result.scale, 0)
    pairs: set[tuple[int, int]] = set()
    for bits in STORAGE_BITS.values():
        if is_product:
            pairs |= _products(power=bits - 1, unit=unit, left=left, right=right)
        else:
            for steps in (2 ** (bits - 1), 2 ** (bits - 1) - 1):
                pairs |= _sums(total=steps * unit, left=left, right=right)
    return signed_pairs(pairs=pairs, left=left, right=right)


def _products(
    *, power: int, unit: int, left: DecimalType, right: DecimalType
) -> set[tuple[int, int]]:
    """2 to the power, split between the sides as evenly as they allow, and one step less of one."""
    for first in sorted(range(power), key=lambda one: abs(2 * one - power)):
        one, other = 2**first * unit, 2 ** (power - first)
        if one <= largest_steps(left) and other <= largest_steps(right):
            return {(one, other), (one, other - 1)}
    return set()


def _sums(*, total: int, left: DecimalType, right: DecimalType) -> set[tuple[int, int]]:
    """The side with fewer decimals as large as it can be, and the other making up the rest."""
    is_turned: bool = left.scale < right.scale
    fine, coarse = (right, left) if is_turned else (left, right)
    unit: int = 10 ** (fine.scale - coarse.scale)
    most: int = min(largest_steps(coarse), total // unit)
    rest: int = total - most * unit
    if rest > largest_steps(fine):
        return set()
    return {(most, rest) if is_turned else (rest, most)}
