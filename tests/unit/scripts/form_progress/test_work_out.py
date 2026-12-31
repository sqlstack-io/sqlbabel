"""What a reader and a direction count as."""

from __future__ import annotations

from decimal import Decimal

import pytest

from scripts.form_progress._helpers.trees import is_expected
from scripts.form_progress.main.rows.required_rows import required_rows
from scripts.form_progress.models import Progress
from scripts.form_progress.types import Answer, Row
from scripts.form_requirements.models import DecimalType
from tests.unit.scripts.form_progress._test_types import (
    AnswersTestCase,
    DirectionTestCase,
    ElsewhereTestCase,
    KeptAsTestCase,
    NestedTestCase,
    OverflowTestCase,
    ReaderTestCase,
)
from tests.unit.scripts.form_progress.helpers import (
    ABSOLUTE,
    BESIDE_A_DECIMAL,
    BESIDE_TREE,
    BY_VALUE,
    HIDING,
    HIDING_TREE,
    NEGATED,
    NESTED,
    NESTED_TREE,
    ROUNDED,
    ROUNDED_THEN_DOUBLED,
    SUBTRACT,
    SUBTRACT_TREE,
    SUM_LESS_A_SIDE,
    TREE,
    WHOLE,
    WHOLE_NUMBERS,
    WRAPS,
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
# 7 times this is 5 more than 2 to the power 127, which signed 128 bits hold as 5 more than its negative.
_PAST_128_BITS: Row = ("24305883351495604533098186245126300819", "7")
_WRAPPED: str = "-170141183460469231731687303715884105723"
_UNWRAPPED: str = "170141183460469231731687303715884105733"
_WRAPS_NAMED: list[str] = ["ClickHouse answer that wrapped round"]
_LARGEST: str = "9" * 38
_ROUNDED_NAMED: list[str] = ["ClickHouse rounded down on unsigned overflow"]
_ELSEWHERE: list[str] = ["answer too large for the other warehouse"]
_OUT_OF_RANGE: Answer = {"error": "out of range"}
_PAST_64_BITS: Row = ("9223372036854775807", "1")
_ROUND_64_BITS: str = "-9223372036854775808"
_ZERO_ERROR: Answer = {"error": "division by zero"}
_LOWEST_32_BITS: Row = ("3276.8", "-6553.6")
_BESIDE_LOWEST: Row = ("3276.8", "-6553.5")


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
        AnswersTestCase("more decimals", _LONG, _TWENTY, _QUOTIENT, "known_difference"),
        AnswersTestCase("more decimals, not named", _LONG, _TWENTY, [], "wrong"),
        AnswersTestCase("cut one decimal early", _LONG, _TWENTY[:-1], _QUOTIENT, "wrong"),
        AnswersTestCase("the last decimal cut off", _LONG, _TWENTY[:-1] + "6", _QUOTIENT, "wrong"),
        AnswersTestCase("the sign lost", _LONG, _TWENTY[1:], _QUOTIENT, "wrong"),
        AnswersTestCase("NULL", _LONG, None, _QUOTIENT, "wrong"),
        AnswersTestCase(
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
    test_case: AnswersTestCase,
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
        NestedTestCase("a warning the warehouse does not need", HIDING_TREE, False),
    ),
    ids=lambda case: case.description,
)
def test_given_a_divide_inside_a_divide_when_compared_then_both_must_be_the_required_ones(
    test_case: NestedTestCase,
) -> None:
    assert is_expected(tree=test_case.tree, requirement=NESTED) is test_case.expected_match


@pytest.mark.parametrize(
    "test_case",
    (
        NestedTestCase("the required tree", HIDING_TREE, True),
        NestedTestCase("no warning", NESTED_TREE, False),
        NestedTestCase("another warehouse's", HIDING_TREE | {"hides": "after NULL"}, False),
        NestedTestCase("another expression", HIDING_TREE | {"operands": [TREE]}, False),
    ),
    ids=lambda case: case.description,
)
def test_given_an_error_that_can_be_hidden_when_compared_then_the_reader_must_say_so(
    test_case: NestedTestCase,
) -> None:
    assert is_expected(tree=test_case.tree, requirement=HIDING) is test_case.expected_match


@pytest.mark.parametrize(
    "test_case",
    (
        NestedTestCase("the required tree", SUBTRACT_TREE, True),
        NestedTestCase(
            "the sides swapped",
            SUBTRACT_TREE | {"operands": SUBTRACT_TREE["operands"][::-1]},
            False,
        ),
        NestedTestCase("another operation", SUBTRACT_TREE | {"operation": "add"}, False),
        NestedTestCase("steps that wrap", SUBTRACT_TREE | {"steps": "signed 128-bit"}, False),
        NestedTestCase("another answer type", SUBTRACT_TREE | {"result": [38, 2]}, False),
    ),
    ids=lambda case: case.description,
)
def test_given_a_subtract_when_compared_then_every_part_must_be_the_required_one(
    test_case: NestedTestCase,
) -> None:
    assert is_expected(tree=test_case.tree, requirement=SUBTRACT) is test_case.expected_match


@pytest.mark.parametrize(
    "test_case",
    (
        AnswersTestCase("the same wrong number", _WRAPPED, _WRAPPED, [], "exact"),
        AnswersTestCase("an error", _WRAPPED, _OUT_OF_RANGE, _WRAPS_NAMED, "known_difference"),
        AnswersTestCase("the right number", _WRAPPED, _UNWRAPPED, _WRAPS_NAMED, "known_difference"),
        AnswersTestCase("the right number, not named", _WRAPPED, _UNWRAPPED, [], "wrong"),
        AnswersTestCase(
            "a wrong number called an overflow", _WRAPPED, _OUT_OF_RANGE, _NAMED, "wrong"
        ),
        AnswersTestCase("a third number", _WRAPPED, "5", _WRAPS_NAMED, "wrong"),
        AnswersTestCase("NULL", _WRAPPED, None, _WRAPS_NAMED, "wrong"),
        AnswersTestCase(
            "ClickHouse's answer is not the wrapped one", "5", _UNWRAPPED, _WRAPS_NAMED, "wrong"
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_number_that_wrapped_round_when_compared_then_only_the_right_answer_may_differ(
    test_case: AnswersTestCase,
) -> None:
    right: dict[Row, Answer] = dict.fromkeys(required_rows(WRAPS), "0")
    found: Progress = progress(
        tree=TREE,
        own=right | {_PAST_128_BITS: test_case.own},
        theirs=right | {_PAST_128_BITS: test_case.theirs},
        differences=test_case.differences,
        requirement=WRAPS,
    )
    assert found.directions["clickhouse to duckdb"] == {test_case.expected_outcome: 1}


@pytest.mark.parametrize(
    "test_case",
    (
        ElsewhereTestCase(
            "a sum inside reaches 39 digits",
            (_LARGEST, "1"),
            _OUT_OF_RANGE,
            _ELSEWHERE,
            "overflow_differs",
        ),
        ElsewhereTestCase("the same, not named", (_LARGEST, "1"), _OUT_OF_RANGE, [], "wrong"),
        ElsewhereTestCase("NULL for it", (_LARGEST, "1"), None, _ELSEWHERE, "wrong"),
        ElsewhereTestCase("another number for it", (_LARGEST, "1"), "1", _ELSEWHERE, "wrong"),
        ElsewhereTestCase(
            "38 digits are held", (_LARGEST, "0"), _OUT_OF_RANGE, _ELSEWHERE, "wrong"
        ),
        ElsewhereTestCase(
            "two large sides cancel out",
            (_LARGEST, f"-{_LARGEST}"),
            _OUT_OF_RANGE,
            _ELSEWHERE,
            "wrong",
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_target_that_fails_when_compared_then_one_of_the_sources_answers_must_not_fit_it(
    test_case: ElsewhereTestCase,
) -> None:
    right: dict[Row, Answer] = {row: row[0] for row in required_rows(SUM_LESS_A_SIDE)}
    found: Progress = progress(
        tree=TREE,
        own=right,
        theirs=right | {test_case.row: test_case.theirs},
        differences=test_case.differences,
        requirement=SUM_LESS_A_SIDE,
    )
    assert found.directions["postgres to duckdb"] == {test_case.expected_outcome: 1}


@pytest.mark.parametrize(
    "test_case",
    (
        NestedTestCase("the required tree", BESIDE_TREE, True),
        NestedTestCase(
            "the whole number used as it is",
            BESIDE_TREE | {"operands": [{"column": "a"}, {"column": "b"}]},
            False,
        ),
        NestedTestCase(
            "every digit of the whole number kept",
            BESIDE_TREE
            | {
                "operands": [BESIDE_TREE["operands"][0] | {"result": [19, 0]}, {"column": "b"}],
            },
            False,
        ),
        NestedTestCase(
            "a smaller whole number",
            BESIDE_TREE
            | {
                "operands": [BESIDE_TREE["operands"][0] | {"value": "int32"}, {"column": "b"}],
            },
            False,
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_whole_number_beside_a_decimal_when_compared_then_its_conversion_is_required(
    test_case: NestedTestCase,
) -> None:
    assert (
        is_expected(tree=test_case.tree, requirement=BESIDE_A_DECIMAL) is test_case.expected_match
    )


@pytest.mark.parametrize(
    "test_case",
    (
        AnswersTestCase(
            "the right number",
            _ROUND_64_BITS,
            "9223372036854775808",
            _WRAPS_NAMED,
            "known_difference",
        ),
        AnswersTestCase(
            "the right number, not named", _ROUND_64_BITS, "9223372036854775808", [], "wrong"
        ),
        AnswersTestCase(
            "an error", _ROUND_64_BITS, _OUT_OF_RANGE, _WRAPS_NAMED, "known_difference"
        ),
        AnswersTestCase("a third number", _ROUND_64_BITS, "0", _WRAPS_NAMED, "wrong"),
        AnswersTestCase(
            "ClickHouse's answer is not the wrapped one",
            "0",
            "9223372036854775808",
            _WRAPS_NAMED,
            "wrong",
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_whole_number_that_wrapped_when_compared_then_only_the_right_answer_may_differ(
    test_case: AnswersTestCase,
) -> None:
    right: dict[Row, Answer] = dict.fromkeys(required_rows(WHOLE_NUMBERS), "0")
    found: Progress = progress(
        tree=TREE,
        own=right | {_PAST_64_BITS: test_case.own},
        theirs=right | {_PAST_64_BITS: test_case.theirs},
        differences=test_case.differences,
        requirement=WHOLE_NUMBERS,
    )
    assert found.directions["clickhouse to duckdb"] == {test_case.expected_outcome: 1}


@pytest.mark.parametrize(
    "test_case",
    (
        ElsewhereTestCase(
            "the lowest number unchanged",
            _LOWEST_32_BITS,
            "21474836.48",
            _WRAPS_NAMED,
            "known_difference",
        ),
        ElsewhereTestCase("the same, not named", _LOWEST_32_BITS, "21474836.48", _NAMED, "wrong"),
        ElsewhereTestCase(
            "an error for it", _LOWEST_32_BITS, _OUT_OF_RANGE, _WRAPS_NAMED, "known_difference"
        ),
        ElsewhereTestCase("a third number", _LOWEST_32_BITS, "0", _WRAPS_NAMED, "wrong"),
        ElsewhereTestCase(
            "the number beside it unchanged", _BESIDE_LOWEST, "21474508.80", _WRAPS_NAMED, "wrong"
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_minus_sign_or_abs_that_changes_nothing_when_compared_then_only_the_lowest_is_excused(
    test_case: ElsewhereTestCase,
) -> None:
    left, other = map(Decimal, test_case.row)
    outcomes: list[dict[str, int]] = []
    for requirement in (NEGATED, ABSOLUTE):
        right: dict[Row, Answer] = dict.fromkeys(required_rows(requirement), "0")
        found: Progress = progress(
            tree=TREE,
            own=right | {test_case.row: str(left * other)},
            theirs=right | {test_case.row: test_case.theirs},
            differences=test_case.differences,
            requirement=requirement,
        )
        outcomes.append(found.directions["clickhouse to duckdb"])
    assert outcomes == [{test_case.expected_outcome: 1}] * 2


@pytest.mark.parametrize(
    "test_case",
    (
        AnswersTestCase("the right number", "250", "260", _ROUNDED_NAMED, "known_difference"),
        AnswersTestCase("the right number, not named", "250", "260", [], "wrong"),
        AnswersTestCase("called the other difference", "250", "260", _WRAPS_NAMED, "wrong"),
        AnswersTestCase("an error", "250", _OUT_OF_RANGE, _ROUNDED_NAMED, "wrong"),
        AnswersTestCase("a third number", "250", "255", _ROUNDED_NAMED, "wrong"),
        AnswersTestCase("ClickHouse's answer is another", "4", "260", _ROUNDED_NAMED, "wrong"),
    ),
    ids=lambda case: case.description,
)
def test_given_an_unsigned_number_rounded_down_when_compared_then_only_the_right_answer_may_differ(
    test_case: AnswersTestCase,
) -> None:
    right: dict[Row, Answer] = dict.fromkeys(required_rows(ROUNDED), "0")
    found: Progress = progress(
        tree=TREE,
        own=right | {("255",): test_case.own},
        theirs=right | {("255",): test_case.theirs},
        differences=test_case.differences,
        requirement=ROUNDED,
    )
    assert found.directions["clickhouse to duckdb"] == {test_case.expected_outcome: 1}


@pytest.mark.parametrize(
    "test_case",
    (
        AnswersTestCase("the right number", "500", "520", _ROUNDED_NAMED, "known_difference"),
        AnswersTestCase(
            "an error, though 260 and 520 fit", "500", _OUT_OF_RANGE, _ROUNDED_NAMED, "wrong"
        ),
        AnswersTestCase("a third number", "500", "519", _ROUNDED_NAMED, "wrong"),
    ),
    ids=lambda case: case.description,
)
def test_given_a_step_after_rounding_down_when_compared_then_the_rounding_excuses_no_error(
    test_case: AnswersTestCase,
) -> None:
    right: dict[Row, Answer] = dict.fromkeys(required_rows(ROUNDED_THEN_DOUBLED), "0")
    found: Progress = progress(
        tree=TREE,
        own=right | {("255",): test_case.own},
        theirs=right | {("255",): test_case.theirs},
        differences=test_case.differences,
        requirement=ROUNDED_THEN_DOUBLED,
    )
    assert found.directions["clickhouse to duckdb"] == {test_case.expected_outcome: 1}


@pytest.mark.parametrize(
    "test_case",
    (
        KeptAsTestCase("the types the answers were saved on", None, "exact"),
        KeptAsTestCase(
            "another type", {"a": DecimalType(19, 0), "b": DecimalType(3, 0)}, "not_tested"
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_the_targets_column_types_when_compared_then_only_answers_on_them_are_used(
    test_case: KeptAsTestCase,
) -> None:
    right: dict[Row, Answer] = dict.fromkeys(required_rows(WHOLE_NUMBERS), "0")
    found: Progress = progress(
        tree=TREE,
        own=right,
        theirs=right,
        differences=[],
        requirement=WHOLE_NUMBERS,
        kept_as=test_case.kept_as,
    )
    assert found.directions["clickhouse to duckdb"] == {test_case.expected_outcome: 1}
