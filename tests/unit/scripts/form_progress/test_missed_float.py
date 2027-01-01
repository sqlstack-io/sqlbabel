"""When a floating-point divide may have missed a sum too large, beside NULL or a divisor of 0."""

from __future__ import annotations

import pytest

from scripts.form_progress._helpers.read import parse_requirements
from scripts.form_progress.types import Answer
from tests.unit.scripts.form_progress._test_types import FloatRowTestCase
from tests.unit.scripts.form_progress.helpers import direction_of

_ENTRY: str = """
[[requirement]]
warehouse = "{warehouse}"
features = ["divide"]
sql = "{sql}"
operation = "divide floating-point numbers"
operands = [{operands}]
on_zero = "NULL"
past = "infinity or zero"
types = [{{ a = "int64", b = "float64", inner = "int64", as_float = {{ inner = "nearest" }}, result = "float64" }}]
"""
_SUM: str = '{ operation = "add whole numbers", operands = ["a", "a"], past = "error" }'
_MARK: str = 'hides = "beside NULL"\n'
_LEFT, _RIGHT, _PLAIN = parse_requirements(
    'form = "Divide"\n'
    + _ENTRY.format(warehouse="databricks", sql="(a + a) / b", operands=_SUM + ', "b"')
    + _MARK
    + _ENTRY.format(warehouse="databricks", sql="b / (a + a)", operands='"b", ' + _SUM)
    + _MARK
    + _ENTRY.format(warehouse="duckdb", sql="(a + a) / b", operands=_SUM + ', "b"')
)
_LARGEST: str = "9223372036854775807"
_TOO_LARGE: Answer = {"error": "out of range"}
_BOTH: list[str] = ["answer too large for its type", "number too large that went unnoticed"]


@pytest.mark.parametrize(
    "test_case",
    (
        FloatRowTestCase(
            "over 0", _LEFT, (_LARGEST, "0.0"), None, _TOO_LARGE, _BOTH, "known_difference"
        ),
        FloatRowTestCase(
            "over NULL", _LEFT, (_LARGEST, None), None, _TOO_LARGE, _BOTH, "known_difference"
        ),
        FloatRowTestCase("over 2", _LEFT, (_LARGEST, "2.0"), None, _TOO_LARGE, _BOTH, "wrong"),
        FloatRowTestCase("it fits", _LEFT, ("1", "0.0"), None, _TOO_LARGE, _BOTH, "wrong"),
        FloatRowTestCase("both miss it", _LEFT, (_LARGEST, "0.0"), None, None, _BOTH, "wrong"),
        FloatRowTestCase(
            "only the other one misses it",
            _LEFT,
            (_LARGEST, "0.0"),
            _TOO_LARGE,
            None,
            _BOTH,
            "wrong",
        ),
        FloatRowTestCase(
            "not named", _LEFT, (_LARGEST, "0.0"), None, _TOO_LARGE, _BOTH[:1], "wrong"
        ),
        FloatRowTestCase(
            "after NULL", _RIGHT, (_LARGEST, None), None, _TOO_LARGE, _BOTH, "known_difference"
        ),
        FloatRowTestCase("after 0", _RIGHT, (_LARGEST, "0.0"), None, _TOO_LARGE, _BOTH, "wrong"),
        FloatRowTestCase(
            "no mark", _PLAIN, (_LARGEST, "0.0"), None, _TOO_LARGE, _BOTH, "wrong", "snowflake"
        ),
        FloatRowTestCase(
            "no mark, over NULL",
            _PLAIN,
            (_LARGEST, None),
            None,
            _TOO_LARGE,
            _BOTH,
            "wrong",
            "snowflake",
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_null_from_a_float_divide_when_a_sum_is_too_large_then_only_a_marked_miss_counts(
    test_case: FloatRowTestCase,
) -> None:
    found: str = direction_of(test_case=test_case, column={"float": 64})
    assert found == test_case.expected_outcome
