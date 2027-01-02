"""Floating-point answers worked out by hand, and the values that tell rounding rules apart."""

from __future__ import annotations

from fractions import Fraction

import pytest

from scripts.form_requirements._helpers.floats import float_of
from scripts.form_requirements.constants import EXACT_NUMBER, HALF_AWAY_FROM_ZERO, TOWARD_ZERO
from scripts.form_requirements.main.floats.as_float import as_float
from scripts.form_requirements.main.floats.float_result import float_result
from scripts.form_requirements.main.floats.float_rounding import float_rounding
from scripts.form_requirements.main.roundings.decimal_cuts import decimal_cuts
from scripts.form_requirements.main.roundings.decimal_halves import decimal_halves
from scripts.form_requirements.main.roundings.halfway_steps import halfway_steps
from scripts.form_requirements.main.roundings.rounded_decimals import rounded_decimals
from scripts.form_requirements.main.roundings.rounded_pairs import rounded_pairs
from scripts.form_requirements.main.roundings.rounded_products import rounded_products
from scripts.form_requirements.models import DecimalType, FloatResult, FloatType
from tests.unit.scripts.form_requirements._test_types import (
    CutsTestCase,
    FloatResultTestCase,
    FloatRoundedPairTestCase,
    FloatRoundingTestCase,
    HalfwayTestCase,
    HalvesTestCase,
    RoundedDecimalsTestCase,
    RoundedProductsTestCase,
)

_DOUBLE: FloatType = FloatType(64)
_SINGLE: FloatType = FloatType(32)


@pytest.mark.parametrize(
    "test_case",
    (
        FloatResultTestCase("rounded once", "add", 0.1, 0.2, _DOUBLE, "0.30000000000000004", False),
        FloatResultTestCase(
            "a tie goes to the even one", "add", 1.0, 2.0**-53, _DOUBLE, "1.0", False
        ),
        FloatResultTestCase("in 32 bits", "divide", 1.0, 3.0, _SINGLE, "0.3333333432674408", False),
        FloatResultTestCase("past the largest", "multiply", 1e200, -1e200, _DOUBLE, "-inf", True),
        FloatResultTestCase("past it in 32 bits", "multiply", 1e30, 1e30, _SINGLE, "inf", True),
        FloatResultTestCase("rounded to zero", "divide", -5e-324, 2.0, _DOUBLE, "-0.0", True),
        FloatResultTestCase("the smallest", "divide", 5e-324, 1.5, _DOUBLE, "5e-324", False),
        FloatResultTestCase("exactly zero", "subtract", 1.5, 1.5, _DOUBLE, "0.0", False),
        FloatResultTestCase("by negative zero", "divide", 1.0, -0.0, _DOUBLE, "-inf", False),
        FloatResultTestCase("zero by zero", "divide", 0.0, 0.0, _DOUBLE, "nan", False),
    ),
    ids=lambda case: case.description,
)
def test_given_two_numbers_when_worked_out_then_the_answer_is_rounded_once(
    test_case: FloatResultTestCase,
) -> None:
    found: FloatResult = float_result(
        operator=test_case.operator,
        left=test_case.left,
        right=test_case.right,
        kind=test_case.kind,
    )
    assert (repr(found.number), found.past) == (test_case.expected_number, test_case.expected_past)


@pytest.mark.parametrize(
    "test_case",
    (
        HalfwayTestCase("17 digits, no decimals", 17, 0, "nearest", "digits, then divide", True),
        HalfwayTestCase("18 digits", 18, 6, "nearest", "digits, then divide", False),
        HalfwayTestCase("38 digits", 38, 10, "nearest", "digits, then divide", False),
        HalfwayTestCase(
            "19 digits, twice", 19, 0, "nearest", "digits to 64 bits, then divide", True
        ),
        HalfwayTestCase(
            "20 digits, twice", 20, 0, "nearest", "digits to 64 bits, then divide", False
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_long_decimal_when_values_are_chosen_then_they_tell_two_roundings_apart(
    test_case: HalfwayTestCase,
) -> None:
    decimals: int = test_case.decimals
    pairs: set[tuple[float, float]] = set()
    for steps in halfway_steps(digits=test_case.digits, decimals=decimals, kind=_DOUBLE):
        value: Fraction = Fraction(steps, 10**decimals)
        one: float = as_float(value=value, decimals=decimals, rule=test_case.rule, kind=_DOUBLE)
        other: float = as_float(
            value=value, decimals=decimals, rule=test_case.other_rule, kind=_DOUBLE
        )
        pairs.add((one, other))
    ones, others = zip(*pairs, strict=True)
    assert (ones == others) is test_case.expected_same


@pytest.mark.parametrize(
    "test_case",
    (
        FloatRoundingTestCase(
            "both zeros, both kinds of half, their neighbours, and the last half there is",
            _DOUBLE,
            {
                "0.0",
                "-0.0",
                "5e-324",
                "0.49999999999999994",
                "-0.5",
                "0.5000000000000001",
                "0.9999999999999999",
                "1.5",
                "-2.5",
                "4503599627370494.5",
                "-4503599627370495.5",
                "4503599627370497.0",
            },
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_float_type_when_rounding_is_tested_then_every_kind_of_half_is_there(
    test_case: FloatRoundingTestCase,
) -> None:
    assert test_case.expected_numbers <= set(float_rounding(test_case.kind))


@pytest.mark.parametrize(
    "test_case",
    (
        FloatRoundedPairTestCase(
            "2.5 and the numbers beside it, both signs, and a negative zero",
            "divide",
            _DOUBLE,
            {
                ("5.0", "2.0"),
                ("-5.0", "2.0"),
                ("4.999999999999999", "2.0"),
                ("5.000000000000001", "2.0"),
                ("-0.0", "2.0"),
            },
        ),
        FloatRoundedPairTestCase(
            "the numbers beside 2.5 and 0 in 32 bits",
            "divide",
            _SINGLE,
            {
                ("4.999999523162842", "2.0"),
                ("5.000000476837158", "2.0"),
                ("1.401298464324817e-45", "2.0"),
                ("-1.401298464324817e-45", "2.0"),
            },
        ),
        FloatRoundedPairTestCase(
            "2.5 over a large divisor, one last decimal either way",
            "divide",
            DecimalType(10, 2),
            {
                ("5000000.00", "2000000.00"),
                ("4999999.99", "2000000.00"),
                ("-5000000.01", "2000000.00"),
            },
        ),
        FloatRoundedPairTestCase(
            "sums at 0.5, just below it, and rounded up to it",
            "add",
            _DOUBLE,
            {
                ("0.5", "0.0"),
                ("-0.5", "-0.0"),
                ("0.49999999999999994", "0.0"),
                ("0.49999999999999994", "5.551115123125783e-17"),
                ("1.5", "-1.0"),
            },
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_rounded_calculation_when_pairs_are_made_then_both_sides_of_a_half_are_there(
    test_case: FloatRoundedPairTestCase,
) -> None:
    pairs: tuple[tuple[str, str], ...] = rounded_pairs(
        operator=test_case.operator, kind=test_case.kind
    )
    assert test_case.expected_pairs <= set(pairs)


@pytest.mark.parametrize(
    "test_case",
    (
        RoundedDecimalsTestCase("stored below its text", 2.675, 2, "the exact number", "2.67"),
        RoundedDecimalsTestCase("text on a half", 2.675, 2, "the shortest text", "2.68"),
        RoundedDecimalsTestCase("product above the exact one", 2.675, 2, "the product", "2.67"),
        RoundedDecimalsTestCase("exact half", -0.125, 2, "the exact number", "-0.13"),
        RoundedDecimalsTestCase(
            "divided again", 10000000000000042.0, 3, "the product", "1.0000000000000044e+16"
        ),
        RoundedDecimalsTestCase("half of the last one", 0.0005, 3, "the exact number", "0.001"),
        RoundedDecimalsTestCase("zero keeps its sign", -0.0001, 2, "the product", "-0.0"),
        RoundedDecimalsTestCase("product too large", 1.7e308, 2, "the product", "1.7e+308"),
        RoundedDecimalsTestCase("infinity", float("-inf"), 2, "the shortest text", "-inf"),
        RoundedDecimalsTestCase(
            "hundreds of the exact number, below its text",
            -4.935945191598065e16,
            -2,
            "the exact number",
            "-4.93594519159806e+16",
        ),
        RoundedDecimalsTestCase(
            "hundreds of the text",
            -4.935945191598065e16,
            -2,
            "the shortest text",
            "-4.93594519159807e+16",
        ),
        RoundedDecimalsTestCase(
            "tens toward zero", -19.999999999999996, -1, "the exact number", "-10.0", "toward zero"
        ),
        RoundedDecimalsTestCase(
            "an exact half to an even digit", -0.25, 1, "the exact number", "-0.2", "half to even"
        ),
        RoundedDecimalsTestCase(
            "a written half to an even digit", 2.665, 2, "the shortest text", "2.66", "half to even"
        ),
        RoundedDecimalsTestCase(
            "a product on a half the number is below",
            2.675,
            2,
            "the product",
            "2.67",
            "half to even",
        ),
        RoundedDecimalsTestCase(
            "a product that is an exact half", 0.75, 1, "the product", "0.8", "half to even"
        ),
        RoundedDecimalsTestCase(
            "a product rounded before the half is seen",
            -934852352592344.5,
            1,
            "the product",
            "-934852352592344.4",
            "half to even",
        ),
        RoundedDecimalsTestCase(
            "a large number that comes back as its neighbour",
            1e20,
            9,
            "the product",
            "9.999999999999998e+19",
            "half to even",
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_warehouse_rule_when_rounding_to_decimals_then_its_own_answer_is_found(
    test_case: RoundedDecimalsTestCase,
) -> None:
    found: float = rounded_decimals(
        value=test_case.value,
        decimals=test_case.decimals,
        rule=test_case.rule,
        rounding=test_case.rounding,
    )
    assert repr(found) == test_case.expected_number


@pytest.mark.parametrize(
    "test_case",
    (
        HalvesTestCase(
            "32 bits: 1.15, stored below its half while ten times it lands on the half",
            1,
            _SINGLE,
            {"1.149999976158142", "-1.149999976158142", "0.05000000074505806"},
        ),
        HalvesTestCase("64 bits", 2, _DOUBLE, {"0.005", "-0.005", "0.004999999999999999"}),
    ),
    ids=lambda case: case.description,
)
def test_given_a_column_when_halves_are_made_then_it_holds_every_one_and_the_telling_ones(
    test_case: HalvesTestCase,
) -> None:
    found: tuple[str, ...] = decimal_halves(
        decimals=test_case.decimals, kind=test_case.kind, rounding=HALF_AWAY_FROM_ZERO
    )
    assert all(float(text) == float_of(text=text, kind=test_case.kind) for text in found)
    assert test_case.expected_numbers <= set(found)


@pytest.mark.parametrize(
    "test_case",
    (
        CutsTestCase("the text of 0.29", 2, "the shortest text", {"0.29", "-0.29"}),
        CutsTestCase("10 times 2.3 is a whole number", 1, "the product", {"2.3", "-2.3"}),
    ),
    ids=lambda case: case.description,
)
def test_given_another_rule_when_cuts_are_made_then_they_hold_numbers_it_cuts_elsewhere(
    test_case: CutsTestCase,
) -> None:
    cut_elsewhere: set[str] = {
        text
        for text in decimal_cuts(decimals=test_case.decimals, kind=_DOUBLE)
        if rounded_decimals(
            value=float(text),
            decimals=test_case.decimals,
            rule=test_case.rule,
            rounding=TOWARD_ZERO,
        )
        != rounded_decimals(
            value=float(text),
            decimals=test_case.decimals,
            rule=EXACT_NUMBER,
            rounding=TOWARD_ZERO,
        )
    }
    assert test_case.expected_numbers <= cut_elsewhere


@pytest.mark.parametrize(
    "test_case",
    (
        RoundedProductsTestCase(
            "multiplied by 100: decimals just short of their product, and both sides of the end",
            "multiply",
            "1e2",
            {"0.29", "-4.71", "-2.5e-323", "1.7976931348623153e+306", "1.797693134862316e+306"},
        ),
        RoundedProductsTestCase(
            "divided by 1000: below 65000, which 0.001 takes to 65 and 1000 does not",
            "divide",
            "1e3",
            {"64999.99999999999", "-64999.99999999999", "65000.0", "3e-323"},
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_scaled_number_when_rounding_is_tested_then_the_telling_numbers_are_there(
    test_case: RoundedProductsTestCase,
) -> None:
    numbers: tuple[str, ...] = rounded_products(
        operator=test_case.operator,
        constant=Fraction(test_case.constant),
        kind=_DOUBLE,
    )
    assert test_case.expected_numbers <= set(numbers)
