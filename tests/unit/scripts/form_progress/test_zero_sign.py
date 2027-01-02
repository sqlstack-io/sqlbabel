"""When BigQuery may give a zero the other sign, and what that changes."""

from __future__ import annotations

from dataclasses import replace
from typing import Any

import pytest

from scripts.form_progress._helpers.trees import is_expected
from scripts.form_progress.main.judging.true_to_tree import is_true_to_tree
from scripts.form_progress.main.zeros.zero_sign_names import zero_sign_names
from scripts.form_progress.models import Requirement, Step
from scripts.form_requirements.models import FloatType
from tests.unit.scripts.form_progress._test_types import (
    FloatRowTestCase,
    OwnFloatTestCase,
    ZeroSignPowerTestCase,
    ZeroSignTreeTestCase,
)
from tests.unit.scripts.form_progress.helpers import (
    multiplied,
    named_direction_of,
    one_over,
    plus_zero,
    to_the_power,
)

_DOUBLE: FloatType = FloatType(64)
_ROUND: Step = Step(
    "round a floating-point number",
    ("a",),
    _DOUBLE,
    {"rounding": "half away from zero", "zero": "keeps its sign"},
)


_ROUNDED: Requirement = Requirement(
    form="Round",
    warehouse="bigquery",
    features=("round",),
    sql="ROUND(a)",
    asks=_ROUND,
    columns={"a": _DOUBLE},
    constant_type=_DOUBLE,
    answer_type=_DOUBLE,
)
_UNDER: Requirement = replace(_ROUNDED, sql="IEEE_DIVIDE(1, ROUND(a))", asks=one_over(_ROUND))
_ADDED_AFTER: Requirement = replace(
    _ROUNDED, sql="IEEE_DIVIDE(1, ROUND(a)) + 0", asks=plus_zero(one_over(_ROUND))
)
_ADDED_BEFORE: Requirement = replace(
    _ROUNDED, sql="IEEE_DIVIDE(1, ROUND(a) + 0)", asks=one_over(plus_zero(_ROUND))
)
_FROM_DUCKDB: Requirement = replace(_UNDER, warehouse="duckdb", sql="1 / round(a)")
_SIZE: Step = Step("absolute value of a floating-point number", ("a",), _DOUBLE, {})
_UNDER_SIZE: Requirement = replace(
    _ROUNDED,
    sql="IEEE_DIVIDE(1, ROUND(ABS(a)))",
    asks=one_over(replace(_ROUND, operands=(_SIZE,))),
)
_SQUARE: Requirement = replace(_ROUNDED, sql="a * a", asks=multiplied("a", "a"))
_PRODUCT: Requirement = replace(
    _ROUNDED, sql="a * b", asks=multiplied("a", "b"), columns={"a": _DOUBLE, "b": _DOUBLE}
)
_LIMITS: str = "outside what floating point holds"
_OVERFLOW: dict[str, str] = {"error": "out of range"}
_ZERO: str = "sign of a zero on BigQuery"
_INSIDE: str = "number changed by the sign of a zero on BigQuery"
_BOTH: list[str] = [_INSIDE, _ZERO]
_KNOWN: str = "known_difference"
_MARK: str = "zero that may lose its sign"
_TREE: dict[str, Any] = {
    "operation": "round a floating-point number",
    "operands": [{"column": "a"}],
    "result": "float64",
    "rounding": "half away from zero",
    "zero": "keeps its sign",
}


@pytest.mark.parametrize(
    "test_case",
    (
        FloatRowTestCase(
            "BigQuery lost it", _ROUNDED, ("-0.3",), "0.0", "-0.0", [_ZERO], _KNOWN, "duckdb"
        ),
        FloatRowTestCase(
            "it gave one", _ROUNDED, ("0.3",), "-0.0", "0.0", [_ZERO], _KNOWN, "duckdb"
        ),
        FloatRowTestCase(
            "no answer shows it", _ROUNDED, ("-0.3",), "-0.0", "-0.0", [_ZERO], _KNOWN, "duckdb"
        ),
        FloatRowTestCase(
            "it is not named", _ROUNDED, ("-0.3",), "-0.0", "-0.0", [], "wrong", "duckdb"
        ),
        FloatRowTestCase(
            "too much is named", _ROUNDED, ("-0.3",), "-0.0", "-0.0", _BOTH, "wrong", "duckdb"
        ),
        FloatRowTestCase(
            "the other side lost it", _ROUNDED, ("-0.3",), "-0.0", "0.0", [_ZERO], "wrong", "duckdb"
        ),
        FloatRowTestCase(
            "another number for a zero",
            _ROUNDED,
            ("-0.3",),
            "1.0",
            "-0.0",
            [_ZERO],
            "wrong",
            "duckdb",
        ),
        FloatRowTestCase(
            "another sign for a number",
            _ROUNDED,
            ("-0.6",),
            "1.0",
            "-1.0",
            [_ZERO],
            "wrong",
            "duckdb",
        ),
        FloatRowTestCase(
            "the infinity of a lost sign", _UNDER, ("-0.3",), "inf", "-inf", _BOTH, _KNOWN, "duckdb"
        ),
        FloatRowTestCase(
            "only the zero is named", _UNDER, ("-0.3",), "inf", "-inf", [_ZERO], "wrong", "duckdb"
        ),
        FloatRowTestCase(
            "the other side's infinity", _UNDER, ("-0.3",), "-inf", "inf", _BOTH, "wrong", "duckdb"
        ),
        FloatRowTestCase(
            "both sides' infinity", _UNDER, ("-0.3",), "inf", "inf", _BOTH, "wrong", "duckdb"
        ),
        FloatRowTestCase(
            "infinity over a number", _UNDER, ("-0.6",), "inf", "-1.0", _BOTH, "wrong", "duckdb"
        ),
        FloatRowTestCase(
            "a failure",
            _UNDER,
            ("-0.3",),
            {"error": "division by zero"},
            "-inf",
            _BOTH,
            "wrong",
            "duckdb",
        ),
        FloatRowTestCase(
            "to BigQuery", _FROM_DUCKDB, ("-0.3",), "-inf", "inf", _BOTH, _KNOWN, "bigquery"
        ),
        FloatRowTestCase(
            "to BigQuery, the source's",
            _FROM_DUCKDB,
            ("-0.3",),
            "inf",
            "-inf",
            _BOTH,
            "wrong",
            "bigquery",
        ),
        FloatRowTestCase(
            "without BigQuery", _FROM_DUCKDB, ("-0.3",), "-inf", "-inf", _BOTH, "wrong", "snowflake"
        ),
        FloatRowTestCase(
            "0 added too late", _ADDED_AFTER, ("-0.3",), "inf", "-inf", [_INSIDE], _KNOWN, "duckdb"
        ),
        FloatRowTestCase(
            "0 added in time", _ADDED_BEFORE, ("-0.3",), "-inf", "inf", [_ZERO], "wrong", "duckdb"
        ),
        FloatRowTestCase(
            "a size has no sign to lose",
            _UNDER_SIZE,
            ("-0.3",),
            "-inf",
            "inf",
            _BOTH,
            "wrong",
            "duckdb",
        ),
        FloatRowTestCase(
            "nor has a square", _SQUARE, ("1e-200",), "-0.0", "0.0", [_ZERO], "wrong", "duckdb"
        ),
        FloatRowTestCase(
            "a product has",
            _PRODUCT,
            ("1e-200", "1e-200"),
            "-0.0",
            "0.0",
            [_ZERO],
            _KNOWN,
            "duckdb",
        ),
        FloatRowTestCase(
            "PostgreSQL still fails on a number too small",
            _PRODUCT,
            ("0.1", "5e-324"),
            "-0.0",
            _OVERFLOW,
            [_ZERO, _LIMITS],
            _KNOWN,
            "postgres",
        ),
        FloatRowTestCase(
            "a lost sign does not excuse it",
            _PRODUCT,
            ("0.1", "5e-324"),
            "-0.0",
            "0.0",
            [_ZERO, _LIMITS],
            "wrong",
            "postgres",
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_zero_with_the_other_sign_when_compared_then_only_bigquery_may_have_it(
    test_case: FloatRowTestCase,
) -> None:
    found: str = named_direction_of(test_case=test_case, column={"float": 64})

    assert found == test_case.expected_outcome


@pytest.mark.parametrize(
    "test_case",
    (
        ZeroSignTreeTestCase("marked", {"operation": _MARK, "operands": [_TREE]}, "bigquery", True),
        ZeroSignTreeTestCase("the mark is missing", _TREE, "bigquery", False),
        ZeroSignTreeTestCase(
            "marked on another warehouse",
            {"operation": _MARK, "operands": [_TREE]},
            "duckdb",
            False,
        ),
        ZeroSignTreeTestCase("no mark is needed there", _TREE, "duckdb", True),
    ),
    ids=lambda case: case.description,
)
def test_given_a_rounding_when_read_then_only_bigquerys_has_the_mark(
    test_case: ZeroSignTreeTestCase,
) -> None:
    requirement: Requirement = replace(_ROUNDED, warehouse=test_case.warehouse)

    found: bool = is_expected(tree=test_case.tree, requirement=requirement)

    assert found is test_case.expected_match


@pytest.mark.parametrize(
    "test_case",
    (
        OwnFloatTestCase("BigQuery", _UNDER, ("-0.3",), "inf", True),
        OwnFloatTestCase("no other warehouse", _FROM_DUCKDB, ("-0.3",), "inf", False),
        OwnFloatTestCase("nor over a number", _UNDER, ("-0.6",), "inf", False),
    ),
    ids=lambda case: case.description,
)
def test_given_a_warehouses_own_answer_when_its_zero_has_the_other_sign_then_only_bigquerys_is_kept(
    test_case: OwnFloatTestCase,
) -> None:
    found: bool = is_true_to_tree(
        requirement=test_case.requirement, row=test_case.row, own=test_case.own
    )

    assert found is test_case.expected_match


@pytest.mark.parametrize(
    "test_case",
    (
        ZeroSignPowerTestCase("-1", "-1.00000000000000001", {_ZERO, _INSIDE}),
        ZeroSignPowerTestCase("-1 from the other side", "-0.99999999999999999", {_ZERO, _INSIDE}),
        ZeroSignPowerTestCase("3", "3.00000000000000001", {_ZERO}),
        ZeroSignPowerTestCase("a fraction", "-1.000000000000001", set()),
        ZeroSignPowerTestCase("an even number", "-2e0", set()),
        ZeroSignPowerTestCase("a half", "-0.5e0", set()),
        ZeroSignPowerTestCase("a column", "a", {_ZERO, _INSIDE}),
    ),
    ids=lambda case: case.description,
)
def test_given_a_power_when_its_exponent_is_odd_in_floating_point_then_its_zero_has_a_sign(
    test_case: ZeroSignPowerTestCase,
) -> None:
    requirement: Requirement = replace(
        _FROM_DUCKDB, asks=to_the_power(base=_ROUND, exponent=test_case.exponent)
    )

    found: frozenset[str] = zero_sign_names(requirement=requirement, target="bigquery")

    assert found == test_case.expected_names
