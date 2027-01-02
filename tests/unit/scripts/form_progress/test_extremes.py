"""The greatest and the least of several numbers."""

from __future__ import annotations

from fractions import Fraction

import pytest

from scripts.form_progress._helpers.floats import float_answer
from scripts.form_progress._helpers.meaning import right_answer
from scripts.form_progress._helpers.read import parse_requirements
from scripts.form_progress.main.judging.too_large_elsewhere import is_too_large_elsewhere
from scripts.form_progress.main.rows.required_rows import required_rows
from scripts.form_progress.models import Requirement, Worked
from tests.unit.scripts.form_progress._test_types import (
    ExtremeRowTestCase,
    ExtremeTestCase,
    FloatExtremeTestCase,
    LosingSideTestCase,
)

_FILE: str = """
form = "Greatest, skipping NULLs"

[[requirement]]
warehouse = "duckdb"
features = ["greatest"]
sql = "greatest(a, b)"
operation = "greatest"
operands = ["a", "b"]
nulls = "skipped"
types = [{ a = [10, 2], b = [4, 3], result = [4, 3] }]

[[requirement]]
warehouse = "bigquery"
features = ["greatest"]
sql = "GREATEST(a, b)"
operation = "greatest"
operands = ["a", "b"]
nulls = "NULL if any"
types = [{ a = [38, 0], b = [38, 10], result = [76, 38] }]

[[requirement]]
warehouse = "snowflake"
features = ["least"]
sql = "LEAST(a, 7)"
operation = "least"
operands = ["a", "7"]
constant_type = [1, 0]
nulls = "NULL if any"
types = [{ a = [10, 2], result = [10, 2] }]

[[requirement]]
warehouse = "duckdb"
features = ["greatest"]
sql = "greatest of floats"
operation = "greatest floating-point number"
operands = ["a", "b"]
nulls = "skipped"
nan = "wins"
types = [{ a = "float64", b = "float64", result = "float64" }]

[[requirement]]
warehouse = "duckdb"
features = ["least"]
sql = "least of floats"
operation = "least floating-point number"
operands = ["a", "b"]
nulls = "NULL if any"
nan = "skipped"
types = [{ a = "float64", b = "float64", result = "float64" }]

[[requirement]]
warehouse = "clickhouse"
features = ["max2"]
sql = "max2 of floats"
operation = "greatest floating-point number"
operands = ["b", "a"]
nulls = "NULL if any"
nan = "gives the first side"
types = [{ a = "float64", b = "float64", result = "float64" }]

[[requirement]]
warehouse = "clickhouse"
features = ["max2"]
sql = "max2 of whole numbers"
operation = "greatest floating-point number"
operands = ["b", "a"]
nulls = "NULL if any"
nan = "gives the first side"
types = [{ a = "int64", b = "int64", as_float = { a = "nearest", b = "nearest" }, result = "float64" }]
"""
_REQUIREMENTS: dict[str, Requirement] = {one.sql: one for one in parse_requirements(_FILE)}
_SKIPS: str = "greatest(a, b)"
_KEEPS: str = "GREATEST(a, b)"
_WINS: str = "greatest of floats"
_LEAST: str = "least of floats"
_SECOND: str = "max2 of floats"
# Beside ten decimals, 38 digits leave 28 before the point.
_PAST: str = f"-1{'0' * 28}"
_HELD: str = f"-{'9' * 28}"


@pytest.mark.parametrize(
    "test_case",
    (
        ExtremeTestCase("the greater", _SKIPS, ("-2.00", "-1.500"), Fraction(-3, 2), False),
        ExtremeTestCase("a NULL left out", _SKIPS, (None, "-1.500"), Fraction(-3, 2), False),
        ExtremeTestCase("only NULLs", _SKIPS, (None, None), None, False),
        ExtremeTestCase("a NULL kept", _KEEPS, (None, "1.0000000000"), None, False),
        ExtremeTestCase(
            "a side past the type that is not the answer",
            _SKIPS,
            ("-10.00", "1.000"),
            Fraction(1),
            True,
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_exact_numbers_when_the_greatest_is_worked_out_then_nulls_and_types_are_followed(
    test_case: ExtremeTestCase,
) -> None:
    found: Worked = right_answer(requirement=_REQUIREMENTS[test_case.sql], row=test_case.row)
    assert (found.number, found.too_large) == (
        test_case.expected_number,
        test_case.expected_too_large,
    )


@pytest.mark.parametrize(
    "test_case",
    (
        FloatExtremeTestCase("NaN is greater than infinity", _WINS, ("nan", "inf"), "nan"),
        FloatExtremeTestCase("NaN beside NULL", _WINS, (None, "nan"), "nan"),
        FloatExtremeTestCase("NaN left out", _LEAST, ("nan", "3.0"), "3.0"),
        FloatExtremeTestCase("only NaN", _LEAST, ("nan", "nan"), "nan"),
        FloatExtremeTestCase("NULL kept beside NaN", _LEAST, (None, "nan"), "None"),
        FloatExtremeTestCase("0 before -0", _WINS, ("0.0", "-0.0"), "0.0"),
        FloatExtremeTestCase("-0 before 0", _WINS, ("-0.0", "0.0"), "-0.0"),
        FloatExtremeTestCase("NaN on the right wins", _SECOND, ("3.0", "nan"), "nan"),
        FloatExtremeTestCase("NaN on the left does not", _SECOND, ("nan", "3.0"), "3.0"),
        FloatExtremeTestCase("NULL beside such a NaN", _SECOND, (None, "nan"), "None"),
        FloatExtremeTestCase("the right one of 0 and -0", _SECOND, ("0.0", "-0.0"), "-0.0"),
        FloatExtremeTestCase("the greater on the left", _SECOND, ("3.0", "1.0"), "3.0"),
        FloatExtremeTestCase("the least of 0 and -0", _LEAST, ("0.0", "-0.0"), "0.0"),
    ),
    ids=lambda case: case.description,
)
def test_given_floating_point_when_the_extreme_is_worked_out_then_nan_and_the_first_zero_are_kept(
    test_case: FloatExtremeTestCase,
) -> None:
    requirement: Requirement = _REQUIREMENTS[test_case.sql]
    found: float | None = float_answer(requirement=requirement, row=test_case.row).number
    assert repr(found) == test_case.expected_answer


@pytest.mark.parametrize(
    "test_case",
    (
        ExtremeRowTestCase("the largest both hold", _SKIPS, ("9.99", "9.990")),
        ExtremeRowTestCase("one last digit apart", _SKIPS, ("9.99", "9.991")),
        ExtremeRowTestCase("the written number", "LEAST(a, 7)", ("7.00",)),
        ExtremeRowTestCase("just above it", "LEAST(a, 7)", ("7.01",)),
        ExtremeRowTestCase("NaN beside NULL", _WINS, (None, "nan")),
        ExtremeRowTestCase("-0 before 0", _WINS, ("-0.0", "0.0")),
        ExtremeRowTestCase(
            "a whole number between two 64-bit ones, beside the type's own end",
            "max2 of whole numbers",
            ("-13215524151687211", "-9223372036854775808"),
        ),
        ExtremeRowTestCase("next to one", _WINS, ("1.0", "1.0000000000000002")),
    ),
    ids=lambda case: case.description,
)
def test_given_a_greatest_or_a_least_when_rows_are_asked_for_then_equal_and_closest_numbers_are(
    test_case: ExtremeRowTestCase,
) -> None:
    assert test_case.expected_row in required_rows(_REQUIREMENTS[test_case.sql])


@pytest.mark.parametrize(
    "test_case",
    (
        LosingSideTestCase("one digit too many on Databricks", "databricks", _PAST, True),
        LosingSideTestCase("the most digits there", "databricks", _HELD, False),
        LosingSideTestCase("one digit too many on Snowflake", "snowflake", _PAST, True),
        LosingSideTestCase("one digit too many on DuckDB", "duckdb", _PAST, True),
        LosingSideTestCase("PostgreSQL holds it", "postgres", _PAST, False),
    ),
    ids=lambda case: case.description,
)
def test_given_a_side_that_is_not_the_answer_when_it_fails_elsewhere_then_only_a_long_one_is_excused(
    test_case: LosingSideTestCase,
) -> None:
    found: bool = is_too_large_elsewhere(
        requirement=_REQUIREMENTS[_KEEPS],
        row=(test_case.losing, "1.0000000000"),
        pair=("1", {"error": "out of range"}),
        target=test_case.target,
    )
    assert found is test_case.expected_excused
