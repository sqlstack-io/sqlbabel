"""The input rows a square root must be answered on."""

from __future__ import annotations

import math
from itertools import product

from scripts.form_progress._helpers.operation_rows import are_held
from scripts.form_progress._helpers.steps import column_of, steps_of
from scripts.form_progress.constants import DECIMAL_ROOT, SQUARE_REMAINDERS, WHOLE_ROOTS
from scripts.form_progress.main.rows.decimal_root_rows import decimal_root_rows
from scripts.form_progress.models import Requirement, Step
from scripts.form_progress.types import Row
from scripts.form_requirements._helpers.floats import smallest_float
from scripts.form_requirements.constants import DIGITS_OF
from scripts.form_requirements.models import FloatType


def square_root_rows(*, requirement: Requirement, step: Step) -> list[Row]:
    """Whole roots, numbers just below zero, and those whose roots are closest to a middle."""
    if step.operation == DECIMAL_ROOT:
        return decimal_root_rows(requirement=requirement, step=step)
    (operand,) = step.operands
    name: str | None = column_of(operand=operand, requirement=requirement)
    beside: str = "1" if name else "0"
    for part in steps_of(operand):
        for one in part.operands:
            name = name or column_of(operand=one, requirement=requirement)
    kind: object = requirement.columns.get(name or "")
    if not isinstance(kind, FloatType):
        return []
    smallest: float = smallest_float(kind)
    rows: list[Row] = []
    for value in (*WHOLE_ROOTS, -1.0, -smallest, 3 * smallest, *_closest_to_middle()):
        row: list[str] = [repr(value) if one == name else beside for one in requirement.columns]
        rows.append(tuple(row))
    return [row for row in rows if are_held(requirement=requirement, row=row)]


def _closest_to_middle() -> list[float]:
    """64-bit numbers whose exact roots are nearest the middle of two others, on both sides."""
    digits: int = DIGITS_OF[64]
    found: set[float] = set()
    for extra, remainder in product((0, 1), SQUARE_REMAINDERS):
        bits: int = digits + 1 + extra
        root: int = _root(remainder=remainder, bits=bits)
        for one, more in product((root, -root), (0, 2 ** (bits - 1))):
            middle: int = (one + more) % 2**bits
            number: int = (middle**2 - remainder) >> bits
            if middle >> digits == 1 and number >> (digits - 1) == 1:
                found.add(math.ldexp(number, extra))
    return sorted(found)


def _root(*, remainder: int, bits: int) -> int:
    """The odd number whose square leaves `remainder` when divided by two to the power `bits`."""
    root: int = 1
    for bit in range(3, bits):
        if (root**2 - remainder) >> bit & 1:
            root += 1 << (bit - 1)
    return root
