"""The input rows a square root must be answered on."""

from __future__ import annotations

import math

from scripts.form_progress._helpers.operation_rows import are_held
from scripts.form_progress._helpers.steps import column_of, steps_of
from scripts.form_progress.models import Requirement, Step
from scripts.form_progress.types import Row
from scripts.form_requirements._helpers.floats import smallest_float
from scripts.form_requirements.constants import DIGITS_OF
from scripts.form_requirements.models import FloatType

_DOUBLE: FloatType = FloatType(64)
_REMAINDERS: range = range(-31, 34, 8)


def square_root_rows(*, requirement: Requirement, step: Step) -> list[Row]:
    """Whole roots, both ends, numbers just below zero, and roots closest to a rounding point."""
    values: list[float] = [
        4.0,
        2.0,
        0.25,
        -1.0,
        -smallest_float(_DOUBLE),
        math.nextafter(0.25, 0),
        math.ldexp(3, -1074),
        *_closest_to_half(),
    ]
    names: list[str] = list(requirement.columns)
    (operand,) = step.operands
    name: str | None = column_of(operand=operand, requirement=requirement)
    beside: str = "1" if name else "0"
    if name is None:
        inside: set[str | None] = {
            column_of(operand=one, requirement=requirement)
            for part in steps_of(operand)
            for one in part.operands
        }
        name = next((one for one in names if one in inside), None)
    rows: list[Row] = [
        tuple(repr(value) if one == name else beside for one in names) for value in values
    ]
    return [
        row
        for row in rows
        if name
        and isinstance(requirement.columns[name], FloatType)
        and are_held(requirement=requirement, row=row)
    ]


def _closest_to_half() -> list[float]:
    """Numbers whose exact roots are nearest the middle of two floating-point ones, both sides."""
    digits: int = DIGITS_OF[_DOUBLE.bits]
    found: list[float] = []
    for extra in (0, 1):
        bits: int = digits + 1 + extra
        for remainder in _REMAINDERS:
            root: int = _odd_root(remainder=remainder, bits=bits)
            for middle in {(sign * root + more) % 2**bits for sign in (1, -1) for more in (0, 2 ** (bits - 1))}:
                number: int = (middle**2 - remainder) >> bits
                if middle >> digits == 1 and number >> (digits - 1) == 1:
                    found.append(float(number << extra))
    return sorted(set(found))


def _odd_root(*, remainder: int, bits: int) -> int:
    """The number whose square leaves `remainder`, one more than a multiple of 8, at 2**bits."""
    root: int = 1
    for bit in range(3, bits):
        if (root**2 - remainder) >> bit & 1:
            root += 1 << (bit - 1)
    return root
