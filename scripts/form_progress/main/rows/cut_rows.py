"""The input rows a whole-number divide or a remainder must be answered on."""

from __future__ import annotations

from decimal import Decimal

from scripts.form_progress._helpers.operation_rows import cut_pairs
from scripts.form_progress._helpers.steps import column_of
from scripts.form_progress.constants import FLOAT_REMAINDER, MAX_PRECISION, WHOLE_DIVIDE
from scripts.form_progress.main.rows.remainder_rows import remainder_rows
from scripts.form_progress.models import Requirement, Step
from scripts.form_progress.types import Row
from scripts.form_requirements.models import DecimalType
from scripts.form_requirements.types import NumberType


def cut_rows(*, requirement: Requirement, step: Step) -> list[Row]:
    """Exact multiples of the divisor and one last digit either side, with every pair of signs."""
    if step.operation == FLOAT_REMAINDER:
        return remainder_rows(requirement=requirement, step=step)
    dividend, divisor = (column_of(operand=one, requirement=requirement) for one in step.operands)
    right: object = step.operands[1]
    if dividend is None or (divisor is None and not isinstance(right, str)):
        return []
    written: Decimal | None = None if divisor else Decimal(str(right))
    kind: NumberType = (
        requirement.columns[divisor]
        if divisor
        else DecimalType(MAX_PRECISION, max(0, -int(Decimal(str(right)).as_tuple().exponent)))
    )
    rows: list[Row] = []
    for left, other in cut_pairs(
        dividend=requirement.columns[dividend],
        divisor=kind,
        written=written,
        result=step.result if step.operation == WHOLE_DIVIDE else None,
    ):
        texts: dict[str | None, str] = {divisor: other, dividend: left}
        rows.append(tuple(texts[name] for name in requirement.columns if name in texts))
    return [row for row in dict.fromkeys(rows) if len(row) == len(requirement.columns)]
