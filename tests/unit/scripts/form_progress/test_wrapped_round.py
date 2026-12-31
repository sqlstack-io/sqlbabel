"""What a rounding past 38 digits gives on each warehouse, as they really answered, and what may differ from it."""

from __future__ import annotations

import pytest

from scripts.form_progress.main.judging.true_to_tree import is_true_to_tree
from scripts.form_progress.main.rows.required_rows import required_rows
from scripts.form_progress.models import Progress, Requirement
from scripts.form_progress.types import Answer, Row
from tests.unit.scripts.form_progress._test_types import (
    AnswersTestCase,
    FailedRoundingTestCase,
    WrappedRoundTestCase,
)
from tests.unit.scripts.form_progress.helpers import TREE, progress, rounded_sum

_CLICKHOUSE: str = "wraps"
_SNOWFLAKE: str = "wraps before digits are cut"
_AWAY: str = "half away from zero"
_EVEN: str = "half to even"
_NAMED: list[str] = ["rounding past 38 digits that wrapped round"]
_OUT_OF_RANGE: Answer = {"error": "out of range"}
# The largest number 128 bits hold is 170141183460469231731687303715884105727.
_ENDS_727: Row = (
    "85070591730234615865843651857942052864",
    "85070591730234615865843651857942052863",
)
_ENDS_725: Row = (
    "85070591730234615865843651857942052863",
    "85070591730234615865843651857942052862",
)
_ENDS_705: Row = (
    "85070591730234615865843651857942052853",
    "85070591730234615865843651857942052852",
)
_BELOW_727: Row = (
    "-85070591730234615865843651857942052864",
    "-85070591730234615865843651857942052863",
)
_SUM: Row = ("70141183460469231731687303715884105728", "99999999999999999999999999999999999999")
_SUM_OF_CENTS: Row = (
    "701411834604692317316873037158841057.28",
    "999999999999999999999999999999999999.99",
)
_PRODUCT: Row = ("99999999999999999999999999999999999999", "99999999999999999999999999999999999999")
_RIGHT_727: str = "170141183460469231731687303715884105730"
_WRONG_ON_CLICKHOUSE: str = "-170141183460469231731687303715884105726"
_WRONG_ON_SNOWFLAKE: str = "-170141183460469231731687303715884105720"


@pytest.mark.parametrize(
    "test_case",
    (
        WrappedRoundTestCase("ClickHouse", _CLICKHOUSE, _AWAY, _ENDS_727, _WRONG_ON_CLICKHOUSE),
        WrappedRoundTestCase("Snowflake", _SNOWFLAKE, _AWAY, _ENDS_727, _WRONG_ON_SNOWFLAKE),
        WrappedRoundTestCase(
            "ClickHouse below zero", _CLICKHOUSE, _AWAY, _BELOW_727, _WRONG_ON_CLICKHOUSE[1:]
        ),
        WrappedRoundTestCase(
            "Snowflake below zero", _SNOWFLAKE, _AWAY, _BELOW_727, _WRONG_ON_SNOWFLAKE[1:]
        ),
        WrappedRoundTestCase(
            "a tie that goes to even fits",
            _CLICKHOUSE,
            _EVEN,
            _ENDS_725,
            "170141183460469231731687303715884105720",
        ),
        WrappedRoundTestCase(
            "a tie that goes to even below it",
            _CLICKHOUSE,
            _EVEN,
            _ENDS_705,
            "170141183460469231731687303715884105700",
        ),
        WrappedRoundTestCase(
            "the same tie going away", _CLICKHOUSE, _AWAY, _ENDS_725, _WRONG_ON_CLICKHOUSE
        ),
        WrappedRoundTestCase(
            "Snowflake's floor wraps its answer",
            _SNOWFLAKE,
            "down",
            _BELOW_727,
            _WRONG_ON_CLICKHOUSE[1:],
        ),
        WrappedRoundTestCase(
            "a floor above zero is right",
            _SNOWFLAKE,
            "down",
            _ENDS_727,
            "170141183460469231731687303715884105720",
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_rounding_past_38_digits_when_worked_out_then_it_is_what_the_warehouse_gave(
    test_case: WrappedRoundTestCase,
) -> None:
    requirement: Requirement = rounded_sum(rounding=test_case.rounding, past=test_case.past)
    assert is_true_to_tree(requirement=requirement, row=test_case.row, own=test_case.expected_own)
    assert not is_true_to_tree(requirement=requirement, row=test_case.row, own=_RIGHT_727)


@pytest.mark.parametrize(
    "test_case",
    (
        AnswersTestCase("right", _WRONG_ON_SNOWFLAKE, _RIGHT_727, _NAMED, "known_difference"),
        AnswersTestCase(
            "too large", _WRONG_ON_SNOWFLAKE, _OUT_OF_RANGE, _NAMED, "known_difference"
        ),
        AnswersTestCase("not named", _WRONG_ON_SNOWFLAKE, _RIGHT_727, [], "wrong"),
        AnswersTestCase("both wrong", _WRONG_ON_SNOWFLAKE, _WRONG_ON_SNOWFLAKE, _NAMED, "wrong"),
        AnswersTestCase("other wrong", _WRONG_ON_SNOWFLAKE, _WRONG_ON_CLICKHOUSE, _NAMED, "wrong"),
    ),
    ids=lambda case: case.description,
)
def test_given_a_rounding_that_wrapped_when_compared_then_only_the_right_number_may_differ(
    test_case: AnswersTestCase,
) -> None:
    requirement: Requirement = rounded_sum(rounding=_AWAY, past=_SNOWFLAKE)
    same: dict[Row, Answer] = dict.fromkeys(required_rows(requirement), None)
    found: Progress = progress(
        tree=TREE,
        own=same | {_ENDS_727: test_case.own},
        theirs=same | {_ENDS_727: test_case.theirs},
        differences=test_case.differences,
        requirement=requirement,
    )
    assert found.directions["snowflake to duckdb"] == {test_case.expected_outcome: 1}


@pytest.mark.parametrize(
    "test_case",
    (
        FailedRoundingTestCase(
            "BigQuery holds the sum",
            _SNOWFLAKE,
            "bigquery",
            "add",
            0,
            _SUM,
            _WRONG_ON_SNOWFLAKE,
            "wrong",
        ),
        FailedRoundingTestCase(
            "BigQuery holds ClickHouse's sum",
            _CLICKHOUSE,
            "bigquery",
            "add",
            0,
            _SUM,
            _WRONG_ON_CLICKHOUSE,
            "wrong",
        ),
        FailedRoundingTestCase(
            "BigQuery holds a sum with decimals",
            _SNOWFLAKE,
            "bigquery",
            "add",
            2,
            _SUM_OF_CENTS,
            "-1701411834604692317316873037158841050",
            "wrong",
        ),
        FailedRoundingTestCase(
            "BigQuery cannot hold the product",
            _SNOWFLAKE,
            "bigquery",
            "multiply",
            0,
            _PRODUCT,
            "-41211004042422656213785281988311121910",
            "known_difference",
        ),
        FailedRoundingTestCase(
            "38 digits cannot hold the sum",
            _SNOWFLAKE,
            "postgres",
            "add",
            0,
            _SUM,
            _WRONG_ON_SNOWFLAKE,
            "known_difference",
        ),
        FailedRoundingTestCase(
            "128 bits cannot hold the rounded sum",
            _SNOWFLAKE,
            "clickhouse",
            "add",
            0,
            _SUM,
            _WRONG_ON_SNOWFLAKE,
            "known_difference",
        ),
        FailedRoundingTestCase(
            "128 bits hold a sum with decimals",
            _SNOWFLAKE,
            "clickhouse",
            "add",
            2,
            _SUM_OF_CENTS,
            "-1701411834604692317316873037158841050",
            "wrong",
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_rounding_that_wrapped_when_the_target_fails_then_it_must_be_unable_to_hold_it(
    test_case: FailedRoundingTestCase,
) -> None:
    requirement: Requirement = rounded_sum(
        rounding=_AWAY, past=test_case.past, operation=test_case.operation, scale=test_case.scale
    )
    same: dict[Row, Answer] = dict.fromkeys(required_rows(requirement), None)
    found: Progress = progress(
        tree=TREE,
        own=same | {test_case.row: test_case.own},
        theirs=same | {test_case.row: _OUT_OF_RANGE},
        differences=_NAMED,
        requirement=requirement,
        target=test_case.target,
    )
    assert found.directions[f"{requirement.warehouse} to {test_case.target}"] == {
        test_case.expected_outcome: 1
    }
