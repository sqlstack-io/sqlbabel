"""What a 32-bit floating-point column rounded with digits gives, by each of its two rules."""

from __future__ import annotations

import pytest

from scripts.form_progress._helpers.read import parse_requirements
from scripts.form_progress.main.judging.true_to_tree import is_true_to_tree
from tests.unit.scripts.form_progress._test_types import OwnFloatTestCase

_FILE: str = """
form = "Round"

[[requirement]]
warehouse = "duckdb"
features = ["round"]
sql = "round(a, 1)"
operation = "round a floating-point number to decimals"
operands = ["a"]
digits = 1
rule = "the exact number"
zero = "keeps its sign"
types = [{ a = "float32", result = "float32" }]

[[requirement]]
warehouse = "clickhouse"
features = ["round"]
sql = "round(a, 1)"
operation = "divide floating-point numbers"
operands = [{ operation = "round a floating-point number", operands = [{ operation = "multiply floating-point numbers", operands = ["a", "1e1"], past = "infinity or zero" }], rounding = "half to even", zero = "keeps its sign" }, "1e1"]
on_zero = "infinity or NaN"
past = "infinity or zero"
constant_type = "float32"
types = [{ a = "float32", inner = "float32", innermost = "float32", result = "float32" }]

[[requirement]]
warehouse = "duckdb"
features = ["cast"]
sql = "narrowed"
operation = "number as floating point"
operands = [{ operation = "divide floating-point numbers", operands = ["a", "1e1"], on_zero = "infinity or NaN", past = "infinity or zero" }]
rule = "nearest"
constant_type = "float64"
types = [{ a = "float64", inner = "float64", result = "float32" }]
"""
_EXACT, _IN_32_BITS, _NARROWED = parse_requirements(_FILE)
# The 32-bit number nearest to 1.15 is below it. Ten times as much is 11.5 in 32 bits.
_NEAR_HALF: str = "1.149999976158142"


@pytest.mark.parametrize(
    "test_case",
    (
        OwnFloatTestCase("below a half", _EXACT, (_NEAR_HALF,), "1.100000023841858", True),
        OwnFloatTestCase("not on it", _EXACT, (_NEAR_HALF,), "1.2000000476837158", False),
        OwnFloatTestCase("as 32 bits are written", _EXACT, (_NEAR_HALF,), "1.1", True),
        OwnFloatTestCase("the other sign", _EXACT, (f"-{_NEAR_HALF}",), "-1.100000023841858", True),
        OwnFloatTestCase(
            "a half in 32 bits", _IN_32_BITS, (_NEAR_HALF,), "1.2000000476837158", True
        ),
        OwnFloatTestCase(
            "not the exact one", _IN_32_BITS, (_NEAR_HALF,), "1.100000023841858", False
        ),
        OwnFloatTestCase("one rounding to 32 bits", _NARROWED, ("1",), "0.10000000149011612", True),
        OwnFloatTestCase("not the one beside it", _NARROWED, ("1",), "0.09999999403953552", False),
    ),
    ids=lambda case: case.description,
)
def test_given_a_32_bit_number_when_its_own_warehouse_rounds_it_then_only_its_rule_is_right(
    test_case: OwnFloatTestCase,
) -> None:
    found: bool = is_true_to_tree(
        requirement=test_case.requirement, row=test_case.row, own=test_case.own
    )
    assert found is test_case.expected_match
