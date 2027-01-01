"""BigQuery's own square root of a NUMERIC."""

from __future__ import annotations

from scripts.form_progress.constants import BINARY_ROOT_DIGITS, ROOT_DECIMALS


def binary_root(steps: int) -> int:
    """`NumericValue::Sqrt` of googlesql's numeric_value.cc, both sides in steps of 1e-9."""
    scale: int = 10**ROOT_DECIMALS
    one: int = 1 << BINARY_ROOT_DIGITS
    value: int = ((steps << BINARY_ROOT_DIGITS) + scale // 2) // scale
    if value in (0, one):
        return value // one * scale
    power: int = value.bit_length() - 1 - BINARY_ROOT_DIGITS
    half_power: int = (power + power % 2) // 2
    near_one: int = _moved(number=value, digits=-2 * half_power)
    root: int = near_one
    rest: int = one // 2 - _moved(number=near_one, digits=-1)
    size: int = abs(rest)
    while size:
        root = _product(left=root, right=one + rest)
        rest = size = _product(left=_product(left=one + one // 2 + rest, right=size), right=size)
    return _product(left=_moved(number=root, digits=half_power), right=scale)


def _product(*, left: int, right: int) -> int:
    return _moved(number=left * right, digits=-BINARY_ROOT_DIGITS)


def _moved(*, number: int, digits: int) -> int:
    """`number` times 2 to the `digits`, halves up."""
    if digits >= 0:
        return number << digits
    return (number >> -digits) + (number >> (-digits - 1) & 1)
