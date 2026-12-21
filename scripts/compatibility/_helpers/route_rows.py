"""Compare the three observations independently. Unsupported representations remain gaps."""

import base64
import json
from collections import Counter
from pathlib import Path

import duckdb
import pyarrow.ipc

from scripts.compatibility._helpers.receipts import digest
from scripts.compatibility.constants import BAG, EMPTY, EXACT_TYPES, MATCH, ORDERED, ROWS
from scripts.compatibility.exceptions import InputMismatch
from scripts.compatibility.types import Row


def same_rows(*, order: str, left: list[tuple], right: list[tuple]) -> bool:
    if order == BAG:
        return Counter(left) == Counter(right)
    if order != ORDERED:
        raise InputMismatch(f"unknown observation order: {order}")
    return left == right


def _table(*, data: bytes, metadata: Row) -> pyarrow.Table:
    if digest(data) != metadata["arrow_sha256"]:
        raise InputMismatch("stale result data")
    table: pyarrow.Table = pyarrow.ipc.open_file(data).read_all()
    if table.num_rows != metadata["row_count"] or table.num_columns != len(metadata["columns"]):
        raise InputMismatch("receipt dimensions disagree")
    return table


def _supported(*, source: Row, target: Row, intermediate: tuple) -> bool:
    if source["name"] != target["name"] or source["name"] != intermediate[0]:
        return False
    return (source["type_name"], str(intermediate[1]), target["type_name"]) in EXACT_TYPES


def _values(table: pyarrow.Table) -> list[tuple]:
    return list(zip(*(column.to_pylist() for column in table.columns), strict=True))


def compare_rows(
    *, connection: duckdb.DuckDBPyConnection, row: Row, receipt: Row, results: Path
) -> str:
    source: Row = row["expected"]
    if source != json.loads((results / f"{row['hash']}.json").read_bytes()):
        raise InputMismatch(f"stale source metadata: {row['ref']}")
    target: Row = json.loads(receipt["metadata"])
    if source["outcome"] != ROWS or target["outcome"] != ROWS:
        return f"review_{source['outcome']}_vs_{target['outcome']}"
    if row["baseline_statement"]["outcome"] != MATCH:
        return "reader_not_exact"
    if (
        source["duckdb_version"] != target["duckdb_version"]
        or source["duckdb_version"] != "v" + duckdb.__version__
    ):
        return "engine_changed"
    sql: str = row["conversion"]["sql"]
    statements: list[duckdb.Statement] = connection.extract_statements(sql)
    if len(statements) != 1 or statements[0].type != duckdb.StatementType.SELECT:
        return "requires_script"
    try:
        result: duckdb.DuckDBPyConnection = connection.execute(sql)
        columns: list[tuple] = result.description
        if (
            len(columns) != len(source["columns"])
            or len(columns) != len(target["columns"])
            or not all(
                _supported(source=a, target=b, intermediate=c)
                for a, b, c in zip(source["columns"], target["columns"], columns, strict=True)
            )
        ):
            return "review_schema"
        middle: list[tuple] = result.fetchall()
    except duckdb.Error:
        return "review_intermediate_error"
    original: pyarrow.Table = _table(
        data=(results / f"{row['hash']}.arrow").read_bytes(), metadata=source
    )
    final: pyarrow.Table = _table(
        data=base64.b64decode(receipt["arrow"], validate=True), metadata=target
    )
    expected: list[tuple] = _values(original)
    if not same_rows(order=row["order"], left=expected, right=middle):
        return "reader_mismatch"
    rendered: list[tuple] = []
    for record in expected:
        rendered.append(
            tuple(
                None
                if value is None
                else str(value).lower()
                if isinstance(value, bool)
                else str(value)
                for value in record
            )
        )
    if not same_rows(order=row["order"], left=rendered, right=_values(final)):
        return "target_mismatch"
    return ROWS if expected else EMPTY
