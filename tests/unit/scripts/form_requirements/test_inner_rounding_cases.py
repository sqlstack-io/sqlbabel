"""The pairs that show whether a divide inside another is rounded first."""

from __future__ import annotations

import pytest

from scripts.form_requirements.main.roundings.inner_rounding_cases import inner_rounding_cases
from scripts.form_requirements.models import DecimalType, NestedDivide
from tests.unit.scripts.form_requirements._test_types import InnerRoundingTestCase

_WHOLE: DecimalType = DecimalType(4, 0)


@pytest.mark.parametrize(
    "test_case",
    (
        InnerRoundingTestCase(
            "(a / b) / b: 1 / 3 kept as 0.333333 gives 0.111111000000, not 0.111111111111",
            NestedDivide(_WHOLE, _WHOLE, 6, True, False, 12, "half away from zero"),
            (("1", "3"), ("1", "6"), ("1", "7")),
        ),
        InnerRoundingTestCase(
            "a / (b / a) in whole numbers cut off: 2 / (3 / 2) is 2, not 1",
            NestedDivide(_WHOLE, _WHOLE, 0, False, False, 0, "toward zero"),
            (("3", "2"), ("4", "3"), ("5", "2")),
        ),
        InnerRoundingTestCase(
            "halves away from zero: 3 / 8 is kept as 0.4, and 0.4 / 8 as 0.1",
            NestedDivide(_WHOLE, _WHOLE, 1, True, False, 1, "half away from zero"),
            (("3", "8"), ("7", "4"), ("7", "12")),
        ),
        InnerRoundingTestCase(
            "halves to even: 1 / 4 is kept as 0.2, and 0.2 / 4 as 0.0",
            NestedDivide(_WHOLE, _WHOLE, 1, True, False, 1, "half to even"),
            (("1", "4"), ("2", "6"), ("10", "14")),
        ),
        InnerRoundingTestCase(
            "a type too small for any such pair",
            NestedDivide(DecimalType(1, 0), DecimalType(1, 0), 30, True, False, 1, "toward zero"),
            (),
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_nested_divide_when_listing_pairs_then_rounding_the_inner_one_shows(
    test_case: InnerRoundingTestCase,
) -> None:
    cases: set[tuple[str | None, str | None]] = {
        (case.dividend, case.divisor) for case in inner_rounding_cases(test_case.nested)
    }
    signed: set[tuple[str, str]] = set()
    for dividend, divisor in test_case.expected_pairs:
        signed |= {(dividend, divisor), (f"-{dividend}", divisor)}
        signed |= {(dividend, f"-{divisor}"), (f"-{dividend}", f"-{divisor}")}
    assert cases == signed
