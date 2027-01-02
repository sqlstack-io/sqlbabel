"""One requirement, and answers that are right by definition."""

from __future__ import annotations

from dataclasses import astuple, replace
from decimal import ROUND_HALF_UP, Decimal, localcontext
from typing import Any

from scripts.form_progress._helpers.compare import direction_outcome
from scripts.form_progress._helpers.read import parse_requirements
from scripts.form_progress._helpers.shown import stored_columns
from scripts.form_progress.constants import WAREHOUSES
from scripts.form_progress.main.judging.null_when_large import is_null_when_large
from scripts.form_progress.main.progress.work_out import work_out
from scripts.form_progress.main.rows.required_rows import required_rows
from scripts.form_progress.main.zeros.zero_sign_names import zero_sign_names
from scripts.form_progress.models import (
    AnswerFile,
    Progress,
    Requirement,
    SavedAnswers,
    Shown,
    Step,
)
from scripts.form_progress.types import Answer, Row
from scripts.form_requirements.models import DecimalType, FloatType, WholeType
from scripts.form_requirements.types import NumberType
from tests.unit.scripts.form_progress._test_types import FloatRowTestCase, TooLargeTestCase

WRITTEN: str = "written"
RESULT: DecimalType = DecimalType(16, 8)
DIVIDE_STEP: Step = Step(
    operation="exact divide",
    operands=("A", "B"),
    result=RESULT,
    settings={"rounding": "half away from zero", "on_zero": "error"},
)
REQUIREMENT: Requirement = Requirement(
    form="Divide, exact decimal",
    warehouse="snowflake",
    features=("divide",),
    sql="a / b",
    asks=DIVIDE_STEP,
    columns={"A": DecimalType(10, 2), "B": DecimalType(5, 0)},
    constant_type=None,
    answer_type=RESULT,
)
TREE: dict[str, Any] = {
    "operation": "exact divide",
    "dividend": [10, 2],
    "divisor": [5, 0],
    "result": [16, 8],
    "rounding": "half away from zero",
    "on_zero": "error",
    "operands": [{"column": "A"}, {"column": "B"}],
}


WHOLE: Requirement = replace(REQUIREMENT, columns={"A": DecimalType(12, 0), "B": DecimalType(5, 0)})
BY_VALUE: Requirement = replace(
    REQUIREMENT,
    columns={"A": DecimalType(1, 0), "B": DecimalType(1, 0)},
    asks=replace(DIVIDE_STEP, result=None),
    answer_type=None,
)
NESTED_STEP: Step = replace(DIVIDE_STEP, operands=(DIVIDE_STEP, "B"), result=DecimalType(21, 12))
NESTED: Requirement = replace(REQUIREMENT, sql="(a / b) / b", asks=NESTED_STEP)
NESTED_TREE: dict[str, Any] = TREE | {
    "dividend": [16, 8],
    "result": [21, 12],
    "operands": [TREE, {"column": "B"}],
}
HIDING: Requirement = replace(NESTED, asks=replace(NESTED_STEP, hides="beside zero or NULL"))
HIDING_TREE: dict[str, Any] = {
    "operation": "failure that may go unnoticed",
    "hides": "beside zero or NULL",
    "operands": [NESTED_TREE],
}
SUBTRACT: Requirement = Requirement(
    form="Subtract",
    warehouse="snowflake",
    features=("subtract",),
    sql="a - b",
    asks=Step(
        operation="subtract",
        operands=("A", "B"),
        result=DecimalType(11, 2),
        settings={"steps": "exact"},
    ),
    columns={"A": DecimalType(10, 2), "B": DecimalType(5, 0)},
    constant_type=None,
    answer_type=DecimalType(11, 2),
)
SUBTRACT_TREE: dict[str, Any] = {
    "operation": "subtract",
    "left": [10, 2],
    "right": [5, 0],
    "result": [11, 2],
    "steps": "exact",
    "operands": [{"column": "A"}, {"column": "B"}],
}
WRAPS: Requirement = Requirement(
    form="Multiply",
    warehouse="clickhouse",
    features=("multiply",),
    sql="a * b",
    asks=Step(
        operation="multiply",
        operands=("a", "b"),
        result=DecimalType(38, 0),
        settings={"steps": "signed 128-bit"},
    ),
    columns={"a": DecimalType(38, 0), "b": DecimalType(38, 0)},
    constant_type=None,
    answer_type=DecimalType(38, 0),
)
_INTEGER: DecimalType = DecimalType(38, 0)
SUM_LESS_A_SIDE: Requirement = Requirement(
    form="Subtract",
    warehouse="postgres",
    features=("subtract",),
    sql="a + b - b",
    asks=Step(
        operation="subtract",
        operands=(
            Step(
                operation="add",
                operands=("a", "b"),
                result=DecimalType(39, 0),
                settings={"steps": "exact"},
            ),
            "b",
        ),
        result=DecimalType(40, 0),
        settings={"steps": "exact"},
    ),
    columns={"a": _INTEGER, "b": _INTEGER},
    constant_type=None,
    answer_type=None,
)


_WHOLE_FILE: str = """
form = "Add"

[[requirement]]
warehouse = "clickhouse"
features = ["add"]
sql = "a + b"
operation = "add whole numbers"
operands = ["a", "b"]
types = [{ a = "int64", b = "uint8", result = "int64", past = "wraps" }]

[[requirement]]
warehouse = "clickhouse"
features = ["add"]
sql = "a + b"
operation = "add"
operands = ["a", "b"]
types = [{ a = "int64", b = [9, 2], as_decimal = { a = [9, 0] }, result = [9, 2] }]

[[requirement]]
warehouse = "clickhouse"
features = ["round"]
sql = "round(a, -1)"
operation = "round a whole number"
operands = ["a"]
digits = -1
rounding = "half away from zero"
types = [{ a = "uint8", result = "uint8", past = "multiple below" }]

[[requirement]]
warehouse = "clickhouse"
features = ["round"]
sql = "round(a, -1) * 2"
operation = "multiply whole numbers"
operands = [
  { operation = "round a whole number", operands = ["a"], digits = -1, \
rounding = "half away from zero", past = "multiple below" },
  "2",
]
constant_type = "uint8"
types = [{ a = "uint8", inner = "uint8", result = "uint16" }]

[[requirement]]
warehouse = "clickhouse"
features = ["negate"]
sql = "-(a * b)"
operation = "negate"
operands = [{ operation = "multiply", operands = ["a", "b"] }]
types = [{ a = [9, 1], b = [9, 1], inner = [9, 2], answer_type = [9, 2], past = "wraps" }]

[[requirement]]
warehouse = "clickhouse"
features = ["abs"]
sql = "abs(a * b)"
operation = "absolute value"
operands = [{ operation = "multiply", operands = ["a", "b"] }]
types = [{ a = [9, 1], b = [9, 1], inner = [9, 2], result = [9, 2], past = "wraps" }]
"""
WHOLE_NUMBERS, BESIDE_A_DECIMAL, ROUNDED, ROUNDED_THEN_DOUBLED, NEGATED, ABSOLUTE = (
    parse_requirements(_WHOLE_FILE)
)
BESIDE_TREE: dict[str, Any] = {
    "operation": "add",
    "left": [9, 0],
    "right": [9, 2],
    "result": [9, 2],
    "steps": "exact",
    "operands": [
        {
            "operation": "whole number as a decimal",
            "value": "int64",
            "result": [9, 0],
            "operands": [{"column": "a"}],
        },
        {"column": "b"},
    ],
}


def right_answers() -> dict[Row, Answer]:
    """What dividing gives, to 8 decimals, for every required row."""
    rows: tuple[Row, ...] = required_rows(REQUIREMENT)
    answers: dict[Row, Answer] = dict.fromkeys(rows)
    numbers: list[Row] = list(filter(all, rows))
    answers |= dict.fromkeys(numbers, {"error": "division by zero"})
    divided: filter[Row] = filter(lambda row: Decimal(str(row[1])), numbers)
    return answers | {row: _quotient(str(row[0]), str(row[1])) for row in divided}


def progress(
    *,
    tree: dict[str, Any],
    own: dict[Row, Answer],
    theirs: dict[Row, Answer],
    differences: list[str],
    requirement: Requirement = REQUIREMENT,
    kept_as: dict[str, NumberType] | None = None,
    target: str = "duckdb",
) -> Progress:
    """The requirement, read as `tree` and written for `target`, with these saved answers."""
    columns: tuple[tuple[str, NumberType], ...] = tuple(requirement.columns.items())
    files: dict[str, AnswerFile] = {warehouse: AnswerFile(saved={}) for warehouse in WAREHOUSES}
    files[requirement.warehouse].saved[requirement.sql, columns] = SavedAnswers(
        own, requirement.answer_type
    )
    files[target].saved[WRITTEN, columns] = SavedAnswers(theirs, None)
    shown: Shown = Shown(
        tree=tree,
        unread=None,
        written={
            target: {
                "sql": WRITTEN,
                "columns": [_shown(kind) for kind in (kept_as or requirement.columns).values()],
                "differences": differences,
                "refused": None,
            }
        },
    )
    return work_out(
        requirements=(requirement,),
        asked=(required_rows(requirement),),
        shown=(shown,),
        answers=files,
    )


def problems_of(*, requirement: Requirement, under_null: str | None) -> tuple[str, ...]:
    """What is wrong when its own warehouse kept `under_null` under each NULL it was asked on."""
    files: dict[str, AnswerFile] = {warehouse: AnswerFile(saved={}) for warehouse in WAREHOUSES}
    files[requirement.warehouse].saved[requirement.sql, tuple(requirement.columns.items())] = (
        SavedAnswers({}, requirement.answer_type, under_null)
    )
    return work_out(
        requirements=(requirement,),
        asked=((),),
        shown=(Shown(tree=None, unread="unread", written={}),),
        answers=files,
    ).problems


def rounded_sum(*, rounding: str, past: str, operation: str = "add", scale: int = 0) -> Requirement:
    """Two 38-digit columns added or multiplied, then rounded to tens as that warehouse does."""
    wide: DecimalType = DecimalType(38, scale)
    total: Step = Step(operation, ("A", "B"), wide, {"steps": "exact"})
    warehouses: dict[str, str] = {"wraps": "clickhouse", "wraps before digits are cut": "snowflake"}
    return replace(
        REQUIREMENT,
        warehouse=warehouses[past],
        asks=Step("round", (total,), wide, {"digits": -1, "rounding": rounding, "past": past}),
        columns={"A": wide, "B": wide},
        answer_type=wide,
    )


def _quotient(dividend: str, divisor: str) -> str:
    with localcontext(prec=60):
        exact: Decimal = Decimal(dividend) / Decimal(divisor)
        return format(exact.quantize(Decimal("1e-8"), ROUND_HALF_UP), "f")


def _shown(kind: NumberType) -> dict[str, Any]:
    names: dict[type[object], str] = {WholeType: "whole", DecimalType: "decimal"}
    return {names[type(kind)]: list(astuple(kind))}


def direction_of(*, test_case: FloatRowTestCase, column: dict[str, Any]) -> str:
    """The same as `named_direction_of`, with the names of BigQuery's zeros added."""
    zeros: frozenset[str] = zero_sign_names(
        requirement=test_case.requirement, target=test_case.target
    )
    complete: FloatRowTestCase = replace(
        test_case, differences=[*test_case.differences, *sorted(zeros)]
    )
    return named_direction_of(test_case=complete, column=column)


def named_direction_of(*, test_case: FloatRowTestCase, column: dict[str, Any]) -> str:
    """What `test_case` is, with every column stored in `column` on its target."""
    target: str = test_case.target
    requirement: Requirement = test_case.requirement
    written: dict[str, Any] = {
        "sql": "written",
        "columns": [column] * len(test_case.row),
        "differences": test_case.differences,
    }
    stored: tuple[tuple[str, NumberType], ...] = stored_columns(
        requirement=requirement, written=written
    )
    files: dict[str, AnswerFile] = {
        warehouse: AnswerFile(saved={}) for warehouse in (requirement.warehouse, target)
    }
    files[requirement.warehouse].saved[requirement.sql, tuple(requirement.columns.items())] = (
        SavedAnswers({test_case.row: test_case.own}, None)
    )
    files[target].saved["written", stored] = SavedAnswers({test_case.row: test_case.theirs}, None)
    return direction_outcome(
        requirement=requirement,
        rows=(test_case.row,),
        shown=Shown(tree={}, unread=None, written={target: written}),
        target=target,
        answers=files,
    )


def is_excused(*, requirement: Requirement, test_case: TooLargeTestCase) -> bool:
    """Whether NULL may stand for the answer of `test_case` because that is too large."""
    return is_null_when_large(
        requirement=requirement, row=test_case.row, pair=(test_case.own, test_case.theirs)
    )


def bigint_tree(*, bits: int, ends: str) -> dict[str, Any]:
    """Databricks's `floor(a / b)` with this many bits in `a` and a BIGINT `b`."""
    sides: list[dict[str, Any]] = [
        {
            "operation": "number as floating point",
            "operands": [{"column": name}],
            "value": f"int{size}",
            "result": "float64",
            "rule": "nearest",
        }
        for name, size in (("a", bits), ("b", 64))
    ]
    return {
        "operation": "round a floating-point number into a BIGINT",
        "rounding": "down",
        "result": "int64",
        "ends": ends,
        "operands": [
            {
                "operation": "divide floating-point numbers",
                "operands": sides,
                "on_zero": "error",
                "past": "infinity or zero",
                "result": "float64",
            }
        ],
    }


def one_over(divisor: Step) -> Step:
    """BigQuery's `IEEE_DIVIDE(1, ...)`."""
    settings: dict[str, Any] = {"on_zero": "infinity or NaN", "past": "infinity or zero"}
    return Step("divide floating-point numbers", ("1", divisor), FloatType(64), settings)


def plus_zero(number: Step) -> Step:
    """BigQuery's `... + 0` in floating point."""
    settings: dict[str, Any] = {"past": "error or zero"}
    return Step("add floating-point numbers", (number, "0"), FloatType(64), settings)


def multiplied(left: str, right: str) -> Step:
    """BigQuery's `a * b` in floating point."""
    settings: dict[str, Any] = {"past": "error or zero"}
    return Step("multiply floating-point numbers", (left, right), FloatType(64), settings)


def to_the_power(*, base: Step, exponent: str) -> Step:
    """DuckDB's `pow`, where 0 to a power below zero is an infinity."""
    return Step("power", (base, exponent), FloatType(64), {"zero_to_negative": "infinity"})
