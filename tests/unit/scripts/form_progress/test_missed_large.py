"""When a source may have missed a number too large beside a divisor that becomes NULL."""

from __future__ import annotations

import pytest

from scripts.form_progress._helpers.read import parse_requirements
from scripts.form_progress.main.judging.missed_failure import missed_failure
from scripts.form_progress.main.judging.true_to_tree import is_true_to_tree
from scripts.form_progress.types import Answer
from tests.unit.scripts.form_progress._test_types import FloatRowTestCase, MissedFailureTestCase
from tests.unit.scripts.form_progress.helpers import direction_of

_TYPES: str = 'types = [{ a = "int64", b = "int64", inner = "int64", result = "int64" }]\n'
_ENTRY: str = """
[[requirement]]
warehouse = "bigquery"
features = ["mod"]
sql = "MOD(a + 1, NULLIF(b, 0))"
operation = "remainder"
operands = [{ operation = "add whole numbers", operands = ["a", "1"] }, "b"]
sign = "the dividend's"
on_zero = "NULL"
constant_type = "int64"
"""
_OUTSIDE: str = """
[[requirement]]
warehouse = "bigquery"
features = ["mod"]
sql = "MOD(a, NULLIF(b, 0)) + (a + 1)"
operation = "add whole numbers"
constant_type = "int64"
operands = [{ operation = "remainder", operands = ["a", "b"], sign = "the dividend's", on_zero = "NULL", hides = "beside NULL" }, { operation = "add whole numbers", operands = ["a", "1"] }]
"""
_DIVIDE_ENTRY: str = """
[[requirement]]
warehouse = "bigquery"
features = ["div"]
sql = "DIV(a - 1, NULLIF(b, 0))"
operation = "whole-number divide"
operands = [{ operation = "subtract whole numbers", operands = ["a", "1"] }, "b"]
on_zero = "NULL"
constant_type = "int64"
"""
_SUM_ENTRY: str = """
[[requirement]]
warehouse = "duckdb"
features = ["add"]
sql = "(a - 1) + b"
operation = "add whole numbers"
operands = [{ operation = "subtract whole numbers", operands = ["a", "1"] }, "b"]
constant_type = "int64"
"""
_MARKED, _PLAIN, _ELSEWHERE, _DIVIDE, _SUM = parse_requirements(
    'form = "Remainder"\n'
    + _ENTRY
    + 'hides = "beside NULL"\n'
    + _TYPES
    + _ENTRY
    + _TYPES
    + _OUTSIDE
    + _TYPES
    + _DIVIDE_ENTRY
    + _TYPES
    + _SUM_ENTRY
    + _TYPES
)
_LARGEST: str = "9223372036854775807"
_LOWEST: str = "-9223372036854775808"
_JUST_FITS: str = "9223372036854775806"
_TOO_LARGE: Answer = {"error": "out of range"}
_BY_ZERO: Answer = {"error": "division by zero"}
_MISSED: str = "number too large that went unnoticed"
_GENERIC: str = "answer too large for its type"


@pytest.mark.parametrize(
    "test_case",
    (
        MissedFailureTestCase("over 0", _MARKED, (_LARGEST, "0"), None, _TOO_LARGE, _MISSED),
        MissedFailureTestCase("over NULL", _MARKED, (_LARGEST, None), None, _TOO_LARGE, _MISSED),
        MissedFailureTestCase("over 5", _MARKED, (_LARGEST, "5"), None, _TOO_LARGE, None),
        MissedFailureTestCase("it just fits", _MARKED, (_JUST_FITS, "0"), None, _TOO_LARGE, None),
        MissedFailureTestCase("given as 0", _MARKED, (_LARGEST, "0"), "0", _TOO_LARGE, None),
        MissedFailureTestCase("another failure", _MARKED, (_LARGEST, "0"), None, _BY_ZERO, None),
        MissedFailureTestCase("the other way", _MARKED, (_LARGEST, "0"), _TOO_LARGE, None, None),
        MissedFailureTestCase("no mark", _PLAIN, (_LARGEST, "0"), None, _TOO_LARGE, None),
        MissedFailureTestCase("elsewhere", _ELSEWHERE, (_LARGEST, "0"), None, _TOO_LARGE, None),
    ),
    ids=lambda case: case.description,
)
def test_given_a_null_beside_a_failure_when_named_then_only_a_marked_dividend_was_missed(
    test_case: MissedFailureTestCase,
) -> None:
    found: str | None = missed_failure(
        requirement=test_case.requirement,
        row=test_case.row,
        pair=(test_case.own, test_case.theirs),
    )
    assert found == test_case.expected_difference


@pytest.mark.parametrize(
    "test_case",
    (
        FloatRowTestCase(
            "named", _MARKED, (_LARGEST, "0"), None, _TOO_LARGE, [_MISSED], "known_difference"
        ),
        FloatRowTestCase(
            "only the general name", _MARKED, (_LARGEST, "0"), None, _TOO_LARGE, [_GENERIC], "wrong"
        ),
        FloatRowTestCase(
            "the general name beside NULL",
            _MARKED,
            (_LARGEST, None),
            None,
            _TOO_LARGE,
            [_GENERIC],
            "wrong",
        ),
        FloatRowTestCase(
            "the target missed it",
            _MARKED,
            (_LARGEST, "0"),
            _TOO_LARGE,
            None,
            [_MISSED, _GENERIC],
            "wrong",
        ),
        FloatRowTestCase(
            "the target missed it beside NULL",
            _MARKED,
            (_LARGEST, None),
            _TOO_LARGE,
            None,
            [_MISSED],
            "wrong",
        ),
        FloatRowTestCase(
            "the target missed it beside NULL, with both names",
            _MARKED,
            (_LARGEST, None),
            _TOO_LARGE,
            None,
            [_MISSED, _GENERIC],
            "wrong",
        ),
        FloatRowTestCase(
            "the target missed a dividend over NULL",
            _DIVIDE,
            (_LOWEST, None),
            _TOO_LARGE,
            None,
            [_GENERIC],
            "wrong",
        ),
        FloatRowTestCase(
            "the target holds more but its SQL checks",
            _DIVIDE,
            (_LOWEST, "0"),
            _TOO_LARGE,
            None,
            [_GENERIC],
            "wrong",
            "snowflake",
        ),
        FloatRowTestCase(
            "a source without a mark missed it",
            _DIVIDE,
            (_LOWEST, None),
            None,
            _TOO_LARGE,
            [_GENERIC],
            "wrong",
        ),
        FloatRowTestCase(
            "a sum beside NULL has no check",
            _SUM,
            (_LOWEST, None),
            _TOO_LARGE,
            None,
            [_GENERIC],
            "overflow_differs",
        ),
        FloatRowTestCase(
            "no mark", _PLAIN, (_LARGEST, "0"), None, _TOO_LARGE, [_MISSED, _GENERIC], "wrong"
        ),
        FloatRowTestCase(
            "it just fits", _MARKED, (_JUST_FITS, "0"), None, _TOO_LARGE, [_MISSED], "wrong"
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_missed_number_when_directions_are_judged_then_only_its_own_name_excuses_it(
    test_case: FloatRowTestCase,
) -> None:
    found: str = direction_of(test_case=test_case, column={"whole": [64, True]})
    assert found == test_case.expected_outcome


@pytest.mark.parametrize(
    "test_case",
    (
        MissedFailureTestCase("over 0", _MARKED, (_LARGEST, "0"), None, None, _MISSED),
        MissedFailureTestCase("over 5", _MARKED, (_LARGEST, "5"), None, None, None),
        MissedFailureTestCase("given as 0", _MARKED, (_LARGEST, "0"), "0", None, None),
        MissedFailureTestCase("no mark", _PLAIN, (_LARGEST, "0"), None, None, None),
        MissedFailureTestCase("no mark, over NULL", _DIVIDE, (_LOWEST, None), None, None, None),
    ),
    ids=lambda case: case.description,
)
def test_given_a_sources_own_answer_when_checked_then_only_a_marked_null_may_miss_the_failure(
    test_case: MissedFailureTestCase,
) -> None:
    found: bool = is_true_to_tree(
        requirement=test_case.requirement, row=test_case.row, own=test_case.own
    )
    assert found is (test_case.expected_difference is not None)
