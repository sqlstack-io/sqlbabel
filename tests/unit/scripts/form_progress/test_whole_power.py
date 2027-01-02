"""2 or 10 to the power of a whole number, which is 0 below zero and stops at the largest number."""

from __future__ import annotations

import pytest

from scripts.form_progress._helpers.read import parse_requirements
from scripts.form_progress.main.judging.true_to_tree import is_true_to_tree
from scripts.form_progress.models import Requirement
from tests.unit.scripts.form_progress._test_types import FloatCheckTestCase, FloatRowTestCase
from tests.unit.scripts.form_progress.helpers import direction_of

_FILE: str = """
form = "Power"

[[requirement]]
warehouse = "clickhouse"
features = ["intExp2"]
sql = "intExp2(a)"
operation = "whole power that stops at the largest number"
operands = ["a"]
base = 2
types = [{ a = "int64", result = "uint64" }]

[[requirement]]
warehouse = "clickhouse"
features = ["intExp10"]
sql = "intExp10(a)"
operation = "whole power that stops at the largest number"
operands = ["a"]
base = 10
types = [{ a = "int64", result = "uint64" }]
"""
_REQUIREMENTS: dict[str, Requirement] = {one.sql: one for one in parse_requirements(_FILE)}
_TEN: Requirement = _REQUIREMENTS["intExp10(a)"]
_PAST: dict[str, str] = {"error": "out of range"}
_LARGEST: str = "18446744073709551615"
_SMALLEST_BIGINT: str = "-9223372036854775808"


@pytest.mark.parametrize(
    "test_case",
    (
        FloatCheckTestCase("zero", "intExp10(a)", ("0",), "1", True),
        FloatCheckTestCase("below zero", "intExp2(a)", ("-1",), "0", True),
        FloatCheckTestCase("the smallest", "intExp2(a)", (_SMALLEST_BIGINT,), "0", True),
        FloatCheckTestCase("no power there", "intExp2(a)", ("-1",), "1", False),
        FloatCheckTestCase("last of 2", "intExp2(a)", ("63",), "9223372036854775808", True),
        FloatCheckTestCase("one less", "intExp2(a)", ("63",), "9223372036854775807", False),
        FloatCheckTestCase("as a float", "intExp2(a)", ("58",), "288230376151711740", False),
        FloatCheckTestCase("first past 2", "intExp2(a)", ("64",), _LARGEST, True),
        FloatCheckTestCase("the power", "intExp2(a)", ("64",), "18446744073709551616", False),
        FloatCheckTestCase("last of 10", "intExp10(a)", ("19",), "10000000000000000000", True),
        FloatCheckTestCase("stops early", "intExp10(a)", ("19",), _LARGEST, False),
        FloatCheckTestCase("first past 10", "intExp10(a)", ("20",), _LARGEST, True),
        FloatCheckTestCase("NULL stays", "intExp2(a)", (None,), None, True),
        FloatCheckTestCase("NULL is not zero", "intExp2(a)", (None,), "0", False),
    ),
    ids=lambda case: case.description,
)
def test_given_a_whole_power_when_its_own_warehouse_answers_then_only_the_exact_or_largest_is_right(
    test_case: FloatCheckTestCase,
) -> None:
    found: bool = is_true_to_tree(
        requirement=_REQUIREMENTS[test_case.sql], row=test_case.row, own=test_case.own
    )
    assert found is test_case.expected_true


@pytest.mark.parametrize(
    "test_case",
    (
        FloatRowTestCase("stops too", _TEN, ("20",), _LARGEST, _LARGEST, [], "exact"),
        FloatRowTestCase("fails", _TEN, ("20",), _LARGEST, _PAST, [], "wrong"),
        FloatRowTestCase("goes on", _TEN, ("20",), _LARGEST, "100000000000000000000", [], "wrong"),
    ),
    ids=lambda case: case.description,
)
def test_given_a_power_past_the_type_when_a_target_answers_then_it_must_stop_at_the_largest_too(
    test_case: FloatRowTestCase,
) -> None:
    outcome: str = direction_of(test_case=test_case, column={"whole": [64, True]})
    assert outcome == test_case.expected_outcome
