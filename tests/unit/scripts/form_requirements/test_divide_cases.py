"""The pairs an exact divide must be tested on."""

from __future__ import annotations

import pytest

from scripts.form_requirements.main.decimals.divide_cases import divide_cases
from scripts.form_requirements.models import DecimalType, DivideCase
from tests.unit.scripts.form_requirements._test_types import DivideCasesTestCase


@pytest.mark.parametrize(
    "test_case",
    (
        DivideCasesTestCase(
            "one digit by one digit: no divisor is large enough for a tie",
            DecimalType(1, 0),
            DecimalType(1, 0),
            DecimalType(7, 6),
            64,
            (
                ("NULL / zero", None, "0"),
                ("largest / zero", "9", "0"),
                ("most negative / largest", "-9", "9"),
                ("two thirds past, negative divisor", "2", "-3"),
            ),
        ),
        DivideCasesTestCase(
            "prices: 0.01 / 5.12 is 0.001953125, a tie at eight decimals",
            DecimalType(10, 2),
            DecimalType(10, 2),
            DecimalType(20, 8),
            68,
            (
                ("largest / smallest above zero", "99999999.99", "0.01"),
                ("half past an even digit, both positive", "0.01", "5.12"),
                ("half past an odd digit, negative dividend", "-0.03", "5.12"),
            ),
        ),
        DivideCasesTestCase(
            "the smallest divisor type that allows a tie",
            DecimalType(4, 1),
            DecimalType(3, 0),
            DecimalType(12, 9),
            72,
            (("half past an even digit, both negative", "-0.1", "-512"),),
        ),
        DivideCasesTestCase(
            "one more decimal needs 1,024, which three digits cannot hold",
            DecimalType(4, 1),
            DecimalType(3, 0),
            DecimalType(13, 10),
            64,
            (("a third past, both positive", "0.1", "3"),),
        ),
        DivideCasesTestCase(
            "an answer with fewer decimals than the dividend",
            DecimalType(9, 4),
            DecimalType(5, 0),
            DecimalType(7, 1),
            68,
            (
                ("half past an even digit, both positive", "0.0500", "1"),
                ("half past an odd digit, negative divisor", "0.1500", "-1"),
            ),
        ),
        DivideCasesTestCase(
            "decimals from the values: PostgreSQL keeps 24 of the 25 in 1 / 2**25",
            DecimalType(38, 0),
            DecimalType(38, 0),
            None,
            60,
            (("half past an even digit, both positive", "1", "33554432"),),
        ),
        DivideCasesTestCase(
            "Snowflake's INT / INT: 32 digits before the point fit, and 10**32 does not",
            DecimalType(38, 0),
            DecimalType(38, 0),
            DecimalType(38, 6),
            84,
            (
                ("largest answer that fits, both positive", "9" * 32, "1"),
                ("first answer too large, negative dividend", "-1" + "0" * 32, "1"),
                ("answer twice as large, negative divisor", "2" + "0" * 32, "-1"),
            ),
        ),
        DivideCasesTestCase(
            "cut to one decimal: 9999.8999 / 99999 is just below 0.1",
            DecimalType(9, 4),
            DecimalType(5, 0),
            DecimalType(6, 1),
            72,
            (
                ("closest below a last decimal, both positive", "9999.8999", "99999"),
                ("closest above half way, both negative", "-4999.9501", "-99999"),
            ),
        ),
        DivideCasesTestCase(
            "prices: 999.49 / 999.99 is 0.99949999499995, just below half way to 0.9995",
            DecimalType(10, 2),
            DecimalType(5, 2),
            DecimalType(13, 3),
            72,
            (("closest below half way, both positive", "999.49", "999.99"),),
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_types_when_listing_divide_cases_then_extremes_and_ties_are_required(
    test_case: DivideCasesTestCase,
) -> None:
    cases: tuple[DivideCase, ...] = divide_cases(
        dividend=test_case.dividend, divisor=test_case.divisor, result=test_case.result
    )
    assert len(cases) == test_case.expected_count
    assert {DivideCase(*pair) for pair in test_case.expected_pairs} <= set(cases)
