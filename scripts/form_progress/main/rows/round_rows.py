"""The input rows a rounding must be answered on."""

from __future__ import annotations

from decimal import Decimal
from fractions import Fraction

from scripts.form_progress._helpers.steps import decimal_of, kind_of
from scripts.form_progress.constants import (
    ADD,
    AS_DECIMAL,
    CAST_DECIMAL,
    CAST_FLOAT,
    DIGITS,
    DIVIDE,
    MAX_PRECISION,
    MULTIPLY,
    NEGATE,
    ROUND,
    ROUND_QUOTIENT,
    ROUND_TO_BIGINT,
    SUBTRACT,
)
from scripts.form_progress.exceptions import UnsupportedColumnsError
from scripts.form_progress.main.powers.square_rows import square_rows
from scripts.form_progress.main.rows.bigint_rows import bigint_rows
from scripts.form_progress.main.rows.cast_float_rows import cast_float_rows
from scripts.form_progress.main.rows.product_over_column import product_over_column
from scripts.form_progress.main.rows.rounded_twice_rows import rounded_twice_rows
from scripts.form_progress.models import Requirement, Step
from scripts.form_progress.types import Row
from scripts.form_requirements._helpers.decimals import decimal_text, largest_steps
from scripts.form_requirements._helpers.steps import past_38_digits
from scripts.form_requirements.main.roundings.rounded_quotient_pairs import rounded_quotient_pairs
from scripts.form_requirements.main.roundings.rounding_steps import rounding_steps
from scripts.form_requirements.main.wholes.whole_rounding import whole_rounding
from scripts.form_requirements.models import DecimalType, WholeType
from scripts.form_requirements.types import AnswerType


def round_rows(*, requirement: Requirement, step: Step) -> list[Row]:
    """The rows whose rounded number is beside a point where the answer changes."""
    if step.operation == ROUND_QUOTIENT:
        return rounded_twice_rows(requirement=requirement, step=step)
    if step.operation == ROUND_TO_BIGINT:
        return bigint_rows(requirement=requirement, step=step)
    (operand,) = step.operands
    while isinstance(operand, Step) and operand.operation in (
        AS_DECIMAL,
        CAST_DECIMAL,
        NEGATE,
        ROUND,
    ):
        (operand,) = operand.operands
    digits: int = step.settings[DIGITS]
    if isinstance(operand, Step) and operand.operation == CAST_FLOAT:
        return cast_float_rows(requirement=requirement, cast=operand, digits=digits)
    column: AnswerType | None = kind_of(operand=operand, requirement=requirement)
    if not isinstance(operand, Step):
        texts: list[str] = []
        if isinstance(column, WholeType):
            texts = [str(number) for number in whole_rounding(kind=column, digits=digits)]
        else:
            kind: DecimalType = decimal_of(operand=operand, requirement=requirement)
            texts = [
                decimal_text(steps=steps, kind=kind)
                for steps in rounding_steps(kind=kind, digits=digits)
            ]
        before: int = list(requirement.columns).index(operand)
        after: int = len(requirement.columns) - before - 1
        return [("1",) * before + (text,) + ("1",) * after for text in texts]
    if isinstance(column, WholeType):
        raise UnsupportedColumnsError(requirement.sql)
    if operand.operation == MULTIPLY and len(set(operand.operands)) == 1:
        return square_rows(requirement=requirement, square=operand, digits=digits)
    if all(one in requirement.columns for one in operand.operands):
        return _of_two_columns(requirement=requirement, inner=operand, digits=digits)
    if len(requirement.columns) > 1:
        rows: list[Row] = product_over_column(
            requirement=requirement, divide=operand, digits=digits
        )
        if not rows:
            raise UnsupportedColumnsError(requirement.sql)
        return rows
    return _beside_a_constant(requirement=requirement, inner=operand, digits=digits)


def _of_two_columns(*, requirement: Requirement, inner: Step, digits: int) -> list[Row]:
    left, right = (decimal_of(operand=one, requirement=requirement) for one in inner.operands)
    pairs: list[tuple[int, int]] = []
    if inner.operation in (ADD, SUBTRACT):
        pairs = [(steps, 0) for steps in rounding_steps(kind=left, digits=digits)]
        pairs += [(0, steps) for steps in rounding_steps(kind=right, digits=digits)]
    elif inner.operation == MULTIPLY:
        product: DecimalType = DecimalType(left.precision, left.scale + right.scale)
        pairs = [(steps, 1) for steps in rounding_steps(kind=product, digits=digits)]
    elif inner.operation == DIVIDE and isinstance(inner.result, DecimalType):
        pairs = list(
            rounded_quotient_pairs(
                dividend=left, divisor=right, inner_decimals=inner.result.scale, digits=digits
            )
        )
    else:
        raise UnsupportedColumnsError(requirement.sql)
    kind: DecimalType = decimal_of(operand=inner, requirement=requirement)
    if inner.operation != DIVIDE and kind.precision == MAX_PRECISION:
        pairs += past_38_digits(
            operator=inner.operation, left=left, right=right, scale=kind.scale, digits=digits
        )
    first_is_left: bool = next(iter(requirement.columns)) == inner.operands[0]
    texts: list[tuple[str, str]] = [
        (decimal_text(steps=one, kind=left), decimal_text(steps=other, kind=right))
        for one, other in pairs
    ]
    return [(one, other) if first_is_left else (other, one) for one, other in texts]


def _beside_a_constant(*, requirement: Requirement, inner: Step, digits: int) -> list[Row]:
    """The column's values whose answer beside the constant is nearest to each point."""
    left, right = inner.operands
    if left not in requirement.columns or isinstance(right, Step) or inner.result is None:
        raise UnsupportedColumnsError(requirement.sql)
    kind: DecimalType = decimal_of(operand=left, requirement=requirement)
    number: Fraction = Fraction(Decimal(right))
    if not isinstance(inner.result, DecimalType) or inner.operation not in (DIVIDE, MULTIPLY):
        raise UnsupportedColumnsError(requirement.sql)
    factor: Fraction = number if inner.operation == DIVIDE else 1 / number
    found: list[int] = []
    for steps in rounding_steps(kind=inner.result, digits=digits):
        exact: Fraction = Fraction(steps, 10**inner.result.scale) * factor * 10**kind.scale
        below: int = exact.numerator // exact.denominator
        found += [one for one in (below, below + 1) if abs(one) <= largest_steps(kind)]
    return [(decimal_text(steps=steps, kind=kind),) for steps in dict.fromkeys(found)]
