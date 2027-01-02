"""What `floor` and `ceil` with digits give for a floating-point number on Databricks."""

from __future__ import annotations

import pytest

from scripts.form_progress._helpers.read import parse_requirements
from scripts.form_progress.main.judging.true_to_tree import is_true_to_tree
from scripts.form_progress.types import Answer, Row
from tests.unit.scripts.form_progress._test_types import FloatRowTestCase, OwnFloatTestCase
from tests.unit.scripts.form_progress.helpers import direction_of

_FILE: str = """
form = "Floor"

[[requirement]]
warehouse = "databricks"
features = ["floor"]
sql = "floor(a, 2)"
operation = "round"
operands = [{ operation = "cast a floating-point number to a decimal", operands = ["a"] }]
digits = 2
rounding = "down"
types = [{ a = "float64", inner = [30, 15], result = [18, 2] }]

[[requirement]]
warehouse = "databricks"
features = ["ceil"]
sql = "ceil(a, 0)"
operation = "round"
operands = [{ operation = "cast a floating-point number to a decimal", operands = ["a"] }]
digits = 0
rounding = "up"
types = [{ a = "float64", inner = [30, 15], result = [16, 0] }]

[[requirement]]
warehouse = "databricks"
features = ["floor"]
sql = "floor(a, 1)"
operation = "round"
operands = [{ operation = "cast a floating-point number to a decimal", operands = ["a"] }]
digits = 1
rounding = "down"
types = [{ a = "float32", inner = [14, 7], result = [9, 1] }]
"""
_FLOOR, _CEIL, _SINGLE = parse_requirements(_FILE)
_FAILED: Answer = {"error": "out of range"}
_TOO_LARGE: str = "answer too large for its type"
# The exact number is ...999.875, its shortest text ...999.9, and 15 digits of it are 1e15.
_LAST: Row = ("999999999999999.9",)
_PAST: Row = ("1000000000000000.0",)
_BELOW: Row = ("1234.5599999999997",)
_NAN: Row = ("nan",)


@pytest.mark.parametrize(
    "test_case",
    (
        OwnFloatTestCase("the shortest text", _FLOOR, _LAST, "999999999999999.90", True),
        OwnFloatTestCase("the exact number", _FLOOR, _LAST, "999999999999999.87", False),
        OwnFloatTestCase("17 digits", _FLOOR, _BELOW, "1234.55", True),
        OwnFloatTestCase("only 15 digits", _FLOOR, _BELOW, "1234.56", False),
        OwnFloatTestCase("a half of the 15th decimal", _CEIL, ("5e-16",), "1", True),
        OwnFloatTestCase("less than that half", _CEIL, ("4.999999999999999e-16",), "0", True),
        OwnFloatTestCase("a carry to 1e15", _CEIL, _LAST, "1000000000000000", True),
        OwnFloatTestCase("1e15 itself", _CEIL, _PAST, _FAILED, True),
        OwnFloatTestCase("NaN", _FLOOR, _NAN, _FAILED, True),
        OwnFloatTestCase("NULL for NaN", _FLOOR, _NAN, None, False),
        OwnFloatTestCase("NULL for infinity", _FLOOR, ("inf",), None, False),
        OwnFloatTestCase("NULL", _FLOOR, (None,), None, True),
        OwnFloatTestCase("a 32-bit number as 64 bits", _SINGLE, ("6.2",), "6.1", True),
        OwnFloatTestCase("its own shorter text", _SINGLE, ("6.2",), "6.2", False),
        OwnFloatTestCase("a 32-bit number of 1e7", _SINGLE, ("10000000.0",), _FAILED, True),
    ),
    ids=lambda case: case.description,
)
def test_given_a_number_cast_to_a_decimal_when_checked_then_its_shortest_text_is_rounded(
    test_case: OwnFloatTestCase,
) -> None:
    found: bool = is_true_to_tree(
        requirement=test_case.requirement, row=test_case.row, own=test_case.own
    )
    assert found == test_case.expected_match


@pytest.mark.parametrize(
    "test_case",
    (
        FloatRowTestCase("both fail", _FLOOR, _NAN, _FAILED, _FAILED, [_TOO_LARGE], "exact"),
        FloatRowTestCase("NULL for NaN", _FLOOR, _NAN, _FAILED, None, [_TOO_LARGE], "wrong"),
        FloatRowTestCase("0 for NaN", _FLOOR, _NAN, _FAILED, "0", [_TOO_LARGE], "wrong"),
        FloatRowTestCase(
            "NULL for 1e15", _CEIL, _PAST, _FAILED, None, [_TOO_LARGE], "wrong", target="bigquery"
        ),
        FloatRowTestCase(
            "the right number past the type",
            _CEIL,
            _PAST,
            _FAILED,
            "1000000000000000",
            [_TOO_LARGE],
            "overflow_differs",
            target="bigquery",
        ),
        FloatRowTestCase(
            "the same without its name",
            _CEIL,
            _PAST,
            _FAILED,
            "1000000000000000",
            [],
            "wrong",
            target="bigquery",
        ),
        FloatRowTestCase(
            "another number past the type",
            _CEIL,
            _PAST,
            _FAILED,
            "1000000000000001",
            [_TOO_LARGE],
            "wrong",
            target="bigquery",
        ),
        FloatRowTestCase(
            "a failure below 1e15",
            _FLOOR,
            _LAST,
            "999999999999999.90",
            _FAILED,
            [_TOO_LARGE],
            "wrong",
        ),
        FloatRowTestCase(
            "a failure of the source below 1e15",
            _FLOOR,
            _LAST,
            _FAILED,
            "999999999999999.90",
            [_TOO_LARGE],
            "wrong",
        ),
        FloatRowTestCase(
            "a failure for NULL", _FLOOR, (None,), None, _FAILED, [_TOO_LARGE], "wrong"
        ),
        FloatRowTestCase(
            "a cent less",
            _FLOOR,
            _LAST,
            "999999999999999.90",
            "999999999999999.89",
            [_TOO_LARGE],
            "wrong",
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_number_cast_to_a_decimal_when_compared_then_only_a_number_too_large_may_differ(
    test_case: FloatRowTestCase,
) -> None:
    found: str = direction_of(test_case=test_case, column={"float": 64})
    assert found == test_case.expected_outcome
