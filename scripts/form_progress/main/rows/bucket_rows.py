"""The input rows a bucket from a list of bounds must be answered on."""

from __future__ import annotations

import math
from fractions import Fraction

from scripts.form_progress._helpers.operation_rows import are_held
from scripts.form_progress._helpers.steps import column_of
from scripts.form_progress.models import Requirement, Step
from scripts.form_progress.types import Row
from scripts.form_requirements._helpers.decimals import decimal_text
from scripts.form_requirements.models import DecimalType, FloatType
from scripts.form_requirements.types import NumberType


def bucket_rows(*, requirement: Requirement, step: Step) -> list[Row]:
    """The column's numbers at each bound, or nearest to it, and the next ones either side."""
    name: str | None = column_of(operand=step.operands[0], requirement=requirement)
    if name is None or len(requirement.columns) > 1:
        return []
    kind: NumberType = requirement.columns[name]
    rows: list[Row] = []
    for bound in step.operands[1:]:
        rows += [(text,) for text in _around(bound=str(bound), kind=kind)]
    return [row for row in rows if are_held(requirement=requirement, row=row)]


def _around(*, bound: str, kind: NumberType) -> list[str]:
    """In steps of the column's last decimal, or from one floating-point number to the next."""
    if isinstance(kind, FloatType):
        near: float = float(bound)
        return [
            repr(one)
            for one in (math.nextafter(near, -math.inf), near, math.nextafter(near, math.inf))
        ]
    scale: int = kind.scale if isinstance(kind, DecimalType) else 0
    below: int = math.floor(Fraction(bound) * 10**scale)
    found: list[int] = [below + more for more in (-1, 0, 1, 2)]
    if isinstance(kind, DecimalType):
        return [decimal_text(steps=one, kind=kind) for one in found]
    return [str(one) for one in found]
