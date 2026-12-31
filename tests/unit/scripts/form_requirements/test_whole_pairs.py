"""The values whole-number columns must be tested on."""

from __future__ import annotations

import pytest

from scripts.form_requirements.main.wholes.whole_extremes import whole_extremes
from scripts.form_requirements.main.wholes.whole_pairs import whole_pairs
from scripts.form_requirements.models import DecimalType, Extreme, WholeType
from tests.unit.scripts.form_requirements._test_types import (
    ExtremesTestCase,
    WholePairsTestCase,
    WrittenTestCase,
)

_INT8: WholeType = WholeType(8, signed=True)
_UINT8: WholeType = WholeType(8, signed=False)


@pytest.mark.parametrize(
    "test_case",
    (
        WholePairsTestCase(
            "an add at both ends of its type and just past them",
            "add",
            _INT8,
            _INT8,
            _INT8,
            (None, None),
            {(127, 0), (127, 1), (1, 127), (-128, 0), (-128, -1), (-1, -128)},
        ),
        WholePairsTestCase(
            "a subtract that goes below an unsigned type",
            "subtract",
            _UINT8,
            _UINT8,
            _UINT8,
            (None, None),
            {(0, 0), (0, 1), (7, 7), (255, 0)},
        ),
        WholePairsTestCase(
            "a multiply on both sides of its type's ends",
            "multiply",
            _INT8,
            _INT8,
            _INT8,
            (None, None),
            {(18, 7), (19, 7), (-128, 1), (-128, -1), (7, -18), (7, -19)},
        ),
        WholePairsTestCase(
            "a number written first",
            "subtract",
            _INT8,
            _INT8,
            _INT8,
            (100, None),
            {(100, -27), (100, -28)},
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_whole_numbers_when_pairs_are_made_then_both_sides_of_each_limit_are_there(
    test_case: WholePairsTestCase,
) -> None:
    pairs: tuple[tuple[int, int], ...] = whole_pairs(
        operator=test_case.operator,
        left=test_case.left,
        right=test_case.right,
        result=test_case.result,
        written=test_case.written,
    )
    assert test_case.expected_pairs <= set(pairs)


@pytest.mark.parametrize(
    "test_case",
    (
        WrittenTestCase("a number written first", (3, None), 0),
        WrittenTestCase("a number written second", (None, 3), 1),
    ),
    ids=lambda case: case.description,
)
def test_given_a_number_written_in_the_expression_when_pairs_are_made_then_only_it_is_used(
    test_case: WrittenTestCase,
) -> None:
    pairs: tuple[tuple[int, int], ...] = whole_pairs(
        operator="multiply", left=_INT8, right=_INT8, result=_INT8, written=test_case.written
    )
    assert {pair[test_case.expected_side] for pair in pairs} == {3}


@pytest.mark.parametrize(
    "test_case",
    (
        ExtremesTestCase("alone", _INT8, (), {None, "0", "1", "-1", "127", "126", "-128", "-127"}),
        ExtremesTestCase("unsigned", _UINT8, (), {None, "0", "1", "255", "254"}),
        ExtremesTestCase(
            "used as a decimal too small for it",
            _UINT8,
            (DecimalType(2, 0),),
            {None, "0", "1", "255", "254", "99", "100"},
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_whole_number_type_when_asked_then_both_sides_of_every_limit_are_there(
    test_case: ExtremesTestCase,
) -> None:
    found: tuple[Extreme, ...] = whole_extremes(kind=test_case.kind, beside=test_case.beside)
    assert {extreme.value for extreme in found} == test_case.expected_values
