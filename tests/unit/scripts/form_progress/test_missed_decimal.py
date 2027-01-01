"""Which side of a decimal divide a source may miss as too large, when the divisor becomes NULL."""

from __future__ import annotations

import pytest

from scripts.form_progress._helpers.read import parse_requirements
from scripts.form_progress.main.judging.missed_failure import missed_failure
from scripts.form_progress.main.judging.true_to_tree import is_true_to_tree
from scripts.form_progress.main.rows.required_rows import required_rows
from scripts.form_progress.types import Answer
from tests.unit.scripts.form_progress._test_types import (
    FloatRowTestCase,
    MissedFailureTestCase,
    QuotientRowTestCase,
)
from tests.unit.scripts.form_progress.helpers import direction_of

_ENTRY: str = """
[[requirement]]
warehouse = "{warehouse}"
features = ["divide"]
sql = "{sql}"
operation = "{operation}"
operands = [{operands}]
on_zero = "NULL"
types = [{{ a = [38, 0], b = [38, 0], inner = [38, 0], result = [38, 0] }}]
"""
_REMAINDER: str = _ENTRY + 'sign = "the dividend\'s"\nhides = "beside NULL"\n'
_DIVIDE: str = _ENTRY + 'rounding = "half away from zero"\nhides = "beside NULL"\n'
_SNOWFLAKE: str = _ENTRY + 'rounding = "half away from zero"\nhides = "beside zero or NULL"\n'
_LEFT: str = '{ operation = "add", operands = ["a", "a"] }, "b"'
_RIGHT: str = '"a", { operation = "add", operands = ["b", "b"] }'
_HELD: str = '{ operation = "add", operands = ["a", "a"], steps = "exact, held in 128 bits" }, "b"'
_REST_LEFT, _REST_RIGHT, _DIVIDE_LEFT, _DIVIDE_RIGHT, _DATABRICKS_RIGHT, _HELD_LEFT = (
    parse_requirements(
        'form = "Remainder"\n'
        + _REMAINDER.format(
            warehouse="databricks", sql="(a + a) % b", operation="remainder", operands=_LEFT
        )
        + _REMAINDER.format(
            warehouse="databricks", sql="a % (b + b)", operation="remainder", operands=_RIGHT
        )
        + _DIVIDE.format(
            warehouse="databricks", sql="(a + a) / b", operation="exact divide", operands=_LEFT
        )
        + _DIVIDE.format(
            warehouse="bigquery", sql="a / (b + b)", operation="exact divide", operands=_RIGHT
        )
        + _DIVIDE.format(
            warehouse="databricks", sql="a / (b + b)", operation="exact divide", operands=_RIGHT
        )
        + _SNOWFLAKE.format(
            warehouse="snowflake", sql="(a + a) / b", operation="exact divide", operands=_HELD
        )
    )
)
(_FEWER_DECIMALS,) = parse_requirements(
    'form = "Remainder"\n'
    + _REMAINDER.format(
        warehouse="databricks",
        sql="(a + b) % b",
        operation="remainder",
        operands='{ operation = "add", operands = ["a", "b"] }, "b"',
    ).replace(
        "b = [38, 0], inner = [38, 0], result = [38, 0]",
        "b = [38, 10], inner = [38, 6], result = [38, 10]",
    )
)
_JUST_FITS: str = "4" + "9" * 37
_TOO_LARGE_TWICE: str = "5" + "0" * 37
_LAST_HELD: str = str(2**126 - 1)
_PAST_128: str = str(2**126)
_TOO_LARGE: Answer = {"error": "out of range"}
_MISSED: str = "number too large that went unnoticed"
_GENERIC: str = "answer too large for its type"


@pytest.mark.parametrize(
    "test_case",
    (
        MissedFailureTestCase(
            "remainder over 0", _REST_LEFT, (_TOO_LARGE_TWICE, "0"), None, _TOO_LARGE, _MISSED
        ),
        MissedFailureTestCase(
            "remainder over NULL", _REST_LEFT, (_TOO_LARGE_TWICE, None), None, _TOO_LARGE, _MISSED
        ),
        MissedFailureTestCase(
            "remainder over 1", _REST_LEFT, (_TOO_LARGE_TWICE, "1"), None, _TOO_LARGE, None
        ),
        MissedFailureTestCase(
            "the sum just fits", _REST_LEFT, (_JUST_FITS, "0"), None, _TOO_LARGE, None
        ),
        MissedFailureTestCase(
            "divide over 0", _DIVIDE_LEFT, (_TOO_LARGE_TWICE, "0"), None, _TOO_LARGE, _MISSED
        ),
        MissedFailureTestCase(
            "divisor after NULL", _DIVIDE_RIGHT, (None, _TOO_LARGE_TWICE), None, _TOO_LARGE, _MISSED
        ),
        MissedFailureTestCase(
            "divisor after 0", _DIVIDE_RIGHT, ("0", _TOO_LARGE_TWICE), None, _TOO_LARGE, None
        ),
        MissedFailureTestCase(
            "divisor of a remainder", _REST_RIGHT, (None, _TOO_LARGE_TWICE), None, _TOO_LARGE, None
        ),
        MissedFailureTestCase(
            "divisor on Databricks",
            _DATABRICKS_RIGHT,
            (None, _TOO_LARGE_TWICE),
            None,
            _TOO_LARGE,
            _MISSED,
        ),
        MissedFailureTestCase(
            "divisor after 0 on Databricks",
            _DATABRICKS_RIGHT,
            ("0", _TOO_LARGE_TWICE),
            None,
            _TOO_LARGE,
            None,
        ),
        MissedFailureTestCase(
            "past 128 bits", _HELD_LEFT, (_PAST_128, "0"), None, _TOO_LARGE, _MISSED
        ),
        MissedFailureTestCase(
            "the last one 128 bits hold", _HELD_LEFT, (_LAST_HELD, "0"), None, _TOO_LARGE, None
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_null_beside_a_failure_when_named_then_only_a_side_its_warehouse_misses_counts(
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
        MissedFailureTestCase("fails over 1", _HELD_LEFT, (_PAST_128, "1"), _TOO_LARGE, None, "ok"),
        MissedFailureTestCase("NULL over 1", _HELD_LEFT, (_PAST_128, "1"), None, None, None),
        MissedFailureTestCase("held, over 0", _HELD_LEFT, (_LAST_HELD, "0"), None, None, "ok"),
        MissedFailureTestCase("NULL over 0", _REST_LEFT, (_TOO_LARGE_TWICE, "0"), None, None, "ok"),
        MissedFailureTestCase(
            "NULL after 0", _DIVIDE_RIGHT, ("0", _TOO_LARGE_TWICE), None, None, None
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_sources_own_answer_when_checked_then_null_stands_only_for_a_failure_it_misses(
    test_case: MissedFailureTestCase,
) -> None:
    found: bool = is_true_to_tree(
        requirement=test_case.requirement, row=test_case.row, own=test_case.own
    )
    assert found is (test_case.expected_difference is not None)


@pytest.mark.parametrize(
    "test_case",
    (
        FloatRowTestCase(
            "named",
            _REST_LEFT,
            (_TOO_LARGE_TWICE, "0"),
            None,
            _TOO_LARGE,
            [_MISSED],
            "known_difference",
        ),
        FloatRowTestCase(
            "only the general name",
            _REST_LEFT,
            (_TOO_LARGE_TWICE, "0"),
            None,
            _TOO_LARGE,
            [_GENERIC],
            "wrong",
        ),
        FloatRowTestCase(
            "the target missed it",
            _REST_LEFT,
            (_TOO_LARGE_TWICE, "0"),
            _TOO_LARGE,
            None,
            [_MISSED, _GENERIC],
            "wrong",
        ),
        FloatRowTestCase(
            "both missed it",
            _REST_LEFT,
            (_TOO_LARGE_TWICE, "0"),
            None,
            None,
            [_MISSED, _GENERIC],
            "wrong",
        ),
        FloatRowTestCase(
            "both NULL beside a sum that fits",
            _REST_LEFT,
            (_JUST_FITS, "0"),
            None,
            None,
            [_MISSED, _GENERIC],
            "known_difference",
        ),
        FloatRowTestCase(
            "a failure for a number 128 bits hold",
            _HELD_LEFT,
            (_LAST_HELD, "0"),
            None,
            _TOO_LARGE,
            [_MISSED, _GENERIC],
            "wrong",
            "bigquery",
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_missed_decimal_when_directions_are_judged_then_only_its_own_name_excuses_it(
    test_case: FloatRowTestCase,
) -> None:
    found: str = direction_of(test_case=test_case, column={"decimal": [38, 0]})
    assert found == test_case.expected_outcome


@pytest.mark.parametrize(
    "test_case",
    (
        QuotientRowTestCase("the last that fits", ("9" * 32, "0")),
        QuotientRowTestCase("one past it", ("1" + "0" * 32, "0")),
    ),
    ids=lambda case: case.description,
)
def test_given_a_sum_with_fewer_decimals_than_a_side_when_rows_are_asked_for_then_both_ends_are(
    test_case: QuotientRowTestCase,
) -> None:
    assert test_case.expected_row in required_rows(_FEWER_DECIMALS)
