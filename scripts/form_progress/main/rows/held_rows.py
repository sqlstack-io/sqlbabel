"""The input rows of a sum beside a divisor that becomes NULL, at both ends of its type."""

from __future__ import annotations

from fractions import Fraction
from itertools import product

from scripts.form_progress._helpers.operation_rows import are_held
from scripts.form_progress._helpers.steps import answers_on_zero, column_of, steps_of
from scripts.form_progress.constants import HELD_128_LIMIT, MAX_PRECISION
from scripts.form_progress.models import Requirement, Step
from scripts.form_progress.types import Row
from scripts.form_requirements._helpers.decimals import decimal_text
from scripts.form_requirements.models import DecimalType


def held_rows(*, requirement: Requirement, step: Step) -> list[Row]:
    """Both sides of 38 digits and of 128 bits, beside 0, NULL and 1."""
    names: list[str | None] = [
        column_of(operand=side, requirement=requirement) for side in step.operands
    ]
    if not isinstance(step.result, DecimalType) or not any(
        answers_on_zero(one) for one in steps_of(requirement.asks)
    ):
        return []
    times: int = max(names.count(name) for name in names)
    rows: list[Row] = []
    for name in dict.fromkeys(names):
        kind: object = requirement.columns.get(name or "")
        if name is None or not isinstance(kind, DecimalType):
            continue
        steps: Fraction = times * Fraction(10) ** (step.result.scale - kind.scale)
        values: list[str] = [
            decimal_text(steps=sign * (end // steps + more), kind=kind)
            for end, more, sign in product((10**MAX_PRECISION, HELD_128_LIMIT), (-1, 0, 1), (1, -1))
        ]
        is_first: bool = name == next(iter(requirement.columns))
        beside: tuple[str | None, ...] = ("0", None, "1")
        if len(requirement.columns) == 1:
            rows += product(values)
        else:
            rows += product(values, beside) if is_first else product(beside, values)
    return [row for row in dict.fromkeys(rows) if are_held(requirement=requirement, row=row)]
