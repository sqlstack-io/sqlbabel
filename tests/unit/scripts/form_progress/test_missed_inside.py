"""When a function that does not fail on zero may have missed a failure inside it."""

from __future__ import annotations

import pytest

from scripts.form_progress._helpers.read import parse_requirements
from scripts.form_progress.types import Answer
from tests.unit.scripts.form_progress._test_types import FloatRowTestCase
from tests.unit.scripts.form_progress.helpers import direction_of

_ENTRY: str = """
[[requirement]]
warehouse = "{warehouse}"
features = ["divide"]
sql = "{sql}"
operation = "divide floating-point numbers"
operands = [{operands}]
on_zero = "{on_zero}"
past = "infinity or zero"
hides = "beside NULL, not beside zero"
types = [{{ a = "int64", b = "float64", inner = "int64", as_float = {{ inner = "nearest" }}, result = "float64" }}]
"""
_POWER_ENTRY: str = """
[[requirement]]
warehouse = "bigquery"
features = ["power"]
sql = "{sql}"
operation = "power"
operands = [{operands}]
zero_to_negative = "NULL"
zero_to_minus_infinity = "infinity"
negative_to_fraction = "NULL"
minus_infinity_to_fraction = "infinity or zero"
negative_to_nan = "NaN"
one = "1"
past = "NULL or zero"
measured_max_ulps = 1
measured_max_ulps_near_one = 1
{mark}types = [{{ a = "int64", b = "float64", inner = "int64", as_float = {{ inner = "nearest" }}, result = "float64" }}]
"""
_SUM: str = '{ operation = "add whole numbers", operands = ["a", "a"], past = "error" }'
_LEFT: str = _SUM + ', "b"'
_RIGHT: str = '"b", ' + _SUM
_MARK: str = 'hides = "beside NULL, not beside zero"\n'
_DIV0, _DIV0_RIGHT, _DIV0NULL, _DIV0NULL_RIGHT, _SAFE = parse_requirements(
    'form = "Divide"\n'
    + _ENTRY.format(warehouse="snowflake", sql="DIV0(a + a, b)", operands=_LEFT, on_zero="zero")
    + _ENTRY.format(warehouse="snowflake", sql="DIV0(b, a + a)", operands=_RIGHT, on_zero="zero")
    + _ENTRY.format(
        warehouse="snowflake",
        sql="DIV0NULL(a + a, b)",
        operands=_LEFT,
        on_zero="zero even for NULL",
    )
    + _ENTRY.format(
        warehouse="snowflake",
        sql="DIV0NULL(b, a + a)",
        operands=_RIGHT,
        on_zero="zero even for NULL",
    )
    + _ENTRY.format(
        warehouse="bigquery", sql="SAFE_DIVIDE(a + a, b)", operands=_LEFT, on_zero="NULL"
    )
)
_BASE, _MARKED_BASE, _EXPONENT = parse_requirements(
    'form = "Power"\n'
    + _POWER_ENTRY.format(sql="SAFE.POWER(a + a, b)", operands=_LEFT, mark="")
    + _POWER_ENTRY.format(sql="SAFE.POW(a + a, b)", operands=_LEFT, mark=_MARK)
    + _POWER_ENTRY.format(sql="SAFE.POWER(b, a + a)", operands=_RIGHT, mark=_MARK)
)
_FLOAT_ENTRY: str = """
[[requirement]]
warehouse = "bigquery"
features = ["divide"]
sql = "{sql}"
operation = "divide floating-point numbers"
operands = [{operands}]
on_zero = "NULL"
past = "NULL or zero"
types = [{{ a = "{kind}", b = "float64", inner = "{kind}", {converted}result = "float64" }}]
"""
_FLOATS: str = (
    '{ operation = "add floating-point numbers", operands = ["a", "a"], past = "error or zero" }'
)
_FLOAT_LEFT, _FLOAT_RIGHT, _UNMARKED = parse_requirements(
    'form = "Divide"\n'
    + _FLOAT_ENTRY.format(
        sql="SAFE_DIVIDE(a + a, b)", operands=_FLOATS + ', "b"', kind="float64", converted=""
    )
    + _FLOAT_ENTRY.format(
        sql="SAFE_DIVIDE(b, a + a)", operands='"b", ' + _FLOATS, kind="float64", converted=""
    )
    + _FLOAT_ENTRY.format(
        sql="SAFE_DIVIDE(a + a, b)",
        operands=_LEFT,
        kind="int64",
        converted='as_float = { inner = "nearest" }, ',
    )
)
_ROOT_ENTRY: str = """
[[requirement]]
warehouse = "snowflake"
features = ["divide"]
sql = "{sql}"
operation = "divide floating-point numbers"
operands = [{operands}]
on_zero = "{on_zero}"
past = "infinity or zero"
{mark}types = [{{ a = "float64", b = "float64", inner = "float64", result = "float64" }}]
"""
_ROOT: str = '{ operation = "square root", operands = ["a"], below_zero = "error" }'
_ROOT_LEFT, _ROOT_RIGHT, _ROOT_SHOWN, _ROOT_UNMARKED = parse_requirements(
    'form = "Divide"\n'
    + _ROOT_ENTRY.format(
        sql="DIV0(SQRT(a), b)", operands=_ROOT + ', "b"', on_zero="zero", mark=_MARK
    )
    + _ROOT_ENTRY.format(
        sql="DIV0(b, SQRT(a))", operands='"b", ' + _ROOT, on_zero="zero", mark=_MARK
    )
    + _ROOT_ENTRY.format(
        sql="DIV0NULL(SQRT(a), b)",
        operands=_ROOT + ', "b"',
        on_zero="zero even for NULL",
        mark=_MARK,
    )
    + _ROOT_ENTRY.format(sql="DIV0(SQRT(a), b)", operands=_ROOT + ', "b"', on_zero="zero", mark="")
)
_LARGEST_FLOAT: str = "1.7976931348623157e308"
_LARGEST: str = "9223372036854775807"
_TOO_LARGE: Answer = {"error": "out of range"}
_MISSED: str = "number too large that went unnoticed"
_NEGATIVE: Answer = {"error": "square root of a negative number"}
_ROOT_NAMES: list[str] = [
    "outside what floating point holds",
    "square root of a negative number that went unnoticed",
]
_NAMES: list[str] = [
    "answer too large for its type",
    "last digits of a power",
    "outside what floating point holds",
    _MISSED,
]


@pytest.mark.parametrize(
    "test_case",
    (
        FloatRowTestCase(
            "DIV0 over NULL",
            _DIV0,
            (_LARGEST, None),
            None,
            _TOO_LARGE,
            _NAMES,
            "known_difference",
            "postgres",
        ),
        FloatRowTestCase(
            "DIV0 over 0", _DIV0, (_LARGEST, "0.0"), None, _TOO_LARGE, _NAMES, "wrong", "postgres"
        ),
        FloatRowTestCase(
            "DIV0 gives 0 over 0",
            _DIV0,
            (_LARGEST, "0.0"),
            "0.0",
            _TOO_LARGE,
            _NAMES,
            "wrong",
            "postgres",
        ),
        FloatRowTestCase(
            "DIV0 over 2", _DIV0, (_LARGEST, "2.0"), None, _TOO_LARGE, _NAMES, "wrong", "postgres"
        ),
        FloatRowTestCase(
            "NULL over a failure in DIV0",
            _DIV0_RIGHT,
            (_LARGEST, None),
            None,
            _TOO_LARGE,
            _NAMES,
            "known_difference",
            "postgres",
        ),
        FloatRowTestCase(
            "0 over a failure in DIV0",
            _DIV0_RIGHT,
            (_LARGEST, "0.0"),
            None,
            _TOO_LARGE,
            _NAMES,
            "wrong",
            "postgres",
        ),
        FloatRowTestCase(
            "DIV0NULL shows its left side",
            _DIV0NULL,
            (_LARGEST, None),
            None,
            _TOO_LARGE,
            _NAMES,
            "wrong",
            "postgres",
        ),
        FloatRowTestCase(
            "DIV0NULL gives 0",
            _DIV0NULL,
            (_LARGEST, None),
            "0.0",
            _TOO_LARGE,
            _NAMES,
            "wrong",
            "postgres",
        ),
        FloatRowTestCase(
            "NULL over a failure in DIV0NULL",
            _DIV0NULL_RIGHT,
            (_LARGEST, None),
            None,
            _TOO_LARGE,
            _NAMES,
            "known_difference",
            "postgres",
        ),
        FloatRowTestCase(
            "SAFE_DIVIDE over NULL",
            _SAFE,
            (_LARGEST, None),
            None,
            _TOO_LARGE,
            _NAMES,
            "known_difference",
            "postgres",
        ),
        FloatRowTestCase(
            "SAFE_DIVIDE over 0",
            _SAFE,
            (_LARGEST, "0.0"),
            None,
            _TOO_LARGE,
            _NAMES,
            "wrong",
            "postgres",
        ),
        FloatRowTestCase(
            "only the other one misses it",
            _SAFE,
            (_LARGEST, None),
            _TOO_LARGE,
            None,
            _NAMES,
            "wrong",
            "postgres",
        ),
        FloatRowTestCase(
            "both miss it", _SAFE, (_LARGEST, None), None, None, _NAMES, "wrong", "postgres"
        ),
        FloatRowTestCase(
            "SAFE.POWER shows its base",
            _BASE,
            (_LARGEST, None),
            None,
            _TOO_LARGE,
            _NAMES,
            "wrong",
            "postgres",
        ),
        FloatRowTestCase(
            "a mark does not hide a base",
            _MARKED_BASE,
            (_LARGEST, None),
            None,
            _TOO_LARGE,
            _NAMES,
            "wrong",
            "postgres",
        ),
        FloatRowTestCase(
            "NULL to a failure",
            _EXPONENT,
            (_LARGEST, None),
            None,
            _TOO_LARGE,
            _NAMES,
            "known_difference",
            "postgres",
        ),
        FloatRowTestCase(
            "0 to a failure",
            _EXPONENT,
            (_LARGEST, "0.0"),
            None,
            _TOO_LARGE,
            _NAMES,
            "wrong",
            "postgres",
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_failure_inside_a_safe_function_when_judged_then_only_null_beside_it_excuses_it(
    test_case: FloatRowTestCase,
) -> None:
    found: str = direction_of(test_case=test_case, column={"float": 64})
    assert found == test_case.expected_outcome


@pytest.mark.parametrize(
    "test_case",
    (
        FloatRowTestCase(
            "over NULL",
            _FLOAT_LEFT,
            (_LARGEST_FLOAT, None),
            None,
            _TOO_LARGE,
            _NAMES,
            "known_difference",
        ),
        FloatRowTestCase(
            "under NULL",
            _FLOAT_RIGHT,
            (_LARGEST_FLOAT, None),
            None,
            _TOO_LARGE,
            _NAMES,
            "known_difference",
        ),
        FloatRowTestCase(
            "over 0", _FLOAT_LEFT, (_LARGEST_FLOAT, "0.0"), None, _TOO_LARGE, _NAMES, "wrong"
        ),
        FloatRowTestCase(
            "under 0", _FLOAT_RIGHT, (_LARGEST_FLOAT, "0.0"), None, _TOO_LARGE, _NAMES, "wrong"
        ),
        FloatRowTestCase(
            "whole numbers without a mark",
            _UNMARKED,
            (_LARGEST, None),
            None,
            _TOO_LARGE,
            _NAMES,
            "wrong",
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_float_sum_too_large_when_it_has_no_mark_then_only_null_beside_it_excuses_it(
    test_case: FloatRowTestCase,
) -> None:
    found: str = direction_of(test_case=test_case, column={"float": 64})
    assert found == test_case.expected_outcome


@pytest.mark.parametrize(
    "test_case",
    (
        FloatRowTestCase(
            "root over NULL",
            _ROOT_LEFT,
            ("-1.0", None),
            None,
            _NEGATIVE,
            _ROOT_NAMES,
            "known_difference",
        ),
        FloatRowTestCase(
            "root over 0",
            _ROOT_LEFT,
            ("-1.0", "0.0"),
            None,
            _NEGATIVE,
            _ROOT_NAMES,
            "wrong",
        ),
        FloatRowTestCase(
            "root over 0 gives 0",
            _ROOT_LEFT,
            ("-1.0", "0.0"),
            "0.0",
            _NEGATIVE,
            _ROOT_NAMES,
            "wrong",
        ),
        FloatRowTestCase(
            "root over 2",
            _ROOT_LEFT,
            ("-1.0", "2.0"),
            None,
            _NEGATIVE,
            _ROOT_NAMES,
            "wrong",
        ),
        FloatRowTestCase(
            "NULL over a root",
            _ROOT_RIGHT,
            ("-1.0", None),
            None,
            _NEGATIVE,
            _ROOT_NAMES,
            "known_difference",
        ),
        FloatRowTestCase(
            "0 over a root",
            _ROOT_RIGHT,
            ("-1.0", "0.0"),
            None,
            _NEGATIVE,
            _ROOT_NAMES,
            "wrong",
        ),
        FloatRowTestCase(
            "2 over a root",
            _ROOT_RIGHT,
            ("-1.0", "2.0"),
            None,
            _NEGATIVE,
            _ROOT_NAMES,
            "wrong",
        ),
        FloatRowTestCase(
            "DIV0NULL shows its root",
            _ROOT_SHOWN,
            ("-1.0", None),
            None,
            _NEGATIVE,
            _ROOT_NAMES,
            "wrong",
        ),
        FloatRowTestCase(
            "without a mark",
            _ROOT_UNMARKED,
            ("-1.0", None),
            None,
            _NEGATIVE,
            _ROOT_NAMES,
            "wrong",
        ),
        FloatRowTestCase(
            "another failure",
            _ROOT_LEFT,
            ("-1.0", None),
            None,
            _TOO_LARGE,
            _ROOT_NAMES,
            "wrong",
        ),
        FloatRowTestCase(
            "only the other one misses it",
            _ROOT_LEFT,
            ("-1.0", None),
            _NEGATIVE,
            None,
            _ROOT_NAMES,
            "wrong",
        ),
        FloatRowTestCase(
            "both miss it",
            _ROOT_LEFT,
            ("-1.0", None),
            None,
            None,
            _ROOT_NAMES,
            "wrong",
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_negative_root_inside_a_safe_function_when_judged_then_only_null_beside_it_excuses_it(
    test_case: FloatRowTestCase,
) -> None:
    found: str = direction_of(test_case=test_case, column={"float": 64})
    assert found == test_case.expected_outcome
