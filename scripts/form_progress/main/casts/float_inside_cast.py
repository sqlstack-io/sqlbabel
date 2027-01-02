"""The floating-point number that a cast to a decimal is given."""

from __future__ import annotations

from fractions import Fraction

from scripts.form_progress._helpers.steps import kind_of
from scripts.form_progress.constants import (
    AS_FLOAT,
    DIVIDE_BY_ZERO,
    ERROR,
    FLOAT_DIVIDE,
    FLOAT_OPERATIONS,
    NEGATE_FLOAT,
    ON_ZERO,
    RULE,
)
from scripts.form_progress.exceptions import UnsupportedColumnsError
from scripts.form_progress.models import Requirement, Step, WorkedFloat
from scripts.form_progress.types import Operand, Values
from scripts.form_requirements._helpers.floats import float_of
from scripts.form_requirements.main.floats.as_float import as_float
from scripts.form_requirements.main.floats.float_result import float_result
from scripts.form_requirements.models import DecimalType, FloatResult, FloatType
from scripts.form_requirements.types import AnswerType


def float_inside_cast(*, operand: Operand, values: Values, requirement: Requirement) -> WorkedFloat:
    """A column, or one calculation of columns and written numbers. NULL on a side gives NULL."""
    if not isinstance(operand, Step) or operand.operation == AS_FLOAT:
        return _given(_side(operand=operand, values=values, requirement=requirement))
    kind: AnswerType | None = kind_of(operand=operand, requirement=requirement)
    if not isinstance(kind, FloatType) or operand.operation not in (
        NEGATE_FLOAT,
        *FLOAT_OPERATIONS,
    ):
        raise UnsupportedColumnsError(requirement.sql)
    sides: list[float | None] = [
        _side(operand=one, values=values, requirement=requirement) for one in operand.operands
    ]
    numbers: list[float] = [side for side in sides if side is not None]
    if len(numbers) < len(sides):
        return _given(None)
    if operand.operation == NEGATE_FLOAT:
        return _given(-numbers[0])
    left, right = numbers
    if operand.operation == FLOAT_DIVIDE and not right:
        if operand.settings[ON_ZERO] != ERROR:
            raise UnsupportedColumnsError(requirement.sql)
        return WorkedFloat(
            number=None, errors=frozenset({DIVIDE_BY_ZERO}), past=False, too_large=False
        )
    found: FloatResult = float_result(
        operator=FLOAT_OPERATIONS[operand.operation], left=left, right=right, kind=kind
    )
    return WorkedFloat(number=found.number, errors=frozenset(), past=found.past, too_large=False)


def _given(number: float | None) -> WorkedFloat:
    return WorkedFloat(number=number, errors=frozenset(), past=False, too_large=False)


def _side(*, operand: Operand, values: Values, requirement: Requirement) -> float | None:
    """A column or a written number, on its own or turned into floating point."""
    is_turned: bool = isinstance(operand, Step) and operand.operation == AS_FLOAT
    inner: Operand = operand.operands[0] if is_turned and isinstance(operand, Step) else operand
    if isinstance(inner, Step):
        raise UnsupportedColumnsError(requirement.sql)
    source: AnswerType | None = kind_of(operand=inner, requirement=requirement)
    kind: AnswerType | None = kind_of(operand=operand, requirement=requirement)
    text: str | None = values.get(inner, inner)
    if not isinstance(kind, FloatType):
        raise UnsupportedColumnsError(requirement.sql)
    if text is None:
        return None
    if isinstance(source, FloatType) or not isinstance(operand, Step):
        number: float = float_of(text=text, kind=source if isinstance(source, FloatType) else kind)
        return float_of(text=repr(number), kind=kind)
    return as_float(
        value=Fraction(text),
        decimals=source.scale if isinstance(source, DecimalType) else 0,
        rule=operand.settings[RULE],
        kind=kind,
    )
