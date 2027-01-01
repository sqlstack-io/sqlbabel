"""The length of a list as a vector: its rows, its last digits and its failures."""

from __future__ import annotations

import pytest

from scripts.form_progress._helpers.read import parse_requirements
from scripts.form_progress.main.rows.required_rows import required_rows
from scripts.form_progress.models import Requirement
from scripts.form_progress.types import Row
from tests.unit.scripts.form_progress._test_types import FloatRowTestCase, ListRowsTestCase
from tests.unit.scripts.form_progress.helpers import direction_of

_FILE: str = """
form = "Length"

[[requirement]]
warehouse = "bigquery"
features = ["sizes"]
sql = "sizes"
operation = "length of a list as a vector"
operands = ["a"]
of = "sum of the sizes"
past = "infinity or zero"
list_nulls = "possible"
types = [{ a = "float64 list", result = "float64" }]

[[requirement]]
warehouse = "clickhouse"
features = ["root"]
sql = "root"
operation = "length of a list as a vector"
operands = ["a"]
of = "root of the sum of the squares"
past = "infinity or zero"
list_nulls = "never"
types = [{ a = "float64 list", result = "float64" }]

[[requirement]]
warehouse = "clickhouse"
features = ["largest"]
sql = "largest"
operation = "length of a list as a vector"
operands = ["a"]
of = "largest size"
past = "infinity or zero"
list_nulls = "never"
types = [{ a = "float64 list", result = "float64" }]
"""
_SIZES, _ROOT, _LARGEST = parse_requirements(_FILE)
_WITH_NULL: set[Row] = {(None,), ("[NULL]",), ("[3, NULL, 4]",)}
_FINITE_FIRST: str = "[1.3407807929942596e154, 9e145, 9e145, 9e145, 9e145, 1e200]"
_LARGE_FIRST: str = "[9e145, 9e145, 9e145, 9e145, 1.3407807929942596e154, 1e200]"
_DIGITS: list[str] = ["last digits of a vector's length"]
_BOTH: list[str] = [*_DIGITS, "outside what floating point holds"]
_NULL_INSIDE: dict[str, str] = {"error": "NULL in a list"}
_TOO_LARGE: dict[str, str] = {"error": "out of range"}


@pytest.mark.parametrize(
    "test_case",
    (
        FloatRowTestCase("the same", _SIZES, ("[3, 4]",), "7", "7", [], "exact"),
        FloatRowTestCase(
            "three steps off",
            _SIZES,
            ("[3, 4]",),
            "7",
            "7.000000000000003",
            _DIGITS,
            "known_difference",
        ),
        FloatRowTestCase(
            "three steps off without a name",
            _SIZES,
            ("[3, 4]",),
            "7",
            "7.000000000000003",
            [],
            "wrong",
        ),
        FloatRowTestCase(
            "four steps off", _SIZES, ("[3, 4]",), "7", "7.0000000000000036", _DIGITS, "wrong"
        ),
        FloatRowTestCase(
            "the largest has no room",
            _LARGEST,
            ("[3, 4]",),
            "4",
            "4.000000000000001",
            _DIGITS,
            "wrong",
        ),
        FloatRowTestCase(
            "a sum too large fails",
            _SIZES,
            ("[1.7e308, -1.7e308]",),
            "inf",
            _TOO_LARGE,
            _BOTH,
            "known_difference",
        ),
        FloatRowTestCase(
            "infinity in the list is no reason to fail",
            _SIZES,
            ("[1, -inf]",),
            "inf",
            _TOO_LARGE,
            _BOTH,
            "wrong",
        ),
        FloatRowTestCase(
            "additions in order that stay finite",
            _ROOT,
            (_FINITE_FIRST,),
            "inf",
            "inf",
            _BOTH,
            "known_difference",
        ),
        FloatRowTestCase(
            "no failure where they stay finite",
            _ROOT,
            (_FINITE_FIRST,),
            "inf",
            _TOO_LARGE,
            _BOTH,
            "wrong",
        ),
        FloatRowTestCase(
            "a failure where they do not",
            _ROOT,
            (_LARGE_FIRST,),
            "inf",
            _TOO_LARGE,
            _BOTH,
            "known_difference",
        ),
        FloatRowTestCase(
            "infinity where they do not",
            _ROOT,
            (_LARGE_FIRST,),
            "inf",
            "inf",
            _BOTH,
            "wrong",
        ),
        FloatRowTestCase(
            "a NULL inside fails on both",
            _SIZES,
            ("[3, NULL, 4]",),
            _NULL_INSIDE,
            _NULL_INSIDE,
            [],
            "exact",
        ),
        FloatRowTestCase(
            "a NULL inside is skipped",
            _SIZES,
            ("[3, NULL, 4]",),
            _NULL_INSIDE,
            "7",
            _BOTH,
            "wrong",
        ),
        FloatRowTestCase(
            "a NULL inside makes it NULL",
            _SIZES,
            ("[3, NULL, 4]",),
            _NULL_INSIDE,
            None,
            _BOTH,
            "wrong",
        ),
        FloatRowTestCase("a NULL list as empty", _SIZES, (None,), None, "0", _BOTH, "wrong"),
    ),
    ids=lambda case: case.description,
)
def test_given_two_lengths_when_compared_then_only_named_and_proven_gaps_pass(
    test_case: FloatRowTestCase,
) -> None:
    assert direction_of(test_case=test_case, column={"floats": 64}) == test_case.expected_outcome


@pytest.mark.parametrize(
    "test_case",
    (
        ListRowsTestCase("BigQuery", _SIZES, _WITH_NULL),
        ListRowsTestCase("ClickHouse cannot hold one", _LARGEST, set()),
    ),
    ids=lambda case: case.description,
)
def test_given_a_source_when_rows_are_required_then_null_lists_are_left_out_only_where_impossible(
    test_case: ListRowsTestCase,
) -> None:
    requirement: Requirement = test_case.requirement
    rows: tuple[Row, ...] = required_rows(requirement)
    assert _WITH_NULL & set(rows) == test_case.expected_rows
    assert ("[]",) in rows
