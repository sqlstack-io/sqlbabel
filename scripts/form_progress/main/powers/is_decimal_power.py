"""The whole power of a decimal: what PostgreSQL gives, and what the others do."""

from __future__ import annotations

from fractions import Fraction

from scripts.form_progress._helpers.meaning import values_of, worked_out
from scripts.form_progress._helpers.steps import decimal_of
from scripts.form_progress.constants import EXPONENT, POSTGRES
from scripts.form_progress.models import Requirement, Step
from scripts.form_progress.types import Answer, Row
from scripts.form_requirements._helpers.quotients import postgres_power_decimals
from scripts.form_requirements.models import DecimalType


def is_decimal_power(
    *, requirement: Requirement, step: Step, row: Row, answer: Answer, warehouse: str
) -> bool:
    """Whether `answer` is what `warehouse` must give. PostgreSQL's must show each decimal kept."""
    (operand,) = step.operands
    number: Fraction | None = worked_out(
        operand=operand, values=values_of(requirement=requirement, row=row), requirement=requirement
    ).number
    if number is None:
        return answer is None
    if not isinstance(answer, str):
        return False
    exponent: int = step.settings[EXPONENT]
    power: Fraction = number**exponent
    if warehouse != POSTGRES:
        return Fraction(answer) == power
    kind: DecimalType = decimal_of(operand=operand, requirement=requirement)
    decimals: int = postgres_power_decimals(
        steps=int(number * 10**kind.scale), kind=kind, exponent=exponent
    )
    return len(answer.partition(".")[2]) == decimals and Fraction(answer) == _rounded(
        power=power, decimals=decimals
    )


def _rounded(*, power: Fraction, decimals: int) -> Fraction:
    """Halves away from zero."""
    unit: int = 10**decimals
    steps: int = int(abs(power) * unit + Fraction(1, 2))
    return Fraction(steps if power > 0 else -steps, unit)
