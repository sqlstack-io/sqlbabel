"""Check finite text membership against DuckDB, without interpreting a target regex."""

import re
from collections import defaultdict
from collections.abc import Iterator

import duckdb

from scripts.compatibility._helpers.receipts import digest, fingerprint
from scripts.compatibility._helpers.writers import setup_link, writer_link
from scripts.compatibility.constants import FIXED, REAL
from scripts.compatibility.exceptions import InputMismatch
from scripts.compatibility.types import Row
from scripts.constructs._helpers.count_contracts import _fixture, eligible_count
from scripts.constructs.constants import (
    COUNT_ALIAS,
    COUNT_NULL,
    COUNT_PRECISION,
    COUNT_TEXT,
    TEXT_MIN_WITNESSES,
    TEXT_SUBJECTS,
)


def _aggregates(*, predicate: str, membership: str, result: Row) -> Iterator[tuple[str, str, str]]:
    source: str = f"COUNT(CASE WHEN {predicate} THEN 1 END)"
    target: str = f"COUNT(CASE WHEN {membership} THEN 1 END)"
    metadata: tuple[str, int | None, int | None] = (
        result["type_name"],
        result["precision"],
        result["scale"],
    )
    if metadata == (FIXED, COUNT_PRECISION, 0):
        yield "count", f"CAST({source} AS DECIMAL(18,0))", f"CAST({target} AS DECIMAL(18,0))"
    elif metadata == (REAL, None, None):
        yield (
            "ratio",
            f"CAST({source} / NULLIF(COUNT(*), 0) * 100 AS DOUBLE)",
            f"CAST({target} AS DOUBLE) / NULLIF(COUNT(*), 0) * 100",
        )
        yield (
            "scaled",
            f"CAST(CAST(((CAST({source} AS HUGEINT) * 100000000000 + COUNT(*) // 2) "
            "// NULLIF(COUNT(*), 0)) AS DECIMAL(12,0)) * 0.000000001 AS DOUBLE)",
            f"CAST(CAST((CAST({target} AS DECIMAL(20,0)) * 100000000000 + (COUNT(*) DIV 2)) "
            "DIV NULLIF(COUNT(*), 0) AS DECIMAL(12,0)) * 0.000000001 AS DOUBLE)",
        )


def text_program(
    *, connection: duckdb.DuckDBPyConnection, cells: list[str], query: Row, result: Row, sql: str
) -> Row | None:
    match: re.Match[str] | None = re.search(
        r"CASE WHEN ((NOT )?regexp_full_match\((v|upper\(v\)|lower\(v\)), "
        r"'([^']{1,400})'\)) THEN 1 END",
        query["sql"],
    )
    fixture: tuple[str, str] | None = _fixture(kind=COUNT_TEXT, cells=cells)
    if not match or not fixture or result["name"] != COUNT_ALIAS:
        return None
    source, target = fixture
    table: re.Match[str] | None = re.fullmatch(
        r'CREATE TEMPORARY TABLE ("[A-Z_][A-Z_0-9]*") AS (.+)', query["setup"][0]
    )
    if not table or table[2] != source:
        return None
    predicate, negative, subject, pattern = match.groups()
    test: str = f"SELECT regexp_full_match({TEXT_SUBJECTS[subject]}, ?)"
    accepted: set[str] = set()
    for cell in set(cells) - {COUNT_NULL}:
        hit: bool = connection.execute(test, [cell[1:-1], pattern]).fetchall()[0][0]
        if hit != bool(negative):
            accepted.add(cell)
    membership: str = f"`X` IN ({', '.join(sorted(accepted))})" if accepted else "FALSE"
    for kind, before, after in _aggregates(
        predicate=predicate, membership=membership, result=result
    ):
        reader: str = (
            f'WITH "INPUT" AS ({source}) SELECT (SELECT {before} '
            f'FROM (SELECT {table[1]}."X" AS "X" FROM {table[1]}) AS metric_input(v)) AS "R"'
        )
        writer: str = f"WITH `INPUT` AS ({target}) SELECT {after} AS `R` FROM `INPUT`"
        if query["sql"] == reader and sql == writer:
            return {
                "operation": f"{kind}.{subject}.{'exclude' if negative else 'include'}",
                "members": len(accepted),
                "size": len(cells),
                "null": COUNT_NULL in cells,
            }
    return None


def text_prediction(
    *, connection: duckdb.DuckDBPyConnection, row: Row, program: Row, writer: Row
) -> Row | None:
    if not eligible_count(row=row, program=program) or row["inputs"][0]["type"] != COUNT_TEXT:
        return None
    prediction: Row | None = text_program(
        connection=connection,
        cells=row["inputs"][0]["cells"],
        query=row["conversion"],
        result=row["expected"]["columns"][0],
        sql=program["sql"],
    )
    if not prediction:
        return None
    link: Row = writer_link(row=row, writer=writer, receipts={})
    return {
        **prediction,
        "contract": link["contract"],
        "invocation": setup_link(link=link, program=program)["invocation"],
        "writer_sql": digest(program["sql"].encode()),
        "reader": fingerprint(row),
    }


def select_witnesses(records: Row) -> Row:
    """Keep every occurrence of a witness SQL out of the held-out set, even across operations."""
    groups: dict[str, list[Row]] = defaultdict(list)
    for record in records.values():
        groups[record["operation"]].append(record)
    witnesses: set[str] = set()
    for name, group in groups.items():
        ordinary: list[Row] = [r for r in group if r["members"] and not r["null"]]
        nullable: list[Row] = [r for r in group if r["null"]]
        empty: list[str] = [r["writer_sql"] for r in group if not r["members"]]
        distinct: set[str] = {r["writer_sql"] for r in group}
        if not ordinary or not nullable or not empty or len(distinct) < TEXT_MIN_WITNESSES:
            raise InputMismatch(f"incomplete text predicate controls: {name}")
        first: Row = min(ordinary, key=lambda r: (r["members"], r["writer_sql"]))
        null: Row = max(nullable, key=lambda r: (r["members"], r["writer_sql"]))
        largest: Row = max(group, key=lambda r: (r["members"], r["size"], r["writer_sql"]))
        selected: set[str] = {
            min(empty),
            first["writer_sql"],
            null["writer_sql"],
            largest["writer_sql"],
        }
        if len(selected) < TEXT_MIN_WITNESSES:
            selected.add(min(distinct - selected))
        witnesses.update(selected)
        for row in group:
            row["probe"] = tuple(
                role
                for role, sample in (("ordinary", first), ("null", null), ("boundary", largest))
                if row["writer_sql"] == sample["writer_sql"]
            )
    for record in records.values():
        if not record["probe"] and record["writer_sql"] in witnesses:
            record["probe"] = ("shared",)
    distinct_sql: set[str] = {r["writer_sql"] for r in records.values()}
    return {
        "distinct_sql": len(distinct_sql),
        "witness_sql": len(witnesses),
        "held_out_sql": len(distinct_sql - witnesses),
    }
