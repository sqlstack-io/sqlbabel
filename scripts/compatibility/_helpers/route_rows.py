"""Compare the three observations independently. Unsupported representations remain gaps."""

import base64
import json
import struct
import tomllib
from collections import Counter
from decimal import Decimal
from functools import cache
from pathlib import Path

import duckdb
import pyarrow.ipc

from scripts.compatibility._helpers.receipts import digest, fingerprint
from scripts.compatibility.constants import (
    ALLOWED,
    ARRAY,
    BAG,
    BIGQUERY,
    BIGQUERY_NUMERIC,
    BINARY,
    DATABRICKS,
    DATABRICKS_ARRAY,
    EMPTY,
    EXACT_TYPES,
    FIXED,
    NUMERIC,
    ORDERED,
    REAL,
    REPLAY_ENGINES,
    ROUTE_REPLAY,
    ROWS,
    SUPPLEMENT,
)
from scripts.compatibility.exceptions import InputMismatch
from scripts.compatibility.types import Row
from scripts.duckshop_measure.constants import REPLAY_SESSION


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
    if source["type_name"] == FIXED:
        physical: str = f"DECIMAL({source['precision']},{source['scale']})"
        return (
            str(intermediate[1]) == physical
            and target["type_name"] == physical
            and source["precision"] == target["precision"]
            and source["scale"] == target["scale"]
        )
    return (source["type_name"], str(intermediate[1]), target["type_name"]) in EXACT_TYPES


def _values(table: pyarrow.Table) -> list[tuple]:
    return list(zip(*(column.to_pylist() for column in table.columns), strict=True))


def _array(value: object) -> tuple:
    """The writer's key-sort guard is unreachable for arrays with no object at any depth."""
    if not isinstance(value, list):
        raise InputMismatch("expected an array")
    items: list[object] = []
    for item in value:
        if isinstance(item, list):
            items.append(_array(item))
        elif item is None or isinstance(item, str) or type(item) is int:
            items.append(item)
        else:
            raise InputMismatch("unsupported array element")
    return tuple(items)


def _cell(*, value: object, kind: str) -> object:
    if value is None:
        return None
    if kind == ARRAY and isinstance(value, str):
        return _array(json.loads(value))
    if kind == REAL:
        return struct.pack(">d", float(str(value)))
    if kind == FIXED:
        return Decimal(str(value))
    if kind == BINARY and isinstance(value, str):
        return base64.b64decode(value, validate=True)
    if isinstance(value, bool):
        return str(value).lower()
    if isinstance(value, bytes):
        return value
    return str(value)


def _normalized(*, records: list[tuple], columns: list[Row]) -> list[tuple]:
    output: list[tuple] = []
    for record in records:
        output.append(
            tuple(_cell(value=v, kind=c["type_name"]) for v, c in zip(record, columns, strict=True))
        )
    return output


def reader_control(*, row: Row, results: Path) -> Row:
    source: Row = row["expected"]
    original: pyarrow.Table = _table(
        data=(results / f"{row['hash']}.arrow").read_bytes(), metadata=source
    )
    with duckdb.connect(config={"enable_external_access": False}) as connection:
        connection.execute(REPLAY_SESSION)
        try:
            result: duckdb.DuckDBPyConnection = connection.execute(row["conversion"]["sql"])
            records: list[tuple] = result.fetchall()
        except duckdb.Error:
            return {"state": "reader_error"}
    expected: list[tuple] = _normalized(records=_values(original), columns=source["columns"])
    actual: list[tuple] = _normalized(records=records, columns=source["columns"])
    if same_rows(order=row["order"], left=expected, right=actual):
        return {"state": "values_equal"}
    changed: list[str] = []
    for position, column in enumerate(source["columns"]):
        left: list[tuple] = [(r[position],) for r in expected]
        right: list[tuple] = [(r[position],) for r in actual]
        if not same_rows(order=row["order"], left=left, right=right):
            changed.append(column["name"])
    return {"state": "reader_mismatch", "changed_columns": changed}


@cache
def _paired_replays() -> frozenset[str]:
    data: bytes = Path("coverage/translation-duckdb/route-replay-2.0.1.sha256").read_bytes()
    if digest(data) != ROUTE_REPLAY:
        raise InputMismatch("changed paired DuckDB replay")
    return frozenset(data.decode().splitlines())


def _same_engine_or_replayed(*, row: Row, columns: list[tuple]) -> bool:
    """Cross versions only for identical source bytes, setup, SQL, order and replay types."""
    source: Row = row["expected"]
    if source["duckdb_version"] == "v" + duckdb.__version__:
        return True
    if (source["duckdb_version"], duckdb.__version__) != REPLAY_ENGINES:
        return False
    identity: list = [
        row["hash"],
        source["arrow_sha256"],
        row["conversion"]["sql"],
        row["conversion"]["setup"],
        row["order"],
        [(c[0], str(c[1])) for c in columns],
    ]
    return digest(json.dumps(identity, separators=(",", ":")).encode()) in _paired_replays()


def compare_rows(
    *, connection: duckdb.DuckDBPyConnection, row: Row, receipt: Row, results: Path
) -> tuple[str, str | None]:
    if not row["conversion"]["setup"]:
        return _compare(connection=connection, row=row, receipt=receipt, results=results)
    setup: list[str] = row["conversion"]["setup"]
    if len(setup) > 1 and receipt.get("registered_setup") != setup:
        return "requires_script", None
    with connection.cursor() as isolated:
        for statement in setup:
            isolated.execute(statement)
        return _compare(connection=isolated, row=row, receipt=receipt, results=results)


def _compare(
    *, connection: duckdb.DuckDBPyConnection, row: Row, receipt: Row, results: Path
) -> tuple[str, str | None]:
    source: Row = row["expected"]
    recorded: Row = json.loads((results / f"{row['hash']}.json").read_bytes())
    if recorded["error"] and recorded["error"].get("message") is None:
        recorded["error"].pop("message", None)
    if source != recorded:
        raise InputMismatch(f"stale source metadata: {row['ref']}")
    target: Row = json.loads(receipt["metadata"])
    if source["outcome"] != ROWS or target["outcome"] != ROWS:
        return f"review_{source['outcome']}_vs_{target['outcome']}", None
    if SUPPLEMENT not in receipt and source["duckdb_version"] != target["duckdb_version"]:
        return "engine_changed", None
    sql: str = row["conversion"]["sql"]
    statements: list[duckdb.Statement] = connection.extract_statements(sql)
    if len(statements) != 1 or statements[0].type != duckdb.StatementType.SELECT:
        return "requires_script", None
    try:
        result: duckdb.DuckDBPyConnection = connection.execute(sql)
        columns: list[tuple] = result.description
        if len(columns) != len(source["columns"]) or len(columns) != len(target["columns"]):
            return "review_schema", None
        different_decimal: bool = False
        for a, b, c in zip(source["columns"], target["columns"], columns, strict=True):
            if _supported(source=a, target=b, intermediate=c):
                continue
            if (
                receipt.get(SUPPLEMENT, {}).get("target") == DATABRICKS
                and receipt.get("registered_setup")
                and a["name"] == b["name"] == c[0]
                and (a["type_name"], str(c[1]), b["type_name"]) == DATABRICKS_ARRAY
            ):
                continue
            if (
                a["type_name"] == FIXED
                and b["type_name"] == NUMERIC
                and a["name"] == b["name"] == c[0]
                and str(c[1]) == f"DECIMAL({a['precision']},{a['scale']})"
            ):
                precision: int | None = b.get("precision")
                scale: int | None = b.get("scale")
                if precision is None and scale is None:
                    precision, scale = BIGQUERY_NUMERIC
                different_decimal |= (a["precision"], a["scale"]) != (precision, scale)
            else:
                return "review_schema", None
        middle: list[tuple] = result.fetchall()
    except duckdb.Error:
        return "review_intermediate_error", None
    original: pyarrow.Table = _table(
        data=(results / f"{row['hash']}.arrow").read_bytes(), metadata=source
    )
    if SUPPLEMENT in receipt:
        final: list[tuple] = receipt[SUPPLEMENT]["rows"]
    else:
        final = _values(
            _table(data=base64.b64decode(receipt["arrow"], validate=True), metadata=target)
        )
    expected: list[tuple] = _normalized(records=_values(original), columns=source["columns"])
    actual: list[tuple] = _normalized(records=middle, columns=source["columns"])
    if not same_rows(order=row["order"], left=expected, right=actual):
        return "reader_mismatch", digest(repr(actual).encode())
    if not same_rows(
        order=row["order"],
        left=expected,
        right=_normalized(records=final, columns=source["columns"]),
    ):
        return "target_mismatch", digest(repr(actual).encode())
    if different_decimal:
        verified: bool = bool(expected) and _same_engine_or_replayed(row=row, columns=columns)
        middle_hash: str | None = digest(repr(actual).encode()) if verified else None
        return "values_equal_different_precision_scale", middle_hash
    if not _same_engine_or_replayed(row=row, columns=columns):
        return "engine_changed", None
    return ROWS if expected else EMPTY, None


@cache
def _reviews() -> Row:
    return json.loads(Path("coverage/translation-duckdb/route-differences.json").read_bytes())


@cache
def _rules(name: str) -> Row:
    return tomllib.loads((Path("crates/sqlbabel-policy") / name).read_text())["divergences"]


def difference_key(*, row: Row, link: Row, receipt: Row, middle: str, observed: str) -> str:
    """Bind the reviewed observations and notices, not unrelated changes to other rules."""
    reader: Row = row["conversion"]["provenance"]["divergences"]
    writer: Row = link["program"]["divergences"]
    return fingerprint(
        {
            "source": row["hash"],
            "expected": row["expected"],
            "order": row["order"],
            "reader": row["conversion"],
            "reader_policy": {k: _rules("policy.toml")[k] for k in reader},
            "engine": duckdb.__version__,
            "middle": middle,
            "writer": link["program"],
            "writer_policy": {k: _rules("policy-duckdb.toml")[k] for k in writer},
            "receipt": receipt.get("sha256") or receipt["metadata_sha256"],
            "observation": observed,
        }
    )


def reviewed_warning(
    *, row: Row, link: Row, receipt: Row, middle: str | None, observed: str
) -> str | None:
    if middle is None or link["writer"]["target"] != BIGQUERY or row["mode"] != ALLOWED:
        return None
    review: Row | None = _reviews().get(row["ref"])
    if not review or review["sha256"] != difference_key(
        row=row, link=link, receipt=receipt, middle=middle, observed=observed
    ):
        return None
    return review["warning"]
