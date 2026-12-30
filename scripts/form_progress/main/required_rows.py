"""The input rows a requirement must be answered on."""

from __future__ import annotations

from scripts.form_progress.models import Requirement
from scripts.form_progress.types import Row
from scripts.form_requirements.main.divide_cases import divide_cases
from scripts.form_requirements.main.near_zero_values import near_zero_values
from scripts.form_requirements.models import DivideCase


def required_rows(requirement: Requirement) -> tuple[Row, ...]:
    """One value for each column, in the columns' order. Nobody writes these down by hand."""
    left, right = requirement.operands
    if len(requirement.columns) == 1:
        (kind,) = requirement.columns.values()
        return tuple((value,) for value in near_zero_values(kind))
    cases: tuple[DivideCase, ...] = divide_cases(
        dividend=requirement.columns[left],
        divisor=requirement.columns[right],
        decimals=requirement.result.scale if requirement.result else None,
    )
    dividend_first: bool = next(iter(requirement.columns)) == left
    rows: list[Row] = [
        (case.dividend, case.divisor) if dividend_first else (case.divisor, case.dividend)
        for case in cases
    ]
    return tuple(dict.fromkeys(rows))
