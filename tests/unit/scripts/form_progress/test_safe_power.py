"""When NULL may stand for a power that fails."""

from __future__ import annotations

import pytest

from scripts.form_progress._helpers.read import parse_requirements
from scripts.form_progress.models import Requirement
from scripts.form_progress.types import Answer
from tests.unit.scripts.form_progress._test_types import FloatRowTestCase
from tests.unit.scripts.form_progress.helpers import direction_of

_POWER: Requirement = parse_requirements("""
form = "Power"

[[requirement]]
warehouse = "bigquery"
features = ["power"]
sql = "SAFE.POWER(a, b)"
operation = "power"
operands = ["a", "b"]
zero_to_negative = "NULL"
zero_to_minus_infinity = "infinity"
negative_to_fraction = "NULL"
minus_infinity_to_fraction = "infinity or zero"
negative_to_nan = "NaN"
one = "1"
past = "NULL or zero"
measured_max_ulps = 1
measured_max_ulps_near_one = 1
types = [{ a = "float64", b = "float64", result = "float64" }]
""")[0]
_TOO_LARGE: Answer = {"error": "out of range"}
_BY_ZERO: Answer = {"error": "zero to a negative power"}
_BELOW_ZERO: Answer = {"error": "invalid power of a negative base"}
_LIMITS: list[str] = ["outside what floating point holds", "last digits of a power"]
_NAMED: list[str] = ["NULL for an answer too large", *_LIMITS]


@pytest.mark.parametrize(
    "test_case",
    (
        FloatRowTestCase(
            "too large", _POWER, ("10", "400"), None, _TOO_LARGE, _NAMED, "known_difference"
        ),
        FloatRowTestCase("not named", _POWER, ("10", "400"), None, _TOO_LARGE, _LIMITS, "wrong"),
        FloatRowTestCase("it fits", _POWER, ("10", "300"), None, _TOO_LARGE, _NAMED, "wrong"),
        FloatRowTestCase("infinity", _POWER, ("10", "400"), None, "inf", _NAMED, "wrong"),
        FloatRowTestCase("zero", _POWER, ("0", "-1"), None, None, _LIMITS, "known_difference"),
        FloatRowTestCase("zero too large", _POWER, ("0", "-1"), None, _TOO_LARGE, _NAMED, "wrong"),
        FloatRowTestCase("zero fails", _POWER, ("0", "-1"), None, _BY_ZERO, _NAMED, "wrong"),
        FloatRowTestCase(
            "below zero", _POWER, ("-2", "0.5"), None, None, _LIMITS, "known_difference"
        ),
        FloatRowTestCase(
            "below zero fails", _POWER, ("-2", "0.5"), None, _BELOW_ZERO, _NAMED, "wrong"
        ),
        FloatRowTestCase("a made-up NULL", _POWER, ("2", "3"), None, None, _NAMED, "wrong"),
    ),
    ids=lambda case: case.description,
)
def test_given_a_null_power_when_compared_then_only_its_own_failure_excuses_it(
    test_case: FloatRowTestCase,
) -> None:
    found: str = direction_of(test_case=test_case, column={"float": 64})
    assert found == test_case.expected_outcome
