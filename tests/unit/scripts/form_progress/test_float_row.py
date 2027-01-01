"""What two floating-point answers to one row count as."""

from __future__ import annotations

import pytest

from scripts.form_progress._helpers.read import parse_requirements
from scripts.form_progress.main.judging.float_row import float_row
from scripts.form_progress.main.judging.true_to_tree import is_true_to_tree
from scripts.form_progress.models import Requirement
from scripts.form_progress.types import Answer
from tests.unit.scripts.form_progress._test_types import FloatRowTestCase, OwnFloatTestCase

_FILE: str = """
form = "Divide, floating point"

[[requirement]]
warehouse = "clickhouse"
features = ["divide"]
sql = "a / b"
operation = "divide floating-point numbers"
operands = ["a", "b"]
on_zero = "infinity or NaN"
past = "infinity or zero"
types = [
  { a = "float64", b = "float64", result = "float64" },
  { a = [38, 0], b = "float64", as_float = { a = "digits to 64 bits, then divide" }, result = "float64" },
]

[[requirement]]
warehouse = "postgres"
features = ["divide"]
sql = "a / b"
operation = "divide floating-point numbers"
operands = ["a", "b"]
on_zero = "error unless NaN"
past = "error"
types = [{ a = "float32", b = "float32", result = "float32" }]

[[requirement]]
warehouse = "databricks"
features = ["rint"]
sql = "rint(a)"
operation = "round a floating-point number"
operands = ["a"]
rounding = "half to even"
zero = "keeps its sign"
types = [{ a = "float64", result = "float64" }]

[[requirement]]
warehouse = "snowflake"
features = ["round"]
sql = "ROUND(a)"
operation = "round a floating-point number"
operands = ["a"]
rounding = "half away from zero"
zero = "has no sign"
types = [{ a = "float64", result = "float64" }]

[[requirement]]
warehouse = "databricks"
features = ["divide"]
sql = "a / (b / b)"
operation = "divide floating-point numbers"
operands = ["a", { operation = "divide floating-point numbers", operands = ["b", "b"], on_zero = "error", past = "infinity or zero" }]
on_zero = "error"
past = "infinity or zero"
types = [{ a = "float64", b = "float64", inner = "float64", result = "float64" }]

[[requirement]]
warehouse = "databricks"
features = ["divide"]
sql = "a / (b / b), marked"
operation = "divide floating-point numbers"
operands = ["a", { operation = "divide floating-point numbers", operands = ["b", "b"], on_zero = "error", past = "infinity or zero" }]
hides = "beside NULL"
on_zero = "error"
past = "infinity or zero"
types = [{ a = "float64", b = "float64", inner = "float64", result = "float64" }]

[[requirement]]
warehouse = "databricks"
features = ["divide"]
sql = "-a / b"
operation = "divide floating-point numbers"
operands = [{ operation = "negate a whole number", operands = ["a"], past = "error" }, "b"]
on_zero = "error"
past = "infinity or zero"
types = [{ a = "int64", b = "float64", inner = "int64", as_float = { inner = "nearest" }, result = "float64" }]

[[requirement]]
warehouse = "databricks"
features = ["round"]
sql = "round(a, 2)"
operation = "round a floating-point number to decimals"
operands = ["a"]
digits = 2
rule = "the shortest text"
zero = "has no sign"
types = [{ a = "float64", result = "float64" }]
"""
_FLOATS, _LONG_DECIMAL, _SINGLES, _RINT, _ROUND, _NOTICES, _MAY_MISS, _MINUS, _TEXT_ROUND = (
    parse_requirements(_FILE)
)
_LIMITS: list[str] = ["outside what floating point holds"]
_HALVES: list[str] = ["halves of a floating-point number rounded to decimals"]
_LAST_BIT: list[str] = ["last bit of a long ClickHouse number"]
_OUT_OF_RANGE: Answer = {"error": "out of range"}
_BY_ZERO: Answer = {"error": "division by zero"}
_LEAST_WHOLE: str = str(-(2**63))
# 1 more than halfway between 2 to the power 80 and the next 64-bit number. The 1 is lost in 64 binary digits.
_PAST_HALFWAY: str = str(2**80 + 2**27 + 1)
_ROUNDED_TWICE: str = "1.2089258196146292e+24"
_ROUNDED_ONCE: str = "1.2089258196146294e+24"


@pytest.mark.parametrize(
    "test_case",
    (
        FloatRowTestCase(
            "the same",
            _FLOATS,
            ("1", "3"),
            "0.3333333333333333",
            "3.333333333333333e-1",
            [],
            "exact",
        ),
        FloatRowTestCase(
            "the last bit is off",
            _FLOATS,
            ("1", "3"),
            "0.3333333333333333",
            "0.33333333333333337",
            _LIMITS,
            "wrong",
        ),
        FloatRowTestCase(
            "zero without its sign", _FLOATS, ("-0.0", "3"), "-0", "0", _LIMITS, "wrong"
        ),
        FloatRowTestCase(
            "rounded to zero without its sign", _RINT, ("-0.4",), "-0", "0", _LIMITS, "wrong"
        ),
        FloatRowTestCase("two ways to write NaN", _FLOATS, ("0", "0"), "nan", "NaN", [], "exact"),
        FloatRowTestCase(
            "NaN turned into NULL", _FLOATS, ("0", "0"), "nan", None, _LIMITS, "wrong"
        ),
        FloatRowTestCase(
            "too large, which fails there",
            _FLOATS,
            ("1e308", "0.1"),
            "inf",
            _OUT_OF_RANGE,
            _LIMITS,
            "known_difference",
        ),
        FloatRowTestCase(
            "the same without a name", _FLOATS, ("1e308", "0.1"), "inf", _OUT_OF_RANGE, [], "wrong"
        ),
        FloatRowTestCase(
            "infinity divided is not too large",
            _FLOATS,
            ("Infinity", "2"),
            "inf",
            _OUT_OF_RANGE,
            _LIMITS,
            "wrong",
        ),
        FloatRowTestCase(
            "rounded to zero, which fails there",
            _FLOATS,
            ("5e-324", "3"),
            "0",
            _OUT_OF_RANGE,
            _LIMITS,
            "known_difference",
        ),
        FloatRowTestCase(
            "the smallest number is not zero",
            _FLOATS,
            ("5e-324", "1"),
            "5e-324",
            _OUT_OF_RANGE,
            _LIMITS,
            "wrong",
        ),
        FloatRowTestCase(
            "dividing by zero is not a limit",
            _FLOATS,
            ("1", "0"),
            "inf",
            _BY_ZERO,
            _LIMITS,
            "wrong",
        ),
        FloatRowTestCase(
            "the source fails and zero is right",
            _SINGLES,
            ("1.401298464324817e-45", "3"),
            _OUT_OF_RANGE,
            "0.0",
            _LIMITS,
            "known_difference",
            "duckdb",
        ),
        FloatRowTestCase(
            "the source fails and zero has the wrong sign",
            _SINGLES,
            ("1.401298464324817e-45", "3"),
            _OUT_OF_RANGE,
            "-0.0",
            _LIMITS,
            "wrong",
            "duckdb",
        ),
        FloatRowTestCase(
            "32 bits written with more digits",
            _SINGLES,
            ("1", "3"),
            "0.33333334",
            "0.3333333432674408",
            [],
            "exact",
        ),
        FloatRowTestCase(
            "long digits rounded once",
            _LONG_DECIMAL,
            (_PAST_HALFWAY, "1"),
            _ROUNDED_TWICE,
            _ROUNDED_ONCE,
            _LAST_BIT,
            "known_difference",
        ),
        FloatRowTestCase(
            "long digits rounded once without a name",
            _LONG_DECIMAL,
            (_PAST_HALFWAY, "1"),
            _ROUNDED_TWICE,
            _ROUNDED_ONCE,
            _LIMITS,
            "wrong",
        ),
        FloatRowTestCase(
            "another last bit",
            _LONG_DECIMAL,
            (_PAST_HALFWAY, "1"),
            _ROUNDED_TWICE,
            "1.2089258196146297e+24",
            _LAST_BIT,
            "wrong",
        ),
        FloatRowTestCase(
            "NULL where both have to fail",
            _MINUS,
            (_LEAST_WHOLE, "0.0"),
            _OUT_OF_RANGE,
            None,
            ["answer too large for its type"],
            "wrong",
        ),
        FloatRowTestCase(
            "a half that BigQuery rounds down",
            _TEXT_ROUND,
            ("2.675",),
            "2.68",
            "2.67",
            _HALVES,
            "known_difference",
            "bigquery",
        ),
        FloatRowTestCase(
            "the same half without a name",
            _TEXT_ROUND,
            ("2.675",),
            "2.68",
            "2.67",
            [],
            "wrong",
            "bigquery",
        ),
        FloatRowTestCase(
            "a half BigQuery does not round up",
            _TEXT_ROUND,
            ("2.675",),
            "2.68",
            "2.68",
            _HALVES,
            "wrong",
            "bigquery",
        ),
        FloatRowTestCase(
            "the other way from a half",
            _TEXT_ROUND,
            ("2.675",),
            "2.68",
            "2.69",
            _HALVES,
            "wrong",
            "bigquery",
        ),
        FloatRowTestCase(
            "zero with the sign BigQuery keeps",
            _TEXT_ROUND,
            ("-0.0001",),
            "0.0",
            "-0.0",
            _HALVES,
            "known_difference",
            "bigquery",
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_two_answers_when_compared_then_only_a_named_limit_on_that_row_excuses_them(
    test_case: FloatRowTestCase,
) -> None:
    outcome: str = float_row(
        requirement=test_case.requirement,
        row=test_case.row,
        pair=(test_case.own, test_case.theirs),
        differences=test_case.differences,
        target_warehouse=test_case.target,
    )
    assert outcome == test_case.expected_outcome


@pytest.mark.parametrize(
    "test_case",
    (
        OwnFloatTestCase("infinity on zero", _FLOATS, ("1", "-0.0"), "-inf", True),
        OwnFloatTestCase("an error on zero", _FLOATS, ("1", "-0.0"), _BY_ZERO, False),
        OwnFloatTestCase("NaN over zero", _SINGLES, ("NaN", "0"), "NaN", True),
        OwnFloatTestCase("a number over zero", _SINGLES, ("1", "0"), _BY_ZERO, True),
        OwnFloatTestCase("NULL over zero", _SINGLES, (None, "0"), None, True),
        OwnFloatTestCase(
            "digits rounded twice", _LONG_DECIMAL, (_PAST_HALFWAY, "1"), _ROUNDED_TWICE, True
        ),
        OwnFloatTestCase(
            "digits rounded once", _LONG_DECIMAL, (_PAST_HALFWAY, "1"), _ROUNDED_ONCE, False
        ),
        OwnFloatTestCase("a zero that keeps its sign", _RINT, ("-0.4",), "-0.0", True),
        OwnFloatTestCase("a zero that lost its sign", _RINT, ("-0.4",), "0.0", False),
        OwnFloatTestCase("a zero without a sign", _ROUND, ("-0.4",), "0.0", True),
        OwnFloatTestCase("a zero that should have none", _ROUND, ("-0.4",), "-0.0", False),
        OwnFloatTestCase("a half to the even number", _RINT, ("-2.5",), "-2.0", True),
        OwnFloatTestCase("a half away from zero", _ROUND, ("-2.5",), "-3.0", True),
        OwnFloatTestCase(
            "just below a half, which adding a half gets wrong",
            _ROUND,
            ("0.49999999999999994",),
            "0.0",
            True,
        ),
        OwnFloatTestCase("NULL beside a failure", _NOTICES, (None, "0"), None, False),
        OwnFloatTestCase("NULL beside a marked failure", _MAY_MISS, (None, "0"), None, True),
        OwnFloatTestCase("a marked failure without NULL", _MAY_MISS, ("1", "0"), None, False),
        OwnFloatTestCase("NULL beside too large", _MINUS, (_LEAST_WHOLE, None), None, True),
        OwnFloatTestCase("too large without NULL", _MINUS, (_LEAST_WHOLE, "1"), None, False),
        OwnFloatTestCase("infinity stays", _ROUND, ("-Infinity",), "-inf", True),
    ),
    ids=lambda case: case.description,
)
def test_given_a_warehouses_own_answer_when_checked_then_it_must_be_what_the_required_tree_gives(
    test_case: OwnFloatTestCase,
) -> None:
    requirement: Requirement = test_case.requirement
    found: bool = is_true_to_tree(requirement=requirement, row=test_case.row, own=test_case.own)
    assert found is test_case.expected_match
