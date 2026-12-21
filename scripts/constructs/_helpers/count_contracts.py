"""Recognize complete typed COUNT interactions, including the temporary input and its consumer."""

import re
from datetime import date

from scripts.compatibility._helpers.receipts import fingerprint
from scripts.compatibility.constants import (
    FIXED,
    MATCH,
    ORDERED,
    REPLAY_ENGINES,
    ROWS,
)
from scripts.compatibility.types import Row
from scripts.constructs.constants import (
    COUNT_ALIAS,
    COUNT_DATE,
    COUNT_DAYS,
    COUNT_DECIMAL,
    COUNT_FRACTION,
    COUNT_INLINE_ROWS,
    COUNT_INPUTS,
    COUNT_MAX_ROWS,
    COUNT_NULL,
    COUNT_PRECISION,
    COUNT_PROFILE,
    COUNT_TEXT,
)


def eligible_count(*, row: Row, program: Row) -> bool:
    query: Row = row["conversion"]
    expected: Row = row["expected"]
    return not (
        len(row["inputs"]) != 1
        or len(query.get("setup", [])) != 1
        or program["setup"]
        or expected["outcome"] != ROWS
        or expected["row_count"] != 1
        or expected["duckdb_version"] != REPLAY_ENGINES[0]
        or len(expected["columns"]) != 1
        or row["baseline_statement"]["outcome"] != MATCH
        or row["order"] != ORDERED
        or not row["values"]
        or row["bindings"]
        or row["effect"]
        or row["clock"]
        or row["overrides"]
        or row["expected_divergence"]
        or row["fixture_schema"]
        or query["python"]
        or query["raises"]
        or query["provenance"]["divergences"]
        or program["provenance"]["divergences"]
        or fingerprint({k: row[k] for k in ("profile", "parameters", "pinned")}) != COUNT_PROFILE
    )


def _cell(*, kind: str, value: str) -> tuple[str, str] | None:
    if kind == COUNT_TEXT:
        if value == COUNT_NULL:
            return "CAST(NULL AS VARCHAR)", "CAST(NULL AS STRING)"
        if re.fullmatch(r"'[ A-Za-z0-9!?Å]*'", value):
            return value, value
        return None
    if kind == COUNT_DATE:
        if value == COUNT_NULL:
            return "CAST(NULL AS DATE)", "CAST(NULL AS DATE)"
        if not re.fullmatch(r"'(?:19[7-9][0-9]|20[0-2][0-9])-[0-9]{2}-[0-9]{2}'", value):
            return None
        try:
            date.fromisoformat(value[1:-1])
        except ValueError:
            return None
        return f"CAST({value} AS DATE)", f"DATE {value}"
    if kind != COUNT_DECIMAL:
        return None
    if value == COUNT_NULL:
        return "CAST(NULL AS DECIMAL(12,2))", "CAST(NULL AS DECIMAL(12,2))"
    if not re.fullmatch(r"-?(?:0|[1-9][0-9]{0,2}|1000)|0\.5", value):
        return None
    source: str = f"CAST({value} AS DECIMAL(12,2))"
    literal: str = "DECIMAL(2,1)" if value == COUNT_FRACTION else "INT"
    return source, f"CAST(CAST('{value}' AS {literal}) AS DECIMAL(12,2))"


def _fixture(*, kind: str, cells: list[str]) -> tuple[str, str] | None:
    if not 1 <= len(cells) <= COUNT_MAX_ROWS:
        return None
    ordinal: str = f"DECIMAL({len(str(len(cells)))},0)"
    source: list[str] = []
    target: list[str] = []
    for i, value in enumerate(cells, 1):
        pair: tuple[str, str] | None = _cell(kind=kind, value=value)
        if pair is None:
            return None
        left, right = pair
        number: str = str(i) if len(cells) > COUNT_INLINE_ROWS else f"CAST({i} AS {ordinal})"
        source.append(
            f'SELECT {number} AS "ORDINAL", {left} AS "X"' if i == 1 else f"SELECT {number}, {left}"
        )
        target.append(f"SELECT CAST(CAST('{i}' AS INT) AS {ordinal}) AS `ORDINAL`, {right} AS `X`")
    body: str = " UNION ALL ".join(source)
    if len(cells) > COUNT_INLINE_ROWS:
        body = f'SELECT * REPLACE (CAST("ORDINAL" AS {ordinal}) AS "ORDINAL") FROM ({body})'
    return body, " UNION ALL ".join(target)


def _expressions(kind: str) -> dict[str, tuple[str, str]]:
    predicates: dict[str, str] = {}
    expressions: dict[str, tuple[str, str]] = {}
    if kind == COUNT_DECIMAL:
        expressions["decimal.distinct"] = ("DISTINCT v", "DISTINCT `X`")
        predicates = {
            "negative": "v < 0",
            "zero": "v = 0",
            "null": "v IS NULL",
            "present": "v IS NOT NULL",
        }
    elif kind == COUNT_DATE:
        predicates = {f"except_{day}": f"isodow(v) <> {day}" for day in COUNT_DAYS}
    elif kind == COUNT_TEXT:
        predicates = {"empty": "v = ''", "blank": "trim(v, ' ') = ''"}
    for name, predicate in predicates.items():
        target: str = (
            predicate.replace("isodow(v)", "WEEKDAY(`X`) + 1")
            .replace("trim(v, ' ')", "TRIM(`X`)")
            .replace("v", "`X`")
        )
        expressions[f"{kind}.{name}"] = (
            f"CASE WHEN {predicate} THEN 1 END",
            f"CASE WHEN {target} THEN 1 END",
        )
    return expressions


def count_contract(*, row: Row, program: Row) -> str | None:
    """Compare both whole programs independently of their case names, tags and recorded answers."""
    query: Row = row["conversion"]
    expected: Row = row["expected"]
    if not eligible_count(row=row, program=program):
        return None
    result: Row = expected["columns"][0]
    if (result["name"], result["type_name"], result["precision"], result["scale"]) != (
        COUNT_ALIAS,
        FIXED,
        COUNT_PRECISION,
        0,
    ):
        return None
    return count_program(column=row["inputs"][0], query=query, program=program)


def count_program(*, column: Row, query: Row, program: Row) -> str | None:
    """Bind DuckDB setup and its consumer to one Databricks query without using source tags."""
    kind: str = column["type"]
    if kind not in COUNT_INPUTS:
        return None
    fixture: tuple[str, str] | None = _fixture(kind=kind, cells=column["cells"])
    if fixture is None:
        return None
    source, target = fixture
    table: re.Match[str] | None = re.fullmatch(
        r'CREATE TEMPORARY TABLE ("[A-Z_][A-Z_0-9]*") AS (.+)', query["setup"][0]
    )
    if not table or table[2] != source:
        return None
    for name, (before, after) in _expressions(kind).items():
        reader: str = (
            f'WITH "INPUT" AS ({source}) SELECT (SELECT CAST(COUNT({before}) AS DECIMAL(18,0)) '
            f'FROM (SELECT {table[1]}."X" AS "X" FROM {table[1]}) AS metric_input(v)) AS "R"'
        )
        writer: str = (
            f"WITH `INPUT` AS ({target}) SELECT CAST(COUNT({after}) AS DECIMAL(18,0)) "
            "AS `R` FROM `INPUT`"
        )
        if query["sql"] == reader and program["sql"] == writer:
            return name
    return None
