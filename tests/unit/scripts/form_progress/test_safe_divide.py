"""What a divide that does not fail on zero gives."""

from __future__ import annotations

from dataclasses import replace
from fractions import Fraction

import pytest

from scripts.form_progress._helpers.meaning import right_answer
from scripts.form_progress.main.judging.null_when_large import is_null_when_large
from scripts.form_progress.main.judging.true_to_tree import is_true_to_tree
from scripts.form_progress.models import Requirement, Step
from scripts.form_progress.types import Answer
from scripts.form_requirements.models import DecimalType
from tests.unit.scripts.form_progress._test_types import SafeDivideTestCase, TooLargeTestCase
from tests.unit.scripts.form_progress.helpers import DIVIDE_STEP, REQUIREMENT

# The answer has room for 3 digits before the point and 2 after it.
_SMALL_ANSWER: Requirement = replace(
    REQUIREMENT,
    asks=replace(
        DIVIDE_STEP,
        result=DecimalType(5, 2),
        settings=DIVIDE_STEP.settings | {"on_zero": "NULL, also when too large"},
    ),
)
_OUT_OF_RANGE: Answer = {"error": "out of range"}
_BY_ZERO: Answer = {"error": "division by zero"}
# 999.995, which rounds up to 1000.00, and 999.99, which fits.
_ROUNDS_PAST: tuple[str, str] = ("1999.99", "2")
_JUST_FITS: tuple[str, str] = ("1999.98", "2")


@pytest.mark.parametrize(
    "test_case",
    (
        SafeDivideTestCase("NULL on zero", "NULL", ("1", "0"), None),
        SafeDivideTestCase("0 on zero", "zero", ("1", "0"), Fraction(0)),
        SafeDivideTestCase("0 over 0", "zero", ("0", "0"), Fraction(0)),
        SafeDivideTestCase("NULL over 0", "zero", (None, "0"), None),
        SafeDivideTestCase("over NULL", "zero", ("1", None), None),
        SafeDivideTestCase("over NULL as zero", "zero even for NULL", ("1", None), Fraction(0)),
        SafeDivideTestCase("NULL over NULL", "zero even for NULL", (None, None), None),
        SafeDivideTestCase("an ordinary divide", "zero", ("3", "4"), Fraction(3, 4)),
    ),
    ids=lambda case: case.description,
)
def test_given_a_safe_divide_when_worked_out_then_only_its_own_rule_gives_zero(
    test_case: SafeDivideTestCase,
) -> None:
    step: Step = replace(
        DIVIDE_STEP, settings=DIVIDE_STEP.settings | {"on_zero": test_case.on_zero}
    )
    requirement: Requirement = replace(REQUIREMENT, asks=step)
    assert (
        right_answer(requirement=requirement, row=test_case.row).number == test_case.expected_number
    )


@pytest.mark.parametrize(
    "test_case",
    (
        TooLargeTestCase("it fails", ("1000", "1"), None, _OUT_OF_RANGE, True),
        TooLargeTestCase("the right number", ("1000", "1"), None, "1000.00", True),
        TooLargeTestCase("below zero", ("-1000", "1"), None, "-1000.00", True),
        TooLargeTestCase("the wrong sign", ("-1000", "1"), None, "1000.00", False),
        TooLargeTestCase("another number", ("1000", "1"), None, "1000.01", False),
        TooLargeTestCase("another failure", ("1000", "1"), None, _BY_ZERO, False),
        TooLargeTestCase("rounded past", _ROUNDS_PAST, None, "1000.00", True),
        TooLargeTestCase("not rounded", _ROUNDS_PAST, None, "999.995", False),
        TooLargeTestCase("an answer that fits", _JUST_FITS, None, "999.99", False),
        TooLargeTestCase("a failure for one that fits", _JUST_FITS, None, _OUT_OF_RANGE, False),
        TooLargeTestCase("divided by zero", ("1000", "0"), None, _OUT_OF_RANGE, False),
        TooLargeTestCase("a number of its own", ("1000", "1"), "1000.00", _OUT_OF_RANGE, False),
    ),
    ids=lambda case: case.description,
)
def test_given_a_null_beside_another_answer_when_compared_then_only_one_too_large_excuses_it(
    test_case: TooLargeTestCase,
) -> None:
    pair: tuple[Answer, Answer] = (test_case.own, test_case.theirs)
    found: bool = is_null_when_large(requirement=_SMALL_ANSWER, row=test_case.row, pair=pair)
    assert found is test_case.expected_match


@pytest.mark.parametrize(
    "test_case",
    (
        TooLargeTestCase("NULL for one too large", _ROUNDS_PAST, None, None, True),
        TooLargeTestCase("a number for one too large", _ROUNDS_PAST, "1000.00", None, False),
        TooLargeTestCase("NULL for one that fits", _JUST_FITS, None, None, False),
        TooLargeTestCase("the number that fits", _JUST_FITS, "999.99", None, True),
        TooLargeTestCase("a last digit off", _JUST_FITS, "999.98", None, False),
    ),
    ids=lambda case: case.description,
)
def test_given_a_warehouses_own_answer_when_checked_then_it_must_be_what_the_divide_gives(
    test_case: TooLargeTestCase,
) -> None:
    found: bool = is_true_to_tree(requirement=_SMALL_ANSWER, row=test_case.row, own=test_case.own)
    assert found is test_case.expected_match
