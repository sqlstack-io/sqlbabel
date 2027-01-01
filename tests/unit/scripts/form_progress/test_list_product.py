"""The product of a list in order: empty lists, NULL, and failures a later number hides."""

from __future__ import annotations

import pytest

from scripts.form_progress._helpers.read import parse_requirements
from tests.unit.scripts.form_progress._test_types import FloatRowTestCase
from tests.unit.scripts.form_progress.helpers import direction_of

_FILE: str = """
form = "Product"

[[requirement]]
warehouse = "duckdb"
features = ["skips"]
sql = "skips"
operation = "product of a list in order"
operands = ["a"]
empty = "NULL"
past = "infinity or zero"
list_nulls = "possible"
types = [{ a = "float64 list", result = "float64" }]

[[requirement]]
warehouse = "clickhouse"
features = ["zero"]
sql = "zero"
operation = "product of a list in order"
operands = ["a"]
empty = "0"
past = "infinity or zero"
list_nulls = "never"
types = [{ a = "float64 list", result = "float64" }]
"""
_SKIPS, _ZERO = parse_requirements(_FILE)
_PAST: list[str] = ["outside what floating point holds"]
_FAILS: dict[str, str] = {"error": "out of range"}


@pytest.mark.parametrize(
    "test_case",
    (
        FloatRowTestCase("the same", _SKIPS, ("[2, NULL, 4]",), "8", "8", [], "exact"),
        FloatRowTestCase(
            "one last digit off", _SKIPS, ("[2, 4]",), "8", "8.000000000000002", _PAST, "wrong"
        ),
        FloatRowTestCase(
            "the other order",
            _SKIPS,
            ("[1.3, 1.1, 0.7, 0.1]",),
            "0.10010000000000002",
            "0.10010000000000001",
            _PAST,
            "wrong",
        ),
        FloatRowTestCase("NULLs only", _SKIPS, ("[NULL]",), None, None, [], "exact"),
        FloatRowTestCase("NULLs only as 1", _SKIPS, ("[NULL]",), None, "1", _PAST, "wrong"),
        FloatRowTestCase("an empty list as 1", _ZERO, ("[]",), "0", "1", _PAST, "wrong"),
        FloatRowTestCase("an empty list as NULL", _ZERO, ("[]",), "0", None, _PAST, "wrong"),
        FloatRowTestCase("the sign of zero", _ZERO, ("[0, -5]",), "-0", "0", _PAST, "wrong"),
        FloatRowTestCase(
            "a failure before a zero",
            _ZERO,
            ("[1e200, 1e200, 0]",),
            "nan",
            _FAILS,
            _PAST,
            "known_difference",
        ),
        FloatRowTestCase(
            "no failure without its name", _ZERO, ("[1e200, 1e200, 0]",), "nan", _FAILS, [], "wrong"
        ),
        FloatRowTestCase(
            "a hidden failure", _ZERO, ("[1e200, 1e200, 0]",), "nan", "nan", _PAST, "wrong"
        ),
        FloatRowTestCase(
            "infinity is no reason to fail", _ZERO, ("[inf, 1e200]",), "inf", _FAILS, _PAST, "wrong"
        ),
        FloatRowTestCase(
            "a zero first is no reason to fail",
            _ZERO,
            ("[0, 1e200, 1e200]",),
            "0",
            _FAILS,
            _PAST,
            "wrong",
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_two_products_when_compared_then_only_a_step_past_the_limits_may_fail(
    test_case: FloatRowTestCase,
) -> None:
    assert direction_of(test_case=test_case, column={"floats": 64}) == test_case.expected_outcome
