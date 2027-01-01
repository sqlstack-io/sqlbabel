"""The input rows a PostgreSQL divide inside a rounding must be answered on."""

from __future__ import annotations

from fractions import Fraction
from itertools import product

from scripts.form_progress._helpers.operation_rows import are_held
from scripts.form_progress._helpers.steps import column_of, constant_of, decimal_of
from scripts.form_progress.constants import DIGITS
from scripts.form_progress.exceptions import UnsupportedColumnsError
from scripts.form_progress.models import Requirement, Step
from scripts.form_progress.types import Row
from scripts.form_requirements._helpers.decimals import decimal_text, largest_steps
from scripts.form_requirements.models import DecimalType


def rounded_twice_rows(*, requirement: Requirement, step: Step) -> list[Row]:
    """Quotients on a half and on a whole last digit, and dividends one more or less."""
    (divide,) = step.operands
    if not isinstance(divide, Step):
        raise UnsupportedColumnsError(requirement.sql)
    left, right = divide.operands
    factor: Fraction = Fraction(1)
    if isinstance(left, Step) and column_of(operand=left, requirement=requirement) is None:
        written, left = left.operands
        factor = Fraction(constant_of(written) or "0")
    if [column_of(operand=one, requirement=requirement) for one in (left, right)] != list(
        requirement.columns
    ):
        raise UnsupportedColumnsError(requirement.sql)
    dividend, divisor = (decimal_of(operand=one, requirement=requirement) for one in (left, right))
    unit: Fraction = Fraction(1, 10 ** step.settings[DIGITS])
    rows: list[Row] = []
    for zeros, part in product(range(divisor.precision), (Fraction(1, 2), Fraction(1))):
        below: int = 10**zeros
        scale: Fraction = Fraction(below, 10**divisor.scale) / factor * 10**dividend.scale
        for size in _sizes(most=largest_steps(dividend) / scale / unit, two=int(2 / unit)):
            steps: int = int((size + part) * unit * scale)
            rows += _signed(left=steps, right=below, kinds=(dividend, divisor))
    for below in (3, 7):
        rows += _signed(left=largest_steps(dividend) - 1, right=below, kinds=(dividend, divisor))
    return [row for row in rows if are_held(requirement=requirement, row=row)]


def _sizes(*, most: Fraction, two: int) -> tuple[int, ...]:
    """In last digits: none, 1, the number 2, which has fewer decimals than 1, and two long ones."""
    longest: int = 10 ** max(len(str(int(most))) - 1, 0)
    return tuple(dict.fromkeys((0, 1, two, longest, longest // 10 * 3)))


def _signed(*, left: int, right: int, kinds: tuple[DecimalType, DecimalType]) -> list[Row]:
    """The dividend, and one last digit either side of it, above zero and below."""
    dividend, divisor = kinds
    return [
        (decimal_text(steps=sign * near, kind=dividend), decimal_text(steps=right, kind=divisor))
        for near, sign in product((left - 1, left, left + 1), (1, -1))
    ]
