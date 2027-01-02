"""What Databricks's `floor` with digits gives for one floating-point calculation inside it."""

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
sql = "floor(a * b, 2)"
operation = "round"
operands = [{ operation = "cast a floating-point number to a decimal", operands = [{ operation = "multiply floating-point numbers", operands = ["a", "b"], past = "infinity or zero" }] }]
digits = 2
rounding = "down"
types = [
  { a = "float64", b = "float64", inner = [30, 15], innermost = "float64", result = [18, 2] },
  { a = "float32", b = "float32", inner = [14, 7], innermost = "float32", result = [10, 2] },
]

[[requirement]]
warehouse = "databricks"
features = ["floor"]
sql = "floor(a / b, 2)"
operation = "round"
operands = [{ operation = "cast a floating-point number to a decimal", operands = [{ operation = "divide floating-point numbers", operands = ["a", "b"], on_zero = "error", past = "infinity or zero" }] }]
digits = 2
rounding = "down"
types = [{ a = "float64", b = "float64", inner = [30, 15], innermost = "float64", result = [18, 2] }]

[[requirement]]
warehouse = "databricks"
features = ["floor"]
sql = "floor(a / 3, 2)"
operation = "round"
operands = [{ operation = "cast a floating-point number to a decimal", operands = [{ operation = "divide floating-point numbers", operands = ["a", "3"], on_zero = "error", past = "infinity or zero" }] }]
digits = 2
rounding = "down"
constant_type = "int32"
types = [{ a = "float32", inner = [30, 15], innermost = "float64", innermost_as_float = { a = "nearest", "3" = "nearest" }, result = [18, 2] }]
"""
_PRODUCT, _SINGLE, _QUOTIENT, _THIRD = parse_requirements(_FILE)
_FAILED: Answer = {"error": "out of range"}
_OVER_ZERO: Answer = {"error": "division by zero"}
_TOO_LARGE: str = "answer too large for its type"
_LIMITS: str = "outside what floating point holds"
_NAMES: list[str] = [_TOO_LARGE, _LIMITS]
_LOST: Row = ("1e-200", "1e-200")
_KEPT: Row = ("1e-160", "1e-160")


@pytest.mark.parametrize(
    "test_case",
    (
        # 4.35 * 100 is 434.99999999999994 in 64 bits.
        OwnFloatTestCase("the rounded product", _PRODUCT, ("4.35", "100.0"), "434.99", True),
        OwnFloatTestCase("the exact product", _PRODUCT, ("4.35", "100.0"), "435.00", False),
        # The quotient of 6.2 in a 32-bit column is 2.0666666030883789.
        OwnFloatTestCase("a quotient in 64 bits", _THIRD, ("6.2",), "2.06", True),
        OwnFloatTestCase("an overflowed product", _PRODUCT, ("1e200", "1e200"), _FAILED, True),
        OwnFloatTestCase("NULL for it", _PRODUCT, ("1e200", "1e200"), None, False),
        OwnFloatTestCase("a 32-bit overflow", _SINGLE, ("1e30", "1e30"), _FAILED, True),
        OwnFloatTestCase("a zero divisor", _QUOTIENT, ("1", "0"), _OVER_ZERO, True),
        OwnFloatTestCase("a negative zero divisor", _QUOTIENT, ("1", "-0.0"), _OVER_ZERO, True),
        OwnFloatTestCase("zero over zero", _QUOTIENT, ("0", "0"), _OVER_ZERO, True),
        OwnFloatTestCase("NULL for a zero divisor", _QUOTIENT, ("1", "0"), None, False),
        OwnFloatTestCase("another error for it", _QUOTIENT, ("1", "0"), _FAILED, False),
        OwnFloatTestCase("NULL over zero", _QUOTIENT, (None, "0"), None, True),
        OwnFloatTestCase("an error for NULL over zero", _QUOTIENT, (None, "0"), _OVER_ZERO, False),
    ),
    ids=lambda case: case.description,
)
def test_given_a_calculation_in_a_cast_when_checked_then_it_is_worked_out_in_its_own_width(
    test_case: OwnFloatTestCase,
) -> None:
    found: bool = is_true_to_tree(
        requirement=test_case.requirement, row=test_case.row, own=test_case.own
    )
    assert found == test_case.expected_match


@pytest.mark.parametrize(
    "test_case",
    (
        FloatRowTestCase(
            "lost to underflow", _PRODUCT, _LOST, "0.00", _FAILED, _NAMES, "known_difference"
        ),
        FloatRowTestCase(
            "without its name", _PRODUCT, _LOST, "0.00", _FAILED, [_TOO_LARGE], "wrong"
        ),
        FloatRowTestCase(
            "on another warehouse",
            _PRODUCT,
            _LOST,
            "0.00",
            _FAILED,
            _NAMES,
            "wrong",
            target="duckdb",
        ),
        FloatRowTestCase("a small number kept", _PRODUCT, _KEPT, "0.00", _FAILED, _NAMES, "wrong"),
        FloatRowTestCase(
            "an exact zero", _PRODUCT, ("0", "1e-200"), "0.00", _FAILED, _NAMES, "wrong"
        ),
        FloatRowTestCase("a wrong number lost", _PRODUCT, _LOST, "0.01", _FAILED, _NAMES, "wrong"),
        FloatRowTestCase("NULL where it is lost", _PRODUCT, _LOST, "0.00", None, _NAMES, "wrong"),
        FloatRowTestCase(
            "lost at 32 bits",
            _SINGLE,
            ("1e-30", "1e-30"),
            "0.00",
            _FAILED,
            _NAMES,
            "known_difference",
        ),
        FloatRowTestCase(
            "kept at 64 bits", _PRODUCT, ("1e-30", "1e-30"), "0.00", _FAILED, _NAMES, "wrong"
        ),
        FloatRowTestCase(
            "NULL for a zero divisor", _QUOTIENT, ("1", "0"), _OVER_ZERO, None, _NAMES, "wrong"
        ),
        FloatRowTestCase(
            "a number for a zero divisor", _QUOTIENT, ("1", "0"), _OVER_ZERO, "0", _NAMES, "wrong"
        ),
        FloatRowTestCase(
            "a failure for NULL over zero",
            _QUOTIENT,
            (None, "0"),
            None,
            _OVER_ZERO,
            _NAMES,
            "wrong",
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_calculation_in_a_cast_when_compared_then_only_underflow_is_excused(
    test_case: FloatRowTestCase,
) -> None:
    found: str = direction_of(test_case=test_case, column={"float": 64})
    assert found == test_case.expected_outcome
