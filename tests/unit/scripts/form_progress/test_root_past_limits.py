"""When NULL may stand for a square root whose divide is too large on the source."""

from __future__ import annotations

import pytest

from scripts.form_progress._helpers.read import parse_requirements
from scripts.form_progress.types import Answer
from tests.unit.scripts.form_progress._test_types import FloatRowTestCase
from tests.unit.scripts.form_progress.helpers import direction_of

_DIVIDE: str = (
    '{ operation = "divide floating-point numbers", operands = ["a", "b"], on_zero = "error", '
    'past = "error or zero" }'
)
_ENTRY: str = """
[[requirement]]
warehouse = "bigquery"
features = ["sqrt"]
sql = "SAFE.SQRT(a / b)"
operation = "square root"
operands = [OPERAND]
below_zero = "NULL"
types = [{ a = "float64", b = "float64", inner = "float64", result = "float64" }]
"""
_ROOT, _OF_PRODUCT = parse_requirements(
    'form = "Square root"\n'
    + _ENTRY.replace("OPERAND", _DIVIDE)
    + _ENTRY.replace(
        "OPERAND", _DIVIDE.replace("divide", "multiply").replace('on_zero = "error", ', "")
    )
)
_LARGEST: str = "1.7976931348623157e+308"
_TOO_LARGE: Answer = {"error": "out of range"}
_LIMITS: str = "outside what floating point holds"
_NAME: str = "NULL for the square root of a divide too large below zero"
_BOTH: list[str] = [_LIMITS, _NAME]


@pytest.mark.parametrize(
    "test_case",
    (
        FloatRowTestCase(
            "named",
            _ROOT,
            ("-" + _LARGEST, "0.1"),
            _TOO_LARGE,
            None,
            _BOTH,
            "known_difference",
            "snowflake",
        ),
        FloatRowTestCase(
            "only the limits",
            _ROOT,
            ("-" + _LARGEST, "0.1"),
            _TOO_LARGE,
            None,
            [_LIMITS],
            "wrong",
            "snowflake",
        ),
        FloatRowTestCase(
            "the other way",
            _ROOT,
            ("-" + _LARGEST, "0.1"),
            None,
            _TOO_LARGE,
            _BOTH,
            "wrong",
            "snowflake",
        ),
        FloatRowTestCase(
            "above zero", _ROOT, (_LARGEST, "0.1"), _TOO_LARGE, None, _BOTH, "wrong", "snowflake"
        ),
        FloatRowTestCase(
            "it fits", _ROOT, ("-4", "2"), _TOO_LARGE, None, _BOTH, "wrong", "snowflake"
        ),
        FloatRowTestCase(
            "the lowest number itself",
            _ROOT,
            ("-" + _LARGEST, "1.0"),
            _TOO_LARGE,
            None,
            _BOTH,
            "wrong",
            "snowflake",
        ),
        FloatRowTestCase(
            "infinity was given",
            _ROOT,
            ("-Infinity", "1"),
            _TOO_LARGE,
            None,
            _BOTH,
            "wrong",
            "snowflake",
        ),
        FloatRowTestCase(
            "over zero", _ROOT, ("-1", "0"), _TOO_LARGE, None, _BOTH, "wrong", "snowflake"
        ),
        FloatRowTestCase(
            "another step",
            _OF_PRODUCT,
            ("-" + _LARGEST, "0.1"),
            _TOO_LARGE,
            None,
            _BOTH,
            "wrong",
            "snowflake",
        ),
        FloatRowTestCase(
            "PostgreSQL has to fail",
            _ROOT,
            ("-" + _LARGEST, "0.1"),
            _TOO_LARGE,
            None,
            _BOTH,
            "wrong",
            "postgres",
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_null_root_when_the_source_fails_then_only_a_divide_past_the_limits_excuses_it(
    test_case: FloatRowTestCase,
) -> None:
    found: str = direction_of(test_case=test_case, column={"float": 64})
    assert found == test_case.expected_outcome
