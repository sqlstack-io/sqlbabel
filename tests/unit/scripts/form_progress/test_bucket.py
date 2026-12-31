"""How many of a list of bounds a number has reached."""

from __future__ import annotations

import pytest

from scripts.form_progress._helpers.read import parse_requirements
from scripts.form_progress._helpers.trees import is_expected
from scripts.form_progress.main.judging.true_to_tree import is_true_to_tree
from scripts.form_progress.main.rows.required_rows import required_rows
from scripts.form_progress.models import Requirement
from tests.unit.scripts.form_progress._test_types import (
    AskedRowTestCase,
    FloatCheckTestCase,
    FloatRowTestCase,
    NestedTestCase,
)
from tests.unit.scripts.form_progress.helpers import direction_of

_FILE: str = """
form = "Bucket number from a list of bounds"

[[requirement]]
warehouse = "postgres"
features = ["width_bucket"]
sql = "whole"
operation = "bucket from a list of bounds"
operands = ["a", "1", "5", "5", "10"]
types = [{ a = "int32", result = "int32" }]

[[requirement]]
warehouse = "postgres"
features = ["width_bucket"]
sql = "finer than the column"
operation = "bucket from a list of bounds"
operands = ["a", "-1.234", "1.234"]
types = [{ a = [4, 2], result = "int32" }]

[[requirement]]
warehouse = "postgres"
features = ["width_bucket"]
sql = "NaN is last"
operation = "bucket of a floating-point number from a list of bounds"
constant_type = "float64"
operands = ["a", "0.0", "0.7"]
nan = "the last bucket"
types = [{ a = "float64", result = "int32" }]

[[requirement]]
warehouse = "bigquery"
features = ["range_bucket"]
sql = "NaN is NULL"
operation = "bucket of a floating-point number from a list of bounds"
constant_type = "float64"
operands = ["a", "0.0", "0.7"]
nan = "NULL"
types = [{ a = "float64", result = "int64" }]

[[requirement]]
warehouse = "postgres"
features = ["width_bucket"]
sql = "of a sum"
operation = "bucket from a list of bounds"
operands = [{ operation = "add whole numbers", operands = ["a", "b"] }, "-2147483648", "0", "2147483648"]
types = [{ a = "int32", b = "int32", inner = "int32", result = "int32" }]

[[requirement]]
warehouse = "postgres"
features = ["width_bucket"]
sql = "back in range"
operation = "bucket from a list of bounds"
operands = [
  { operation = "subtract whole numbers", operands = [
    { operation = "add whole numbers", operands = ["a", "b"] },
    "b",
  ] },
  "-1",
  "1",
]
types = [{ a = "int32", b = "int32", innermost = "int32", inner = "int32", result = "int32" }]
"""
_REQUIREMENTS: dict[str, Requirement] = {one.sql: one for one in parse_requirements(_FILE)}
_PAST: dict[str, str] = {"error": "out of range"}
_NAMED: list[str] = ["answer too large for its type"]
_SUM: Requirement = _REQUIREMENTS["of a sum"]
_BACK: Requirement = _REQUIREMENTS["back in range"]
_LARGEST: tuple[str, str] = ("2147483647", "1")
_LOWEST: tuple[str, str] = ("-2147483648", "-1")
_ZERO: tuple[str, str] = ("0", "2147483647")


@pytest.mark.parametrize(
    "test_case",
    (
        FloatCheckTestCase("below them all", "whole", ("0",), "0", True),
        FloatCheckTestCase("a bound is reached", "whole", ("1",), "1", True),
        FloatCheckTestCase("equal bounds each count", "whole", ("5",), "3", True),
        FloatCheckTestCase("not only once", "whole", ("5",), "2", False),
        FloatCheckTestCase("the last bound", "whole", ("10",), "4", True),
        FloatCheckTestCase("NULL stays", "whole", (None,), None, True),
        FloatCheckTestCase("NULL is in no bucket", "whole", (None,), "0", False),
        FloatCheckTestCase("a bound is not rounded", "finer than the column", ("1.23",), "1", True),
        FloatCheckTestCase("the next one", "finer than the column", ("1.24",), "2", True),
        FloatCheckTestCase("nor cut below zero", "finer than the column", ("-1.23",), "1", True),
        FloatCheckTestCase("-0 is 0", "NaN is last", ("-0.0",), "1", True),
        FloatCheckTestCase("just below", "NaN is last", ("0.6999999999999998",), "1", True),
        FloatCheckTestCase("infinity", "NaN is last", ("inf",), "2", True),
        FloatCheckTestCase("NaN is the greatest", "NaN is last", ("nan",), "2", True),
        FloatCheckTestCase("and not NULL", "NaN is last", ("nan",), None, False),
        FloatCheckTestCase("NaN has none", "NaN is NULL", ("nan",), None, True),
        FloatCheckTestCase("and is not last", "NaN is NULL", ("nan",), "2", False),
    ),
    ids=lambda case: case.description,
)
def test_given_a_bucket_when_its_own_warehouse_answers_then_only_the_count_of_bounds_is_right(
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
            "its bucket", _SUM, _LARGEST, _PAST, "3", _NAMED, "overflow_differs", "duckdb"
        ),
        FloatRowTestCase("not named", _SUM, _LARGEST, _PAST, "3", [], "wrong", "duckdb"),
        FloatRowTestCase(
            "the bucket it wraps to", _SUM, _LARGEST, _PAST, "1", _NAMED, "wrong", "duckdb"
        ),
        FloatRowTestCase(
            "the bucket of the largest", _SUM, _LARGEST, _PAST, "2", _NAMED, "wrong", "duckdb"
        ),
        FloatRowTestCase("NULL", _SUM, _LARGEST, _PAST, None, _NAMED, "wrong", "duckdb"),
        FloatRowTestCase(
            "its bucket below", _SUM, _LOWEST, _PAST, "0", _NAMED, "overflow_differs", "duckdb"
        ),
        FloatRowTestCase(
            "the bucket of the lowest", _SUM, _LOWEST, _PAST, "1", _NAMED, "wrong", "duckdb"
        ),
        FloatRowTestCase(
            "a sum that fits must agree",
            _SUM,
            ("2147483647", "0"),
            "2",
            "3",
            _NAMED,
            "wrong",
            "duckdb",
        ),
        FloatRowTestCase(
            "back in range",
            _BACK,
            ("5", "2147483647"),
            _PAST,
            "2",
            _NAMED,
            "overflow_differs",
            "duckdb",
        ),
        FloatRowTestCase(
            "back to another bucket",
            _BACK,
            ("5", "2147483647"),
            _PAST,
            "1",
            _NAMED,
            "wrong",
            "duckdb",
        ),
        FloatRowTestCase("never out of range", _BACK, _ZERO, "1", "2", _NAMED, "wrong", "duckdb"),
    ),
    ids=lambda case: case.description,
)
def test_given_a_sum_too_large_when_a_target_gives_its_bucket_then_only_the_right_one_may_differ(
    test_case: FloatRowTestCase,
) -> None:
    outcome: str = direction_of(test_case=test_case, column={"whole": [32, True]})
    assert outcome == test_case.expected_outcome


@pytest.mark.parametrize(
    "test_case",
    (
        NestedTestCase("as required", {}, True),
        NestedTestCase("bounds rounded to the column", {"bounds": [3, 2]}, False),
        NestedTestCase("one bound missing", {"operands": [{"column": "a"}]}, False),
    ),
    ids=lambda case: case.description,
)
def test_given_a_tree_when_its_bounds_are_not_those_asked_then_it_is_not_expected(
    test_case: NestedTestCase,
) -> None:
    tree: dict[str, object] = {
        "operation": "bucket from a list of bounds",
        "value": [4, 2],
        "bounds": [4, 3],
        "result": "int32",
        "operands": [
            {"column": "a"},
            {"unscaled": "-1234", "scale": 3},
            {"unscaled": "1234", "scale": 3},
        ],
    }
    requirement: Requirement = _REQUIREMENTS["finer than the column"]
    found: bool = is_expected(tree=tree | test_case.tree, requirement=requirement)
    assert found is test_case.expected_match


@pytest.mark.parametrize(
    "test_case",
    (
        AskedRowTestCase("the last below a finer bound", "finer than the column", ("1.23",)),
        AskedRowTestCase("the first past it", "finer than the column", ("1.24",)),
        AskedRowTestCase("below zero", "finer than the column", ("-1.24",)),
        AskedRowTestCase("and past it", "finer than the column", ("-1.23",)),
        AskedRowTestCase("a whole number's bound", "whole", ("10",)),
        AskedRowTestCase("the one before", "whole", ("9",)),
        AskedRowTestCase("the last float below", "NaN is last", ("0.6999999999999998",)),
        AskedRowTestCase("the bound", "NaN is last", ("0.7",)),
        AskedRowTestCase("the next float", "NaN is last", ("0.7000000000000001",)),
        AskedRowTestCase("NaN", "NaN is last", ("nan",)),
    ),
    ids=lambda case: case.description,
)
def test_given_bounds_when_rows_are_asked_then_both_sides_of_each_are(
    test_case: AskedRowTestCase,
) -> None:
    assert test_case.expected_row in required_rows(_REQUIREMENTS[test_case.sql])
