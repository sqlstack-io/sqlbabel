"""Operator operands: every operand of one operator form is filled with a value of one type."""

from __future__ import annotations

import pytest

from scripts.syntax_obligations_bigquery._helpers.adapt import catalogue_fills, style
from tests.unit.scripts.syntax_obligations_bigquery._test_types import OperandFillTestCase
from tests.unit.scripts.syntax_obligations_bigquery.helpers import ROOT

NUMBERS: dict[str, str] = {"x": "1", "y": "1", "z": "1"}
BOOLS: dict[str, str] = {"x": "TRUE", "y": "TRUE"}


@pytest.mark.parametrize(
    "test_case",
    (
        OperandFillTestCase(
            description="!= compares two numbers",
            form="bq.expressions.operators.op-not-equal",
            expected_fills={"x": "1", "y": "1"},
        ),
        OperandFillTestCase(
            description="<> compares two numbers",
            form="bq.expressions.operators.op-not-equal-sql",
            expected_fills={"x": "1", "y": "1"},
        ),
        OperandFillTestCase(
            description="NOT BETWEEN takes three numbers",
            form="bq.expressions.operators.op-not-between",
            expected_fills=NUMBERS,
        ),
        OperandFillTestCase(
            description="NOT IN takes a number and a list of numbers",
            form="bq.expressions.operators.op-not-in",
            expected_fills={"x": "1", "y": "1"},
        ),
        OperandFillTestCase(
            description="AND takes two booleans",
            form="bq.expressions.operators.op-and",
            expected_fills=BOOLS,
        ),
        OperandFillTestCase(
            description="NOT takes a boolean",
            form="bq.expressions.operators.op-not",
            expected_fills={"x": "TRUE"},
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_an_operator_form_when_its_operands_are_filled_then_they_share_one_type(
    test_case: OperandFillTestCase,
) -> None:
    filled: dict[str, str] = style(
        form=test_case.form, family="expressions", fills=catalogue_fills(ROOT)
    ).fills
    assert {name: filled[name] for name in test_case.expected_fills} == test_case.expected_fills
