"""The input rows a cast to a whole number must be answered on."""

from __future__ import annotations

from itertools import product

from scripts.form_progress._helpers.operation_rows import are_held
from scripts.form_progress.models import Requirement, Step
from scripts.form_progress.types import Operand, Row
from scripts.form_requirements._helpers.decimals import decimal_text
from scripts.form_requirements._helpers.wholes import whole_limits
from scripts.form_requirements.models import DecimalType, WholeType
from scripts.form_requirements.types import NumberType


def cast_rows(*, requirement: Requirement, step: Step) -> list[Row]:
    """Both sides of zero, of each end of the type and of where it has gone round once."""
    operand: Operand = step
    while isinstance(operand, Step):
        operand = operand.operands[0]
    if operand not in requirement.columns or not isinstance(step.result, WholeType):
        return []
    low, high = whole_limits(step.result)
    round_trip: int = high - low + 1
    edges: tuple[int, ...] = (0, low, high, low - round_trip, high + round_trip)
    values: list[str] = [
        value for edge in edges for value in _around(edge=edge, kind=requirement.columns[operand])
    ]
    if len(requirement.columns) == 1:
        rows: list[Row] = [(value,) for value in values]
    else:
        is_first: bool = next(iter(requirement.columns)) == operand
        rows = [
            (value, beside) if is_first else (beside, value)
            for value, beside in product(values, ("1", "0", None))
        ]
    return [row for row in dict.fromkeys(rows) if are_held(requirement=requirement, row=row)]


def _around(*, edge: int, kind: NumberType) -> list[str]:
    """The whole numbers up to 2 away, and for a decimal also a last digit and a half."""
    if not isinstance(kind, DecimalType):
        return [str(edge + more) for more in range(-2, 3)]
    unit: int = 10**kind.scale
    half: int = unit // 2
    nears: set[int] = {0, 1, half - 1, half, half + 1, unit - 1, unit, unit + half, 2 * unit}
    return [
        decimal_text(steps=edge * unit + sign * near, kind=kind)
        for near, sign in product(sorted(nears), (-1, 1))
    ]
