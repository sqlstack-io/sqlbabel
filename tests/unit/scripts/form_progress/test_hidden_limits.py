"""When a divide may be NULL although the source fails on a side that does not fit."""

from __future__ import annotations

import pytest

from scripts.form_progress._helpers.read import parse_requirements
from scripts.form_progress.types import Answer
from tests.unit.scripts.form_progress._test_types import FloatRowTestCase
from tests.unit.scripts.form_progress.helpers import direction_of

_ENTRY: str = """
[[requirement]]
warehouse = "postgres"
features = ["divide"]
sql = "{sql}"
operation = "divide floating-point numbers"
operands = [{operands}]
on_zero = "NULL"
past = "error"
types = [{{ a = "{kind}", b = "float64", inner = "{kind}", {converted}result = "float64" }}]
"""
_SUM: str = '{ operation = "add floating-point numbers", operands = ["a", "a"], past = "error" }'
_PRODUCT: str = _SUM.replace("add", "multiply")
_WHOLE: str = '{ operation = "add whole numbers", operands = ["a", "a"], past = "error" }'
_LEFT, _RIGHT, _SQUARE, _UNDER_SQUARE, _OF_WHOLE = parse_requirements(
    'form = "Divide"\n'
    + _ENTRY.format(sql="(a + a) / b", operands=_SUM + ', "b"', kind="float64", converted="")
    + _ENTRY.format(sql="b / (a + a)", operands='"b", ' + _SUM, kind="float64", converted="")
    + _ENTRY.format(sql="(a * a) / b", operands=_PRODUCT + ', "b"', kind="float64", converted="")
    + _ENTRY.format(sql="b / (a * a)", operands='"b", ' + _PRODUCT, kind="float64", converted="")
    + _ENTRY.format(
        sql="(a + a) / b",
        operands=_WHOLE + ', "b"',
        kind="int64",
        converted='as_float = { inner = "nearest" }, ',
    )
)
_BIGQUERY: str = _ENTRY.replace("postgres", "bigquery").replace(
    'past = "error"', 'past = "error or zero"'
)
_BIG_SUM: str = _SUM.replace('"error"', '"error or zero"')
_MISSED, _INSIDE = parse_requirements(
    'form = "Divide"\n'
    + _BIGQUERY.format(sql="b / (a + a)", operands='"b", ' + _BIG_SUM, kind="float64", converted="")
    + _BIGQUERY.format(
        sql="((a + a) - b) / b",
        operands=_BIG_SUM.replace("add", "subtract").replace('"a", "a"', _BIG_SUM + ', "b"')
        + ', "b"',
        kind="float64",
        converted="",
    ).replace("inner =", 'innermost = "float64", inner =')
)
_LARGEST: str = "1.7976931348623157e+308"
_HALF: str = "8.988465674311579e+307"
_TINY: str = "1e-200"
_SUBNORMAL: str = "1e-160"
_TOO_LARGE: Answer = {"error": "out of range"}
_LIMITS: str = "outside what floating point holds"
_NAME: str = "NULL for a divide whose side does not fit in floating point"
_UNNOTICED: str = "number too large that went unnoticed"
_BOTH: list[str] = [_LIMITS, _NAME, "answer too large for its type"]


@pytest.mark.parametrize(
    "test_case",
    (
        FloatRowTestCase(
            "too large over 0",
            _LEFT,
            (_LARGEST, "0.0"),
            _TOO_LARGE,
            None,
            _BOTH,
            "known_difference",
            "duckdb",
        ),
        FloatRowTestCase(
            "too large over -0",
            _LEFT,
            (_LARGEST, "-0.0"),
            _TOO_LARGE,
            None,
            _BOTH,
            "known_difference",
            "duckdb",
        ),
        FloatRowTestCase(
            "too large over NULL",
            _LEFT,
            (_LARGEST, None),
            _TOO_LARGE,
            None,
            _BOTH,
            "known_difference",
            "duckdb",
        ),
        FloatRowTestCase(
            "only the limits are named",
            _LEFT,
            (_LARGEST, "0.0"),
            _TOO_LARGE,
            None,
            [_LIMITS],
            "wrong",
            "duckdb",
        ),
        FloatRowTestCase(
            "too large over 2", _LEFT, (_LARGEST, "2.0"), _TOO_LARGE, None, _BOTH, "wrong", "duckdb"
        ),
        FloatRowTestCase(
            "it fits", _LEFT, (_HALF, "0.0"), _TOO_LARGE, None, _BOTH, "wrong", "duckdb"
        ),
        FloatRowTestCase(
            "an infinity is not too large",
            _LEFT,
            ("inf", "0.0"),
            _TOO_LARGE,
            None,
            _BOTH,
            "wrong",
            "duckdb",
        ),
        FloatRowTestCase(
            "0 for it", _LEFT, (_LARGEST, "0.0"), _TOO_LARGE, "0.0", _BOTH, "wrong", "duckdb"
        ),
        FloatRowTestCase(
            "the other way", _LEFT, (_LARGEST, "0.0"), None, _TOO_LARGE, _BOTH, "wrong", "duckdb"
        ),
        FloatRowTestCase(
            "both miss it", _LEFT, (_LARGEST, "0.0"), None, None, _BOTH, "wrong", "duckdb"
        ),
        FloatRowTestCase(
            "NULL over too large",
            _RIGHT,
            (_LARGEST, None),
            _TOO_LARGE,
            None,
            _BOTH,
            "known_difference",
            "duckdb",
        ),
        FloatRowTestCase(
            "2 over too large",
            _RIGHT,
            (_LARGEST, "2.0"),
            _TOO_LARGE,
            None,
            _BOTH,
            "wrong",
            "duckdb",
        ),
        FloatRowTestCase(
            "too small over 0",
            _SQUARE,
            (_TINY, "0.0"),
            _TOO_LARGE,
            None,
            _BOTH,
            "known_difference",
            "duckdb",
        ),
        FloatRowTestCase(
            "too small over 2", _SQUARE, (_TINY, "2.0"), _TOO_LARGE, None, _BOTH, "wrong", "duckdb"
        ),
        FloatRowTestCase(
            "2 over too small",
            _UNDER_SQUARE,
            (_TINY, "2.0"),
            _TOO_LARGE,
            None,
            _BOTH,
            "known_difference",
            "duckdb",
        ),
        FloatRowTestCase(
            "2 over a subnormal",
            _UNDER_SQUARE,
            (_SUBNORMAL, "2.0"),
            _TOO_LARGE,
            None,
            _BOTH,
            "wrong",
            "duckdb",
        ),
        FloatRowTestCase(
            "2 over an exact 0",
            _UNDER_SQUARE,
            ("0.0", "2.0"),
            _TOO_LARGE,
            None,
            _BOTH,
            "wrong",
            "duckdb",
        ),
        FloatRowTestCase(
            "whole numbers too large",
            _OF_WHOLE,
            ("9223372036854775807", "0.0"),
            _TOO_LARGE,
            None,
            _BOTH,
            "wrong",
            "duckdb",
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_failing_side_when_the_target_gives_null_then_only_that_divide_excuses_it(
    test_case: FloatRowTestCase,
) -> None:
    found: str = direction_of(test_case=test_case, column={"float": 64})
    assert found == test_case.expected_outcome


@pytest.mark.parametrize(
    "test_case",
    (
        FloatRowTestCase(
            "both are NULL",
            _MISSED,
            (_LARGEST, None),
            None,
            None,
            _BOTH,
            "known_difference",
            "duckdb",
        ),
        FloatRowTestCase(
            "PostgreSQL fails",
            _MISSED,
            (_LARGEST, None),
            None,
            _TOO_LARGE,
            [_LIMITS, _UNNOTICED],
            "known_difference",
        ),
        FloatRowTestCase(
            "PostgreSQL fails without that name",
            _MISSED,
            (_LARGEST, None),
            None,
            _TOO_LARGE,
            _BOTH,
            "wrong",
        ),
        FloatRowTestCase(
            "2 is not NULL",
            _MISSED,
            (_LARGEST, "2.0"),
            None,
            _TOO_LARGE,
            [_LIMITS, _UNNOTICED],
            "wrong",
        ),
        FloatRowTestCase(
            "PostgreSQL never misses it",
            _MISSED,
            (_LARGEST, None),
            None,
            None,
            [_LIMITS, _UNNOTICED],
            "wrong",
        ),
        FloatRowTestCase(
            "a sum inside a sum",
            _INSIDE,
            (_LARGEST, None),
            _TOO_LARGE,
            None,
            _BOTH,
            "known_difference",
            "duckdb",
        ),
        FloatRowTestCase(
            "BigQuery as the other one misses it",
            _RIGHT,
            (_LARGEST, None),
            _TOO_LARGE,
            None,
            _BOTH,
            "known_difference",
            "bigquery",
        ),
        FloatRowTestCase(
            "PostgreSQL does not miss its own",
            _RIGHT,
            (_LARGEST, None),
            None,
            None,
            _BOTH,
            "wrong",
            "duckdb",
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_source_that_may_miss_its_own_failure_when_judged_then_only_bigquery_is_excused(
    test_case: FloatRowTestCase,
) -> None:
    found: str = direction_of(test_case=test_case, column={"float": 64})
    assert found == test_case.expected_outcome
