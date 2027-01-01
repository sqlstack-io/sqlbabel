"""The input rows a rounded `100.0 * a / b` must be answered on."""

from __future__ import annotations

from decimal import Decimal
from fractions import Fraction
from itertools import product

from scripts.form_progress._helpers.operation_rows import are_held
from scripts.form_progress._helpers.steps import column_of
from scripts.form_progress.constants import DIVIDE, MULTIPLY
from scripts.form_progress.models import Requirement, Step
from scripts.form_progress.types import Operand, Row


def product_over_column(*, requirement: Requirement, divide: Step, digits: int) -> list[Row]:
    """Answers on a half, and divisors one more or less, which a long quotient moves onto it."""
    times: Operand = divide.operands[0]
    if (
        divide.operation != DIVIDE
        or not isinstance(times, Step)
        or times.operation != MULTIPLY
        or not isinstance(times.operands[0], str)
        or [
            column_of(operand=one, requirement=requirement)
            for one in (times.operands[1], divide.operands[1])
        ]
        != list(requirement.columns)
    ):
        return []
    half: Fraction = Fraction(1, 2 * 10**digits) / Fraction(Decimal(times.operands[0]))
    rows: list[Row] = []
    for zeros, odd, more, sign in product(range(20), (1, 3), (-1, 0, 1), (1, -1)):
        dividend: int = half.numerator * odd * 10**zeros * sign
        rows.append((str(dividend), str(half.denominator * 10**zeros + more)))
    return [row for row in rows if are_held(requirement=requirement, row=row)]
