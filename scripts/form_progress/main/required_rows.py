"""The input rows a requirement must be answered on."""

from __future__ import annotations

from scripts.form_progress.models import Requirement
from scripts.form_progress.types import Row
from scripts.form_requirements.main.divide_cases import divide_cases
from scripts.form_requirements.main.inner_rounding_cases import inner_rounding_cases
from scripts.form_requirements.main.near_zero_values import near_zero_values
from scripts.form_requirements.models import DecimalType, DivideCase, NestedDivide


def required_rows(requirement: Requirement) -> tuple[Row, ...]:
    """One value for each column, in the columns' order. Nobody writes these down by hand."""
    if len(requirement.columns) == 1:
        (kind,) = requirement.columns.values()
        return tuple((value,) for value in near_zero_values(kind))
    left, right = requirement.operands
    kept: DecimalType | None = requirement.result
    if isinstance(left, tuple):
        (left, right), kept = left, requirement.inner
    elif isinstance(right, tuple):
        (left, right), kept = right, requirement.inner
    cases: tuple[DivideCase, ...] = divide_cases(
        dividend=requirement.columns[left],
        divisor=requirement.columns[str(right)],
        decimals=kept.scale if kept else None,
    )
    nested: NestedDivide | None = _nested(requirement)
    if nested:
        cases += inner_rounding_cases(nested)
    dividend_first: bool = next(iter(requirement.columns)) == left
    rows: list[Row] = [
        (case.dividend, case.divisor) if dividend_first else (case.divisor, case.dividend)
        for case in cases
    ]
    return tuple(dict.fromkeys(rows))


def _nested(requirement: Requirement) -> NestedDivide | None:
    """The divide inside another, unless its values decide its decimals."""
    left, right = requirement.operands
    if isinstance(left, tuple):
        inner, other = left, right
    elif isinstance(right, tuple):
        inner, other = right, left
    else:
        return None
    if requirement.inner is None or requirement.result is None:
        return None
    return NestedDivide(
        dividend=requirement.columns[inner[0]],
        divisor=requirement.columns[inner[1]],
        inner_decimals=requirement.inner.scale,
        inner_is_dividend=isinstance(left, tuple),
        other_is_dividend=other == inner[0],
        decimals=requirement.result.scale,
        rounding=requirement.rounding,
    )
