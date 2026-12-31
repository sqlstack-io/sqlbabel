"""Adds, subtracts and multiplies that are NULL past their type."""

from __future__ import annotations

from typing import Any

import pytest

from scripts.form_progress._helpers.compare import direction_outcome
from scripts.form_progress._helpers.read import parse_requirements
from scripts.form_progress._helpers.shown import stored_columns
from scripts.form_progress.main.judging.true_to_tree import is_true_to_tree
from scripts.form_progress.models import AnswerFile, Requirement, SavedAnswers, Shown
from scripts.form_requirements.types import NumberType
from tests.unit.scripts.form_progress._test_types import FloatCheckTestCase, FloatRowTestCase

_FILE: str = """
form = "Add, subtract and multiply, NULL on overflow"

[[requirement]]
warehouse = "databricks"
features = ["try_multiply"]
sql = "safe"
operation = "multiply whole numbers"
operands = ["a", "b"]
types = [{ a = "int8", b = "int8", past = "NULL", result = "int8" }]

[[requirement]]
warehouse = "databricks"
features = ["try_multiply"]
sql = "plain around safe"
operation = "add whole numbers"
operands = [{ operation = "multiply whole numbers", operands = ["a", "b"], past = "NULL" }, "a"]
types = [{ a = "int8", b = "int8", inner = "int8", result = "int8" }]

[[requirement]]
warehouse = "databricks"
features = ["try_multiply"]
sql = "decimal"
operation = "multiply"
operands = ["a", "b"]
types = [{ a = [38, 2], b = [38, 2], steps = "exact, NULL when too large", result = [38, 2] }]

[[requirement]]
warehouse = "bigquery"
features = ["SAFE_ADD"]
sql = "bignumeric"
operation = "add"
operands = ["a", "b"]
types = [{ a = [38, 0], b = [38, 0], steps = "exact, NULL when too large", result = [76, 38] }]

[[requirement]]
warehouse = "bigquery"
features = ["SAFE_MULTIPLY"]
sql = "float"
operation = "multiply floating-point numbers"
operands = ["a", "b"]
types = [{ a = "float64", b = "float64", past = "NULL or zero", result = "float64" }]

[[requirement]]
warehouse = "databricks"
features = ["try_add"]
sql = "a longer side"
operation = "add"
operands = ["a", "b"]
types = [{ a = [38, 0], b = [38, 10], steps = "exact, NULL when too large", result = [38, 6] }]

[[requirement]]
warehouse = "databricks"
features = ["try_add"]
sql = "safe around plain"
operation = "add"
operands = [{ operation = "add", operands = ["a", "b"] }, "a"]
types = [
  { a = [38, 10], b = [38, 2], inner = [38, 6], steps = "exact, NULL when too large", result = [38, 6] },
]
"""
_REQUIREMENTS: dict[str, Requirement] = {one.sql: one for one in parse_requirements(_FILE)}
_MOST: str = "9" * 36 + ".99"
_RANGE: dict[str, str] = {"error": "out of range"}
_NULL: str = "NULL for an answer too large"
_TYPE: str = "answer too large for its type"
_SIDE: Requirement = _REQUIREMENTS["a longer side"]
_AROUND: Requirement = _REQUIREMENTS["safe around plain"]
# 10^32 has a digit more than the answer's type holds before the point.
_PAST: str = "1" + "0" * 32


@pytest.mark.parametrize(
    "test_case",
    (
        FloatCheckTestCase("the smallest fits", "safe", ("-64", "2"), "-128", True),
        FloatCheckTestCase("and is not NULL", "safe", ("-64", "2"), None, False),
        FloatCheckTestCase("one past the largest", "safe", ("-128", "-1"), None, True),
        FloatCheckTestCase("which does not fail", "safe", ("-128", "-1"), _RANGE, False),
        FloatCheckTestCase("nor wrap", "safe", ("-128", "-1"), "-128", False),
        FloatCheckTestCase("the NULL carries on", "plain around safe", ("64", "2"), None, True),
        FloatCheckTestCase(
            "a plain step past its type still fails",
            "plain around safe",
            ("127", "1"),
            _RANGE,
            True,
        ),
        FloatCheckTestCase(
            "and is not NULL itself", "plain around safe", ("127", "1"), None, False
        ),
        FloatCheckTestCase(
            "the largest that rounds to fit", "decimal", (_MOST, "1.00"), _MOST, True
        ),
        FloatCheckTestCase("a digit more is NULL", "decimal", (_MOST, "10.00"), None, True),
        FloatCheckTestCase("and does not fail", "decimal", (_MOST, "10.00"), _RANGE, False),
        FloatCheckTestCase(
            "a BIGNUMERIC holds one more digit", "bignumeric", ("9" * 38, "1"), "1" + "0" * 38, True
        ),
        FloatCheckTestCase("so that is not NULL", "bignumeric", ("9" * 38, "1"), None, False),
        FloatCheckTestCase("two finite numbers", "float", ("1e308", "10.0"), None, True),
        FloatCheckTestCase("do not make infinity", "float", ("1e308", "10.0"), "Infinity", False),
        FloatCheckTestCase("nor fail", "float", ("1e308", "10.0"), _RANGE, False),
        FloatCheckTestCase("infinity stays", "float", ("Infinity", "10.0"), "Infinity", True),
        FloatCheckTestCase("and is not NULL", "float", ("Infinity", "10.0"), None, False),
        FloatCheckTestCase("too small is zero", "float", ("1e-300", "1e-300"), "0.0", True),
    ),
    ids=lambda case: case.description,
)
def test_given_a_safe_calculation_when_its_own_warehouse_answers_then_only_its_own_overflow_is_null(
    test_case: FloatCheckTestCase,
) -> None:
    found: bool = is_true_to_tree(
        requirement=_REQUIREMENTS[test_case.sql], row=test_case.row, own=test_case.own
    )
    assert found is test_case.expected_true


@pytest.mark.parametrize(
    "test_case",
    (
        FloatRowTestCase(
            "the NULL is named", _SIDE, (_PAST, "0"), None, _RANGE, [_NULL], "known_difference"
        ),
        FloatRowTestCase(
            "an ordinary overflow does not cover it",
            _SIDE,
            (_PAST, "0"),
            None,
            _RANGE,
            [_TYPE],
            "wrong",
        ),
        FloatRowTestCase(
            "a long side fails beside NULL",
            _SIDE,
            (_PAST, None),
            None,
            _RANGE,
            [_NULL, _TYPE],
            "known_difference_and_overflow_differs",
        ),
        FloatRowTestCase(
            "which has to be named", _SIDE, (_PAST, None), None, _RANGE, [_NULL], "wrong"
        ),
        FloatRowTestCase(
            "the step inside fails and the target holds both",
            _AROUND,
            ("1", _PAST),
            _RANGE,
            "1" + "0" * 31 + "2",
            [_NULL, _TYPE],
            "known_difference_and_overflow_differs",
        ),
        FloatRowTestCase(
            "but not another number",
            _AROUND,
            ("1", _PAST),
            _RANGE,
            "1" + "0" * 31 + "1",
            [_NULL, _TYPE],
            "wrong",
        ),
        FloatRowTestCase(
            "nor without the NULL named",
            _AROUND,
            ("1", _PAST),
            _RANGE,
            "1" + "0" * 31 + "2",
            [_TYPE],
            "wrong",
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_long_decimal_when_another_warehouse_differs_then_each_cause_has_to_be_named(
    test_case: FloatRowTestCase,
) -> None:
    requirement: Requirement = test_case.requirement
    written: dict[str, Any] = {
        "sql": "written",
        "columns": [{"decimal": [38, 10]}] * 2,
        "differences": test_case.differences,
    }
    stored: tuple[tuple[str, NumberType], ...] = stored_columns(
        requirement=requirement, written=written
    )
    found: str = direction_outcome(
        requirement=requirement,
        rows=(test_case.row,),
        shown=Shown(tree={}, unread=None, written={"postgres": written}),
        target="postgres",
        answers={
            "databricks": AnswerFile(
                {
                    (requirement.sql, tuple(requirement.columns.items())): SavedAnswers(
                        {test_case.row: test_case.own}, None
                    )
                }
            ),
            "postgres": AnswerFile(
                {("written", stored): SavedAnswers({test_case.row: test_case.theirs}, None)}
            ),
        },
    )
    assert found == test_case.expected_outcome
