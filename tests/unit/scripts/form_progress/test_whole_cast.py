"""A cast to a whole number: past its type, cut from a decimal, and of NULL."""

from __future__ import annotations

from typing import Any

import pytest

from scripts.form_progress._helpers.read import parse_requirements
from scripts.form_progress.main.judging.true_to_tree import is_true_to_tree
from scripts.form_progress.main.rows.required_rows import required_rows
from scripts.form_progress.models import Requirement
from tests.unit.scripts.form_progress._test_types import (
    AskedRowTestCase,
    FloatCheckTestCase,
    FloatRowTestCase,
    KeptUnderNullTestCase,
)
from tests.unit.scripts.form_progress.helpers import direction_of, problems_of

_FILE: str = """
form = "Unsigned and 128-bit whole numbers"

[[requirement]]
warehouse = "clickhouse"
features = ["cast"]
sql = "wraps"
operation = "cast to a whole number"
operands = ["a"]
null = "NULL"
types = [{ a = "int64", past = "wraps", result = "uint8" }]

[[requirement]]
warehouse = "clickhouse"
features = ["cast"]
sql = "no NULL"
operation = "cast to a whole number"
operands = ["a"]
null = "error"
types = [{ a = "int64", past = "error", result = "uint8" }]

[[requirement]]
warehouse = "clickhouse"
features = ["cast"]
sql = "cut"
operation = "cast to a whole number"
operands = [
  { operation = "round", operands = ["a"], digits = 0, rounding = "toward zero", past = "error" },
]
null = "NULL"
types = [{ a = [12, 2], inner = [10, 0], past = "error", result = "uint8" }]

[[requirement]]
warehouse = "duckdb"
features = ["cast"]
sql = "or NULL"
operation = "cast to a whole number"
operands = ["a"]
null = "NULL"
types = [{ a = "int64", past = "NULL", result = "uint8" }]

[[requirement]]
warehouse = "clickhouse"
features = ["cast"]
sql = "no NULL + b"
operation = "add whole numbers"
operands = [
  { operation = "cast to a whole number", operands = ["a"], past = "wraps", null = "error" },
  "b",
]
types = [{ a = "int64", b = "int64", inner = "uint8", past = "wraps", result = "int64" }]

[[requirement]]
warehouse = "clickhouse"
features = ["cast"]
sql = "halved"
operation = "divide floating-point numbers"
operands = [
  { operation = "cast to a whole number", operands = ["a"], past = "wraps", null = "error" },
  "2",
]
on_zero = "infinity or NaN"
past = "infinity or zero"
constant_type = "uint8"
types = [
  { a = "int64", inner = "uint8", as_float = { inner = "nearest", "2" = "nearest" }, result = "float64" },
]

[[requirement]]
warehouse = "clickhouse"
features = ["cast"]
sql = "digits"
operation = "digits of a whole number"
operands = [
  { operation = "cast to a whole number", operands = ["a"], past = "wraps", null = "error" },
]
base = 16
below_zero = { bits = 8 }
whole_groups_of = 2
types = [{ a = "int64", inner = "uint8", result = "text" }]

[[requirement]]
warehouse = "clickhouse"
features = ["cast"]
sql = "at least 5"
operation = "greatest"
operands = [
  { operation = "cast to a whole number", operands = ["a"], past = "wraps", null = "NULL" },
  "5",
]
nulls = "skipped"
constant_type = "uint8"
types = [{ a = "int64", inner = "uint8", result = "uint8" }]

[[requirement]]
warehouse = "clickhouse"
features = ["cast"]
sql = "of a divide"
operation = "cast to a whole number"
operands = [
  { operation = "whole-number divide", operands = ["a", "b"], on_zero = "error even for NULL" },
]
null = "error"
types = [{ a = "int64", b = "int64", inner = "int64", past = "wraps", result = "uint8" }]

[[requirement]]
warehouse = "clickhouse"
features = ["cast"]
sql = "hidden"
operation = "cast to a whole number"
operands = [{ operation = "subtract", operands = ["a", "b"] }]
past = "error"
null = "NULL or error"
types = [{ a = [10, 0], b = [10, 0], inner = [18, 0], result = "uint8" }]
"""
_REQUIREMENTS: dict[str, Requirement] = {one.sql: one for one in parse_requirements(_FILE)}
_PAST: dict[str, str] = {"error": "out of range"}
_OF_NULL: dict[str, str] = {"error": "cast of NULL"}
_OVER_ZERO: dict[str, str] = {"error": "division by zero"}
_WRAPPED: str = "ClickHouse answer that wrapped round"
_NO_NULL: str = "ClickHouse cast that fails on NULL"
_LARGE: str = "answer too large for its type"
_COLUMN: dict[str, Any] = {"whole": [64, True]}


@pytest.mark.parametrize(
    "test_case",
    (
        FloatCheckTestCase("the largest", "wraps", ("255",), "255", True),
        FloatCheckTestCase("one more goes round", "wraps", ("256",), "0", True),
        FloatCheckTestCase("and is not itself", "wraps", ("256",), "256", False),
        FloatCheckTestCase("and does not fail", "wraps", ("256",), _PAST, False),
        FloatCheckTestCase("-1 goes round", "wraps", ("-1",), "255", True),
        FloatCheckTestCase("NULL stays", "wraps", (None,), None, True),
        FloatCheckTestCase("NULL does not fail", "wraps", (None,), _OF_NULL, False),
        FloatCheckTestCase("NULL fails", "no NULL", (None,), _OF_NULL, True),
        FloatCheckTestCase("as nothing else", "no NULL", (None,), _PAST, False),
        FloatCheckTestCase("and is not NULL", "no NULL", (None,), None, False),
        FloatCheckTestCase("a number is not NULL", "no NULL", ("7",), _OF_NULL, False),
        FloatCheckTestCase("past the type", "no NULL", ("300",), _PAST, True),
        FloatCheckTestCase("not its number", "no NULL", ("300",), "300", False),
        FloatCheckTestCase("nor what is left", "no NULL", ("300",), "44", False),
        FloatCheckTestCase("cut before the limit", "cut", ("255.99",), "255", True),
        FloatCheckTestCase("and not a failure", "cut", ("255.99",), _PAST, False),
        FloatCheckTestCase("cut up to zero", "cut", ("-0.99",), "0", True),
        FloatCheckTestCase("the first below", "cut", ("-1.00",), _PAST, True),
        FloatCheckTestCase("and above", "cut", ("256.00",), _PAST, True),
        FloatCheckTestCase("NULL past the type", "or NULL", ("256",), None, True),
        FloatCheckTestCase("and no failure", "or NULL", ("256",), _PAST, False),
        FloatCheckTestCase("nor its number", "or NULL", ("256",), "256", False),
        FloatCheckTestCase("before floating point", "halved", ("300",), "22", True),
        FloatCheckTestCase("half of all of it", "halved", ("300",), "150", False),
        FloatCheckTestCase("NULL before it", "halved", (None,), _OF_NULL, True),
        FloatCheckTestCase("its digits", "digits", ("300",), "2C", True),
        FloatCheckTestCase("all its digits", "digits", ("300",), "012C", False),
        FloatCheckTestCase("NULL before digits", "digits", (None,), _OF_NULL, True),
        FloatCheckTestCase("NULL from inside", "of a divide", (None, "1"), _OF_NULL, True),
        FloatCheckTestCase("a failure inside", "of a divide", (None, "0"), _OVER_ZERO, True),
        FloatCheckTestCase("and no NULL", "of a divide", (None, "0"), _OF_NULL, False),
        FloatCheckTestCase("-1 under NULL", "hidden", (None, "1"), _PAST, True),
        FloatCheckTestCase("256 under NULL", "hidden", ("256", None), _PAST, True),
        FloatCheckTestCase("or NULL", "hidden", (None, "1"), None, True),
        FloatCheckTestCase("255 under NULL", "hidden", ("255", None), _PAST, False),
        FloatCheckTestCase("both NULL", "hidden", (None, None), _PAST, False),
        FloatCheckTestCase("not a cast of NULL", "hidden", (None, "1"), _OF_NULL, False),
        FloatCheckTestCase("not a number", "hidden", (None, "1"), "255", False),
        FloatCheckTestCase("nothing hidden", "hidden", ("7", "1"), _PAST, False),
    ),
    ids=lambda case: case.description,
)
def test_given_a_cast_when_its_own_warehouse_answers_then_only_the_stated_rule_is_right(
    test_case: FloatCheckTestCase,
) -> None:
    found: bool = is_true_to_tree(
        requirement=_REQUIREMENTS[test_case.sql], row=test_case.row, own=test_case.own
    )
    assert found is test_case.expected_true


@pytest.mark.parametrize(
    "test_case",
    (
        FloatRowTestCase(
            description="fails for 44",
            requirement=_REQUIREMENTS["wraps"],
            row=("300",),
            own="44",
            theirs=_PAST,
            differences=[_WRAPPED],
            expected_outcome="known_difference",
        ),
        FloatRowTestCase(
            description="unnamed",
            requirement=_REQUIREMENTS["wraps"],
            row=("300",),
            own="44",
            theirs=_PAST,
            differences=[],
            expected_outcome="wrong",
        ),
        FloatRowTestCase(
            description="300 in 8 bits",
            requirement=_REQUIREMENTS["wraps"],
            row=("300",),
            own="44",
            theirs="300",
            differences=[_WRAPPED],
            expected_outcome="wrong",
        ),
        FloatRowTestCase(
            description="the same number",
            requirement=_REQUIREMENTS["wraps"],
            row=("300",),
            own="44",
            theirs="44",
            differences=[_WRAPPED],
            expected_outcome="known_difference",
        ),
        FloatRowTestCase(
            description="NULL for 44",
            requirement=_REQUIREMENTS["wraps"],
            row=("300",),
            own="44",
            theirs=None,
            differences=[_WRAPPED],
            expected_outcome="wrong",
        ),
        FloatRowTestCase(
            description="300 for a failure",
            requirement=_REQUIREMENTS["no NULL"],
            row=("300",),
            own=_PAST,
            theirs="300",
            differences=[_NO_NULL, _LARGE],
            expected_outcome="wrong",
        ),
        FloatRowTestCase(
            description="NULL",
            requirement=_REQUIREMENTS["no NULL"],
            row=(None,),
            own=_OF_NULL,
            theirs=None,
            differences=[_NO_NULL],
            expected_outcome="known_difference",
        ),
        FloatRowTestCase(
            description="NULL, unnamed",
            requirement=_REQUIREMENTS["no NULL"],
            row=(None,),
            own=_OF_NULL,
            theirs=None,
            differences=[],
            expected_outcome="wrong",
        ),
        FloatRowTestCase(
            description="0 for NULL",
            requirement=_REQUIREMENTS["no NULL"],
            row=(None,),
            own=_OF_NULL,
            theirs="0",
            differences=[_NO_NULL],
            expected_outcome="wrong",
        ),
        FloatRowTestCase(
            description="a failure for NULL",
            requirement=_REQUIREMENTS["no NULL"],
            row=(None,),
            own=_OF_NULL,
            theirs=_PAST,
            differences=[_NO_NULL],
            expected_outcome="wrong",
        ),
        FloatRowTestCase(
            description="the other way round",
            requirement=_REQUIREMENTS["wraps"],
            row=(None,),
            own=None,
            theirs=_OF_NULL,
            differences=[_NO_NULL],
            expected_outcome="wrong",
        ),
        FloatRowTestCase(
            description="NULL past the type",
            requirement=_REQUIREMENTS["no NULL"],
            row=("300",),
            own=_PAST,
            theirs=None,
            differences=[_NO_NULL],
            expected_outcome="wrong",
        ),
        FloatRowTestCase(
            description="not where it is a number",
            requirement=_REQUIREMENTS["no NULL"],
            row=("7",),
            own=_OF_NULL,
            theirs=None,
            differences=[_NO_NULL],
            expected_outcome="wrong",
        ),
        FloatRowTestCase(
            description="nor where it may be NULL",
            requirement=_REQUIREMENTS["wraps"],
            row=(None,),
            own=_OF_NULL,
            theirs=None,
            differences=[_NO_NULL],
            expected_outcome="wrong",
        ),
        FloatRowTestCase(
            description="at home",
            requirement=_REQUIREMENTS["no NULL"],
            row=(None,),
            own=_OF_NULL,
            theirs=None,
            differences=[_NO_NULL],
            expected_outcome="wrong",
            target="clickhouse",
        ),
        FloatRowTestCase(
            description="the same at home",
            requirement=_REQUIREMENTS["no NULL"],
            row=(None,),
            own=_OF_NULL,
            theirs=_OF_NULL,
            differences=[],
            expected_outcome="exact",
            target="clickhouse",
        ),
        FloatRowTestCase(
            description="inside a sum",
            requirement=_REQUIREMENTS["no NULL + b"],
            row=(None, "1"),
            own=_OF_NULL,
            theirs=None,
            differences=[_NO_NULL, _WRAPPED],
            expected_outcome="known_difference",
        ),
        FloatRowTestCase(
            description="the other side's NULL",
            requirement=_REQUIREMENTS["no NULL + b"],
            row=("7", None),
            own=_OF_NULL,
            theirs=None,
            differences=[_NO_NULL, _WRAPPED],
            expected_outcome="wrong",
        ),
        FloatRowTestCase(
            description="the sum of 300",
            requirement=_REQUIREMENTS["no NULL + b"],
            row=("300", "1"),
            own="45",
            theirs="301",
            differences=[_NO_NULL, _WRAPPED, _LARGE],
            expected_outcome="wrong",
        ),
        FloatRowTestCase(
            description="half of 300",
            requirement=_REQUIREMENTS["halved"],
            row=("300",),
            own="22",
            theirs="150",
            differences=[_NO_NULL, _WRAPPED],
            expected_outcome="wrong",
        ),
        FloatRowTestCase(
            description="no half of 300",
            requirement=_REQUIREMENTS["halved"],
            row=("300",),
            own="22",
            theirs=_PAST,
            differences=[_NO_NULL, _WRAPPED],
            expected_outcome="known_difference",
        ),
        FloatRowTestCase(
            description="half of NULL",
            requirement=_REQUIREMENTS["halved"],
            row=(None,),
            own=_OF_NULL,
            theirs=None,
            differences=[_NO_NULL, _WRAPPED],
            expected_outcome="known_difference",
        ),
        FloatRowTestCase(
            description="the digits of 300",
            requirement=_REQUIREMENTS["digits"],
            row=("300",),
            own="2C",
            theirs="012C",
            differences=[_NO_NULL, _WRAPPED],
            expected_outcome="wrong",
        ),
        FloatRowTestCase(
            description="those of 44",
            requirement=_REQUIREMENTS["digits"],
            row=("300",),
            own="2C",
            theirs="2C",
            differences=[_NO_NULL, _WRAPPED],
            expected_outcome="wrong",
        ),
        FloatRowTestCase(
            description="none",
            requirement=_REQUIREMENTS["digits"],
            row=("300",),
            own="2C",
            theirs=_PAST,
            differences=[_NO_NULL, _WRAPPED],
            expected_outcome="known_difference",
        ),
        FloatRowTestCase(
            description="none, unnamed",
            requirement=_REQUIREMENTS["digits"],
            row=("300",),
            own="2C",
            theirs=_PAST,
            differences=[_NO_NULL],
            expected_outcome="wrong",
        ),
        FloatRowTestCase(
            description="the digits of NULL",
            requirement=_REQUIREMENTS["digits"],
            row=(None,),
            own=_OF_NULL,
            theirs=None,
            differences=[_NO_NULL, _WRAPPED],
            expected_outcome="known_difference",
        ),
        FloatRowTestCase(
            description="digits for NULL",
            requirement=_REQUIREMENTS["digits"],
            row=(None,),
            own=_OF_NULL,
            theirs="00",
            differences=[_NO_NULL, _WRAPPED],
            expected_outcome="wrong",
        ),
        FloatRowTestCase(
            description="a failure where 5 is greater",
            requirement=_REQUIREMENTS["at least 5"],
            row=("256",),
            own="5",
            theirs=_PAST,
            differences=[_WRAPPED],
            expected_outcome="known_difference",
        ),
        FloatRowTestCase(
            description="the same 5",
            requirement=_REQUIREMENTS["at least 5"],
            row=("256",),
            own="5",
            theirs="5",
            differences=[_WRAPPED],
            expected_outcome="known_difference",
        ),
        FloatRowTestCase(
            description="256 is greater",
            requirement=_REQUIREMENTS["at least 5"],
            row=("256",),
            own="5",
            theirs="256",
            differences=[_WRAPPED],
            expected_outcome="wrong",
        ),
        FloatRowTestCase(
            description="not what the source gives",
            requirement=_REQUIREMENTS["at least 5"],
            row=("256",),
            own="7",
            theirs=_PAST,
            differences=[_WRAPPED],
            expected_outcome="wrong",
        ),
        FloatRowTestCase(
            description="a failure of a number that fits",
            requirement=_REQUIREMENTS["at least 5"],
            row=("255",),
            own="255",
            theirs=_PAST,
            differences=[_WRAPPED],
            expected_outcome="wrong",
        ),
        FloatRowTestCase(
            description="beside NULL",
            requirement=_REQUIREMENTS["no NULL + b"],
            row=("300", None),
            own=None,
            theirs=_PAST,
            differences=[_NO_NULL, _WRAPPED],
            expected_outcome="known_difference",
        ),
        FloatRowTestCase(
            description="beside NULL, unnamed",
            requirement=_REQUIREMENTS["no NULL + b"],
            row=("300", None),
            own=None,
            theirs=_PAST,
            differences=[_NO_NULL],
            expected_outcome="wrong",
        ),
        FloatRowTestCase(
            description="no failure beside NULL",
            requirement=_REQUIREMENTS["no NULL + b"],
            row=("7", None),
            own=None,
            theirs=_PAST,
            differences=[_NO_NULL, _WRAPPED],
            expected_outcome="wrong",
        ),
        FloatRowTestCase(
            description="NULL beside another failure",
            requirement=_REQUIREMENTS["of a divide"],
            row=(None, "0"),
            own=_OVER_ZERO,
            theirs=None,
            differences=[_NO_NULL, _WRAPPED],
            expected_outcome="wrong",
        ),
        FloatRowTestCase(
            description="NULL for a hidden failure",
            requirement=_REQUIREMENTS["hidden"],
            row=(None, "1"),
            own=_PAST,
            theirs=None,
            differences=[_NO_NULL],
            expected_outcome="known_difference",
        ),
        FloatRowTestCase(
            description="NULL for a hidden failure, unnamed",
            requirement=_REQUIREMENTS["hidden"],
            row=(None, "1"),
            own=_PAST,
            theirs=None,
            differences=[_LARGE],
            expected_outcome="wrong",
        ),
        FloatRowTestCase(
            description="a number for a hidden failure",
            requirement=_REQUIREMENTS["hidden"],
            row=(None, "1"),
            own=_PAST,
            theirs="255",
            differences=[_NO_NULL, _LARGE],
            expected_outcome="wrong",
        ),
        FloatRowTestCase(
            description="a failure for NULL above nothing hidden",
            requirement=_REQUIREMENTS["hidden"],
            row=("255", None),
            own=None,
            theirs=_PAST,
            differences=[_NO_NULL, _LARGE],
            expected_outcome="wrong",
        ),
        FloatRowTestCase(
            description="a hidden failure the other way round",
            requirement=_REQUIREMENTS["hidden"],
            row=(None, "1"),
            own=None,
            theirs=_PAST,
            differences=[_NO_NULL, _LARGE],
            expected_outcome="wrong",
        ),
        FloatRowTestCase(
            description="NULL for a failure that is not hidden",
            requirement=_REQUIREMENTS["hidden"],
            row=("256", "0"),
            own=_PAST,
            theirs=None,
            differences=[_NO_NULL],
            expected_outcome="wrong",
        ),
        FloatRowTestCase(
            description="NULL for a failure where the hidden number fits",
            requirement=_REQUIREMENTS["hidden"],
            row=("255", None),
            own=_PAST,
            theirs=None,
            differences=[_NO_NULL],
            expected_outcome="wrong",
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_cast_when_another_warehouse_answers_then_it_fails_past_the_type_or_gives_null(
    test_case: FloatRowTestCase,
) -> None:
    assert direction_of(test_case=test_case, column=_COLUMN) == test_case.expected_outcome


@pytest.mark.parametrize(
    "test_case",
    (
        AskedRowTestCase("the largest", "wraps", ("255",)),
        AskedRowTestCase("the next", "wraps", ("256",)),
        AskedRowTestCase("the first below", "wraps", ("-1",)),
        AskedRowTestCase("round once more", "wraps", ("511",)),
        AskedRowTestCase("NULL", "wraps", (None,)),
        AskedRowTestCase("the last that is cut to fit", "cut", ("255.99",)),
        AskedRowTestCase("a half above the largest", "cut", ("255.50",)),
        AskedRowTestCase("the last cut to zero", "cut", ("-0.99",)),
        AskedRowTestCase("beside NULL", "no NULL + b", ("256", None)),
        AskedRowTestCase("inside a divide", "halved", ("256",)),
    ),
    ids=lambda case: case.description,
)
def test_given_a_cast_when_rows_are_asked_then_both_sides_of_each_end_are(
    test_case: AskedRowTestCase,
) -> None:
    assert test_case.expected_row in required_rows(_REQUIREMENTS[test_case.sql])


@pytest.mark.parametrize(
    "test_case",
    (
        KeptUnderNullTestCase("0 was measured", "hidden", "0", False),
        KeptUnderNullTestCase("something else was", "hidden", "9999", True),
        KeptUnderNullTestCase("nothing was", "hidden", None, True),
        KeptUnderNullTestCase("nothing depends on it", "no NULL", None, False),
    ),
    ids=lambda case: case.description,
)
def test_given_a_cast_when_what_is_kept_under_null_matters_then_it_must_have_been_measured(
    test_case: KeptUnderNullTestCase,
) -> None:
    found: str = f"kept under NULL there is {test_case.under_null}"
    problems: tuple[str, ...] = problems_of(
        requirement=_REQUIREMENTS[test_case.sql], under_null=test_case.under_null
    )
    assert any(found in one for one in problems) is test_case.expected_problem
