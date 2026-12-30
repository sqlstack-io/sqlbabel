"""What a reader and a direction count as."""

from __future__ import annotations

import pytest

from scripts.form_progress._helpers.trees import is_expected
from scripts.form_progress.main.required_rows import required_rows
from scripts.form_progress.models import Progress
from scripts.form_progress.types import Answer, Row
from tests.unit.scripts.form_progress._test_types import (
    DirectionTestCase,
    NestedTestCase,
    OverflowTestCase,
    QuotientTestCase,
    ReaderTestCase,
)
from tests.unit.scripts.form_progress.helpers import (
    BY_VALUE,
    NESTED,
    NESTED_TREE,
    TREE,
    WHOLE,
    progress,
    right_answers,
)

_RIGHT: dict[Row, Answer] = right_answers()
_ROW: Row = ("99999999.99", "99999")
_NULL_OVER_ZERO: Row = (None, "0")
_TOO_LARGE: Row = ("100000000", "1")
_TWO_THIRDS: Row = ("-2", "3")
_LONG: str = "-0.666666666666666666666667"
_TWENTY: str = "-0.66666666666666666667"
_QUOTIENT: list[str] = ["decimals of a PostgreSQL divide"]
_NAMED: list[str] = ["answer too large for its type"]
_ZERO_ERROR: Answer = {"error": "division by zero"}


@pytest.mark.parametrize(
    "test_case",
    (
        ReaderTestCase("the required tree", {}, "read"),
        ReaderTestCase("inputs swapped", {"operands": TREE["operands"][::-1]}, "wrong"),
        ReaderTestCase("one more decimal", {"result": [17, 9]}, "wrong"),
        ReaderTestCase("another rounding", {"rounding": "toward zero"}, "wrong"),
        ReaderTestCase("another answer on zero", {"on_zero": "NULL"}, "wrong"),
        ReaderTestCase(
            "a constant for a column", {"operands": [{"integer": "1"}, {"column": "B"}]}, "wrong"
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_tree_when_its_answers_all_match_then_it_must_still_be_the_required_one(
    test_case: ReaderTestCase,
) -> None:
    found: Progress = progress(
        tree=TREE | test_case.change, own=_RIGHT, theirs=_RIGHT, differences=[]
    )
    assert found.readers["snowflake"] == {test_case.expected_outcome: 1}


@pytest.mark.parametrize(
    "test_case",
    (
        DirectionTestCase("every answer matches", _RIGHT, _RIGHT, [], "exact"),
        DirectionTestCase("a large answer named but never seen", _RIGHT, _RIGHT, _NAMED, "exact"),
        DirectionTestCase("one answer is off", _RIGHT, _RIGHT | {_ROW: "-1"}, [], "wrong"),
        DirectionTestCase(
            "a required row has no answer",
            _RIGHT,
            {row: answer for row, answer in _RIGHT.items() if row != _ROW},
            [],
            "not_tested",
        ),
        DirectionTestCase(
            "an error turned into NULL without a named difference",
            _RIGHT | {_NULL_OVER_ZERO: _ZERO_ERROR},
            _RIGHT,
            [],
            "wrong",
        ),
        DirectionTestCase(
            "the same, named",
            _RIGHT | {_NULL_OVER_ZERO: _ZERO_ERROR},
            _RIGHT,
            ["NULL divided by zero"],
            "known_difference",
        ),
        DirectionTestCase(
            "a named difference does not cover a number divided by zero",
            _RIGHT | {_NULL_OVER_ZERO: _ZERO_ERROR},
            _RIGHT | {("0.01", "0"): None},
            ["NULL divided by zero"],
            "wrong",
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_saved_answers_when_compared_then_only_a_full_match_is_exact(
    test_case: DirectionTestCase,
) -> None:
    found: Progress = progress(
        tree=TREE, own=test_case.own, theirs=test_case.theirs, differences=test_case.differences
    )
    assert found.directions["snowflake to duckdb"] == {test_case.expected_outcome: 1}


@pytest.mark.parametrize(
    "test_case",
    (
        OverflowTestCase(
            "the right number, too large for its type",
            _TOO_LARGE,
            "100000000",
            _NAMED,
            "overflow_differs",
        ),
        OverflowTestCase("the same, not named", _TOO_LARGE, "100000000", [], "wrong"),
        OverflowTestCase(
            "the same, with another difference named too",
            _TOO_LARGE,
            "100000000",
            [*_NAMED, "NULL divided by zero"],
            "known_difference_and_overflow_differs",
        ),
        OverflowTestCase("another number", _TOO_LARGE, "100000001", _NAMED, "wrong"),
        OverflowTestCase("NULL", _TOO_LARGE, None, _NAMED, "wrong"),
        OverflowTestCase(
            "the right number, which its type holds", ("99999999", "1"), "99999999", _NAMED, "wrong"
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_one_side_out_of_range_when_compared_then_only_the_right_large_number_is_allowed(
    test_case: OverflowTestCase,
) -> None:
    right: dict[Row, Answer] = dict.fromkeys(required_rows(WHOLE), "0")
    found: Progress = progress(
        tree=TREE,
        own=right | {test_case.row: {"error": "out of range"}},
        theirs=right | {test_case.row: test_case.answer},
        differences=test_case.differences,
        requirement=WHOLE,
    )
    assert found.directions["snowflake to duckdb"] == {test_case.expected_outcome: 1}


@pytest.mark.parametrize(
    "test_case",
    (
        QuotientTestCase("more decimals", _LONG, _TWENTY, _QUOTIENT, "known_difference"),
        QuotientTestCase("more decimals, not named", _LONG, _TWENTY, [], "wrong"),
        QuotientTestCase("cut one decimal early", _LONG, _TWENTY[:-1], _QUOTIENT, "wrong"),
        QuotientTestCase("the last decimal cut off", _LONG, _TWENTY[:-1] + "6", _QUOTIENT, "wrong"),
        QuotientTestCase("the sign lost", _LONG, _TWENTY[1:], _QUOTIENT, "wrong"),
        QuotientTestCase("NULL", _LONG, None, _QUOTIENT, "wrong"),
        QuotientTestCase(
            "PostgreSQL's own answer further off than stated",
            "-0.6666666666666",
            _TWENTY,
            _QUOTIENT,
            "wrong",
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_decimals_the_values_decide_when_compared_then_only_the_right_cut_is_allowed(
    test_case: QuotientTestCase,
) -> None:
    right: dict[Row, Answer] = dict.fromkeys(required_rows(BY_VALUE), "0")
    found: Progress = progress(
        tree=TREE,
        own=right | {_TWO_THIRDS: test_case.own},
        theirs=right | {_TWO_THIRDS: test_case.theirs},
        differences=test_case.differences,
        requirement=BY_VALUE,
    )
    assert found.directions["snowflake to duckdb"] == {test_case.expected_outcome: 1}


@pytest.mark.parametrize(
    "test_case",
    (
        NestedTestCase("the required tree", NESTED_TREE, True),
        NestedTestCase(
            "the inner inputs swapped",
            NESTED_TREE
            | {"operands": [TREE | {"operands": TREE["operands"][::-1]}, {"column": "B"}]},
            False,
        ),
        NestedTestCase(
            "the inner answer kept to more decimals than the warehouse keeps",
            NESTED_TREE | {"operands": [TREE | {"result": [38, 20]}, {"column": "B"}]},
            False,
        ),
        NestedTestCase("the inner divide missing", TREE, False),
    ),
    ids=lambda case: case.description,
)
def test_given_a_divide_inside_a_divide_when_compared_then_both_must_be_the_required_ones(
    test_case: NestedTestCase,
) -> None:
    assert is_expected(tree=test_case.tree, requirement=NESTED) is test_case.expected_match
