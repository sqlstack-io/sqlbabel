"""Compare the three observations independently. Unsupported representations remain gaps."""

import base64
import json
import math
import re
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
    AFFECTED_ROWS,
    ALLOWED,
    APPEND_CALL,
    APPEND_USE,
    APPENDED_ARRAY,
    ARRAY,
    ARRAY_ELEMENT,
    ARRAY_INPUTS,
    ARRAY_TEXT_OUTPUT,
    BAG,
    BASE64_LITERAL_SITE,
    BEFORE,
    BIGQUERY,
    BIGQUERY_ERRORS,
    BIGQUERY_NUMERIC,
    BINARY,
    BINARY_SHAPE_INPUT,
    BOOLEAN,
    CASE_CLOSE,
    CASE_ELSE,
    CASE_OPEN,
    CASE_RESULTS,
    CATALOGUE_FIELDS,
    CATALOGUE_TYPES,
    CHECKED_MAP_TEXT,
    CHECKED_MEMBER,
    CLICKHOUSE,
    CLICKHOUSE_RAISED,
    CLOSED_SETUP,
    CLOSED_TEXT_ELSE,
    CONSTANT_NUMBER,
    DATABRICKS,
    DATABRICKS_ARRAY,
    DECIMAL_QUOTIENT,
    DUCKDB_ERRORS,
    DUCKDB_RAISED,
    EFFECT,
    EFFECT_DONE,
    EMPTY,
    ENTRY_FIELDS,
    ERROR,
    ERROR_STATES,
    EXACT_DOUBLE_LIMIT,
    EXACT_TYPES,
    FIDELITY_RAISES,
    FIRST_ITEM,
    FIXED,
    FLOAT_VECTOR,
    FOLD_COMPARISON,
    FOLD_GUARD,
    FOLD_INPUT,
    GEOMETRY_GUARD,
    H3_CELL_LISTS,
    IF_ARITY,
    INSERT_BODY,
    INT_VECTOR,
    JSON_EXPONENT_CALL,
    JSON_INPUT,
    JSON_INTEGERS,
    JSON_OBJECT_CALL,
    JSON_OBJECT_CAST,
    JSON_ORDER,
    JSON_TEXT_CALL,
    JSON_TYPE_CALL,
    LAMBDA_ARITY,
    LIST_TRANSFORM,
    LITERAL_KEY,
    LITERAL_MAP,
    LITERAL_TEXT,
    LITERAL_WHOLE_KEY,
    LOAD_H3,
    MAP_BUILT,
    MAP_CHECK,
    MAP_ENTRY_FIELDS,
    MAP_INSERT_ARGS,
    MAP_INSERT_SITE,
    MAP_OUTPUT,
    MAP_TYPES,
    MATCH,
    MATCHING_ERROR,
    MAX_VARIANCE_ROWS,
    MAX_ZIP_FIELDS,
    MEMBERSHIP_GUARD,
    NORM_CHECK,
    NULL_NUMBER_COLUMN,
    NUMERIC,
    NUMERIC_RESULT_PRECISION,
    OBJECT_OUTPUT,
    OBJECT_TYPES,
    ORDERED,
    PARSE_INPUT,
    PARSE_LAMBDAS,
    PRECISION_ONLY,
    RADIUS_SITE,
    RAISED_ERROR,
    RAISED_NULL,
    REAL,
    REMOVE_AT_CALL,
    REMOVE_AT_FILTER,
    REPLAY_ENGINES,
    ROUTE_EFFECTS,
    ROUTE_REPLAY,
    ROWS,
    SET_FLAG,
    SLICE_CALL,
    SLICE_FILTER,
    SORTED_KEYS_END,
    SORTED_KEYS_HEAD,
    SORTED_KEYS_TAIL,
    SORTED_OUTPUT,
    SQL_CLOSERS,
    SQL_COMMA,
    SQL_NULL,
    SQL_OPENERS,
    SQL_QUOTES,
    SQL_SELECT,
    SQL_SEPARATOR,
    STAGE_ROWS,
    SUPPLEMENT,
    TEXT_KEYS,
    TEXT_SHAPE_INPUT,
    THOUSANDS_DIVISION,
    TO_ARRAY_CHECK,
    TO_ARRAY_USE,
    TWO_POINTS,
    UNION_CHECK,
    UNION_ROWS,
    UNION_VALUES,
    UNIQUE_VALUES,
    UNSET_FLAG_SITE,
    VARIANCE_GUARD,
    VARIANCE_INPUT,
    VARIANCE_SQUARES,
    VARIANCE_SUMS,
    VECTOR,
    VECTOR_BOUND,
    VECTOR_CHECK,
    VECTOR_LENGTH,
    VECTOR_NORM,
    VECTOR_WIDTH,
    WEEKDAY_SITE,
    WEEKDAYS,
    WKB_PARSE_CODE,
    ZIP_CALL,
    ZIP_INPUT,
)
from scripts.compatibility.exceptions import InputMismatch
from scripts.compatibility.types import Row
from scripts.databricks_receipts.constants import STATE_SUCCEEDED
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


def _zip_object(pairs: list[tuple]) -> frozenset:
    """Contiguous, sorted positional fields, or a map entry's key and value, with scalar values."""
    entry: bool = [key for key, _ in pairs] == list(ENTRY_FIELDS)
    if not 1 <= len(pairs) <= MAX_ZIP_FIELDS:
        raise InputMismatch("unexpected zip width")
    for position, (key, value) in enumerate(pairs, 1):
        positional: bool = entry or key == f"${position}"
        if not positional or type(value) not in (bool, int, str, type(None)):
            raise InputMismatch("unexpected zip field")
    return frozenset((key, type(value).__name__, value) for key, value in pairs)


def _singleton_object(pairs: list[tuple]) -> frozenset:
    if len(pairs) != 1 or type(pairs[0][1]) is not int:
        raise InputMismatch("expected a single integer field")
    return frozenset(pairs)


def _integer_map(pairs: list[tuple]) -> tuple:
    keys: list[str] = [key for key, _ in pairs]
    if keys != sorted(set(keys)) or any(type(v) not in (int, type(None)) for _, v in pairs):
        raise InputMismatch("expected sorted, unique integer or NULL fields")
    return tuple(pairs)


def _wrapped(source: Row) -> bool:
    uses: list[str] = source.get("provenance", {}).get("divergences", {}).get("json_fidelity", [])
    return TO_ARRAY_USE in uses or TO_ARRAY_CHECK in source["sql"]


def _array(value: object) -> tuple:
    """Objects must already have passed the positional field check at decoding."""
    if not isinstance(value, list):
        raise InputMismatch("expected an array")
    items: list[object] = []
    for item in value:
        if isinstance(item, list):
            items.append(_array(item))
        elif isinstance(item, (bool, Decimal)):
            items.append((type(item), item))
        elif item is None or isinstance(item, (str, frozenset)) or type(item) is int:
            items.append(item)
        else:
            raise InputMismatch("unsupported array element")
    return tuple(items)


def _single_key(pairs: list[tuple]) -> Row:
    if len(pairs) > 1:
        raise InputMismatch("object key order is unproved")
    return dict(pairs)


def _sorted_object(pairs: list[tuple]) -> Row:
    """Snowflake sorts object keys: unsorted, repeated or non-ASCII keys are unproved."""
    keys: list[str] = [key for key, _ in pairs]
    if keys != sorted(set(keys)) or not all(key.isascii() for key in keys):
        raise InputMismatch("object key order is unproved")
    return dict(pairs)


def _unsupported_number(text: str) -> None:
    raise InputMismatch(f"unsupported object number: {text}")


def _cell(*, value: object, kind: str) -> object:
    if value is None:
        return None
    if kind == OBJECT_OUTPUT:
        document: object = json.loads(
            str(value),
            object_pairs_hook=_sorted_object,
            parse_float=_unsupported_number,
            parse_constant=_unsupported_number,
        )
        if not isinstance(document, dict):
            raise InputMismatch("expected a JSON object")
        return json.dumps(document, allow_nan=False)
    if kind == ARRAY and isinstance(value, str):
        return _array(json.loads(value, object_pairs_hook=_zip_object))
    if kind == APPENDED_ARRAY and isinstance(value, str):
        return _array(json.loads(value, parse_float=Decimal, object_pairs_hook=_singleton_object))
    if kind == MAP_OUTPUT and isinstance(value, str):
        fields: object = json.loads(value, object_pairs_hook=_integer_map)
        if not isinstance(fields, tuple):
            raise InputMismatch("expected an object")
        return fields
    if kind == VECTOR:
        components: object = json.loads(value) if isinstance(value, str) else value
        if not isinstance(components, (tuple, list)) or not all(
            type(x) in (int, float, str) and math.isfinite(float(x)) for x in components
        ):
            raise InputMismatch("invalid vector components")
        return tuple(struct.pack(">d", float(x)) for x in components)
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


def _error_state(target: Row) -> str | None:
    """The SQLSTATE of a target's own data exception; None for syntax, binding and the rest."""
    error: Row = target[ERROR]
    if target.get("source_dialect") == BIGQUERY:
        return next(
            (state for prefix, state in BIGQUERY_ERRORS if re.match(prefix, error["message"])), None
        )
    return error.get("sqlstate") if error.get("sqlstate") in ERROR_STATES else None


def raised_message(target: Row) -> str | None:
    """The Snowflake error a translation raises itself, as the reader spelled it."""
    message: str = target[ERROR]["message"]
    match: re.Match[str] | None = re.match(RAISED_ERROR, message) or re.fullmatch(
        CLICKHOUSE_RAISED, message, flags=re.DOTALL
    )
    return match[1] if match else None


def _reader_error(message: str) -> Row:
    """DuckDB spells a reader's own raise inside a failed cast and names no SQLSTATE."""
    raised: re.Match[str] | None = re.match(DUCKDB_RAISED, message)
    if raised:
        return {ERROR: {"message": raised[1]}}
    state: str | None = next(
        (state for prefix, state in DUCKDB_ERRORS if re.match(prefix, message)), None
    )
    return {ERROR: {"message": message, "sqlstate": state}}


def _replayed_error(*, connection: duckdb.DuckDBPyConnection, row: Row) -> str:
    """The reader must still fail on replay, and with the source's own class."""
    try:
        connection.execute(row["conversion"]["sql"]).fetchall()
    except duckdb.Error as error:
        if same_error(source=row["expected"], target=_reader_error(str(error))):
            return MATCHING_ERROR
    return "reader_mismatch"


def same_error(*, source: Row, target: Row) -> bool:
    """A raised Snowflake code must be the source's own; a native error must share its SQLSTATE."""
    raised: str | None = raised_message(target)
    if raised is not None:
        return raised.startswith(f"sqlbabel:{source[ERROR]['errno']}#")
    state: str | None = _error_state(target)
    return state is not None and state == source[ERROR]["sqlstate"]


def replay_connection() -> duckdb.DuckDBPyConnection:
    """Load the installed H3 extension the reader's setup names, then lock the session."""
    connection: duckdb.DuckDBPyConnection = duckdb.connect()
    connection.execute(LOAD_H3)
    connection.execute("SET enable_external_access = false")
    connection.execute(REPLAY_SESSION)
    return connection


def compare_rows(
    *, connection: duckdb.DuckDBPyConnection, row: Row, receipt: Row, results: Path
) -> tuple[str, str | None]:
    """Replay catalogue changes in a fresh database because cursors share persistent tables."""
    if not row["conversion"]["setup"]:
        return _compare(connection=connection, row=row, receipt=receipt, results=results)
    setup: list[str] = row["conversion"]["setup"]
    catalogue: bool = CLOSED_SETUP in receipt
    if catalogue and receipt[CLOSED_SETUP] != setup:
        return "requires_script", None
    if not catalogue and len(setup) > 1 and receipt.get("registered_setup") != setup:
        return "requires_script", None
    if setup == [LOAD_H3]:
        with replay_connection() as isolated:
            return _compare(connection=isolated, row=row, receipt=receipt, results=results)
    with (
        duckdb.connect(config={"enable_external_access": False})
        if catalogue
        else connection.cursor()
    ) as isolated:
        if catalogue:
            isolated.execute(REPLAY_SESSION)
        for statement in setup:
            isolated.execute(statement)
        return _compare(connection=isolated, row=row, receipt=receipt, results=results)


def _vector_schema(*, field: pyarrow.DataType, middle: str, target: str) -> bool:
    if not pyarrow.types.is_fixed_size_list(field) or field.value_field.nullable:
        return False
    size: int = field.list_size
    return (field.value_type, middle, target) in (
        (pyarrow.int32(), f"INTEGER[{size}]", INT_VECTOR),
        (pyarrow.float32(), f"FLOAT[{size}]", FLOAT_VECTOR),
    )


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
    if source["outcome"] == target["outcome"] == ERROR and same_error(source=source, target=target):
        return _replayed_error(connection=connection, row=row), None
    if source["outcome"] != ROWS or target["outcome"] != ROWS:
        return f"review_{source['outcome']}_vs_{target['outcome']}", None
    original: pyarrow.Table = _table(
        data=(results / f"{row['hash']}.arrow").read_bytes(), metadata=source
    )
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
        for a, b, c, field in zip(
            source["columns"], target["columns"], columns, original.schema, strict=True
        ):
            if _supported(source=a, target=b, intermediate=c):
                continue
            if (
                receipt.get(SUPPLEMENT, {}).get("target") == DATABRICKS
                and receipt.get("registered_setup")
                and a["name"] == b["name"] == c[0]
                and (
                    (a["type_name"], str(c[1]), b["type_name"]) == DATABRICKS_ARRAY
                    or (a["type_name"], str(c[1]), b["type_name"]) == OBJECT_TYPES
                    or (MAP_CHECK in sql or MAP_BUILT in sql)
                    and (a["type_name"], str(c[1]), b["type_name"]) == MAP_TYPES
                    or a["type_name"] == VECTOR
                    and _vector_schema(field=field.type, middle=str(c[1]), target=b["type_name"])
                )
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
    if SUPPLEMENT in receipt:
        final: list[tuple] = receipt[SUPPLEMENT]["rows"]
    else:
        final = _values(
            _table(data=base64.b64decode(receipt["arrow"], validate=True), metadata=target)
        )
    schema: list[Row] = source["columns"]
    if receipt.get("registered_setup") and (
        _wrapped(row["conversion"])
        or APPEND_USE
        in row["conversion"].get("provenance", {}).get("divergences", {}).get("json_fidelity", [])
    ):
        schema = [
            {**c, "type_name": APPENDED_ARRAY} if c["type_name"] == ARRAY else c for c in schema
        ]
    expected: list[tuple] = _normalized(records=_values(original), columns=schema)
    actual: list[tuple] = _normalized(records=middle, columns=schema)
    if not same_rows(order=row["order"], left=expected, right=actual):
        return "reader_mismatch", digest(repr(actual).encode())
    if not same_rows(
        order=row["order"],
        left=expected,
        right=_normalized(records=final, columns=schema),
    ):
        return "target_mismatch", digest(repr(actual).encode())
    if different_decimal:
        verified: bool = bool(expected) and _same_engine_or_replayed(row=row, columns=columns)
        middle_hash: str | None = digest(repr(actual).encode()) if verified else None
        return PRECISION_ONLY, middle_hash
    if not _same_engine_or_replayed(row=row, columns=columns):
        return "engine_changed", None
    return ROWS if expected else EMPTY, None


@cache
def _reviews() -> Row:
    return json.loads(Path("coverage/translation-duckdb/route-differences.json").read_bytes())


@cache
def _rules(name: str) -> Row:
    return tomllib.loads((Path("crates/sqlbabel-policy") / name).read_text())["divergences"]


def _writer_policy(link: Row) -> str:
    target: str = link["writer"]["target"]
    return "policy-duckdb.toml" if target == BIGQUERY else f"policy-duckdb-{target}.toml"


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
            "writer_policy": {k: _rules(_writer_policy(link))[k] for k in writer},
            "receipt": receipt.get("sha256") or receipt["metadata_sha256"],
            "observation": observed,
        }
    )


def precision_warning(*, row: Row, link: Row, middle: str | None, observed: str) -> str | None:
    """BigQuery's dropped decimal parameters, allowed by policy for equal, replayed values."""
    if (
        middle is None
        or observed != PRECISION_ONLY
        or row["mode"] != ALLOWED
        or link["writer"]["target"] != BIGQUERY
    ):
        return None
    return _rules("policy-duckdb.toml")[NUMERIC_RESULT_PRECISION]["reason"]


def disclosed(
    *, row: Row, link: Row, receipt: Row, middle: str | None, observed: str
) -> tuple[str | None, str]:
    """A replay's warning and observation: BigQuery's dropped decimal parameters, or a review."""
    if precision := precision_warning(row=row, link=link, middle=middle, observed=observed):
        return precision, ROWS
    return (
        reviewed_warning(row=row, link=link, receipt=receipt, middle=middle, observed=observed),
        observed,
    )


def reviewed_warning(
    *, row: Row, link: Row, receipt: Row, middle: str | None, observed: str
) -> str | None:
    if middle is None or not (
        link["writer"]["target"] == BIGQUERY
        and row["mode"] == ALLOWED
        or link["writer"]["target"] == CLICKHOUSE
    ):
        return None
    review: Row | None = _reviews().get(row["ref"])
    if not review or review["sha256"] != difference_key(
        row=row, link=link, receipt=receipt, middle=middle, observed=observed
    ):
        return None
    return review["warning"]


def _bounded(value: object) -> bool:
    return (
        isinstance(value, (int, Decimal))
        and not isinstance(value, bool)
        and value == int(value)
        and abs(value) < 2**53
    )


def _valid(*, value: object, vector: bool, normalize: bool, zipped: bool) -> bool:
    if value is None:
        return True
    if not isinstance(value, str):
        return False
    try:
        items: list = json.loads(value)
    except ValueError:
        return False
    if not isinstance(items, list) or json.dumps(items, separators=(",", ":")) != value:
        return False
    if vector:
        return (
            len(items) == VECTOR_WIDTH
            and (not normalize or any(items))
            and all(
                type(x) in (int, float) and abs(x) <= VECTOR_BOUND and x * 2 == int(x * 2)
                for x in items
            )
        )
    return all(
        x is None or isinstance(x, str) or _bounded(x) or (zipped and isinstance(x, bool))
        for x in items
    )


def _wrapper_input(value: object) -> bool:
    if value is None:
        return True
    if not isinstance(value, str):
        return False
    try:
        item: object = json.loads(value, object_pairs_hook=_singleton_object)
    except (ValueError, InputMismatch):
        return False
    if isinstance(item, frozenset):
        return all(_bounded(v) for _, v in item)
    if isinstance(item, list):
        return all(_bounded(v) for v in item)
    return (
        item is None
        or isinstance(item, str)
        or _bounded(item)
        or (
            isinstance(item, float)
            and math.isfinite(item)
            and str(item) == value
            and abs(item) < 2**53
            and item * 2 == int(item * 2)
        )
    )


def _inputs(*, sql: str, vector: bool, zipped: bool, appended: bool, wrapped: bool) -> bool:
    normalize: bool = NORM_CHECK in sql
    _, marker, body = sql.partition('WITH "INPUT" AS (')
    query, end, _ = body.partition(") SELECT ")
    if not marker or not end or not query.startswith("SELECT ") or SQL_SEPARATOR in query:
        return False
    with duckdb.connect(config={"enable_external_access": False}) as db:
        result: duckdb.DuckDBPyConnection = db.execute(query)
        names: list[str] = [c[0] for c in result.description]
        for record in result.fetchall():
            if appended and any(value is None for value in record):
                return False
            for name, value in zip(names, record, strict=True):
                if wrapped and f'CAST("INPUT"."{name}" AS VARCHAR), false' in sql:
                    if not _wrapper_input(value):
                        return False
                    continue
                if name in ARRAY_INPUTS and not _valid(
                    value=value, vector=vector, normalize=normalize, zipped=zipped
                ):
                    return False
                if (
                    name == ARRAY_ELEMENT
                    and value is not None
                    and not (_bounded(value) or (not zipped and isinstance(value, str)))
                ):
                    return False
    return True


def _map_sites(sql: str) -> set[str]:
    constructors: list[str] = re.findall(
        r"list_filter\(\[(.*?)\], lambda pair: pair\[1\] IS NOT NULL\)", sql
    )
    if len(constructors) != 2 * sql.count(MAP_CHECK):
        return set()
    for entries in constructors:
        keys: list[str] = re.findall(r"\('([A-Za-z0-9]+)', CAST\(", entries)
        if not keys or len(set(keys)) != len(keys) or len(keys) != entries.count("('"):
            return set()
    sites: Counter[str] = Counter(
        re.findall(r"sqlbabel:100103#([a-f0-9]{12}): Duplicate field key", sql)
    )
    if sites.total() != len(constructors):
        return set()
    sites.update(re.findall(r"sqlbabel\.variant_json_text_v2\('#([a-f0-9]{12})', ", sql))
    return {tag for tag, count in sites.items() if sql.count("#" + tag) == count}


def _projection_input(*, query: str, cast_object: bool) -> bool:
    positional: re.Match[str] | None = re.fullmatch(
        r'SELECT \* REPLACE \(CAST\("ORDINAL" AS DECIMAL\(\d+,0\)\) AS "ORDINAL"\) FROM \((.*)\)',
        query,
    )
    if positional:
        query = positional[1]
    ordinal: str = r"\d+" if positional else r"CAST\(\d+ AS DECIMAL\(\d+,0\)\)"
    for i, branch in enumerate(query.split(" UNION ALL SELECT ")):
        match: re.Match[str] | None = re.fullmatch(
            (f'SELECT {ordinal} AS "ORDINAL", ' if not i else f"{ordinal}, ")
            + r"(?:'([^']*)'|CAST\(NULL AS VARCHAR\))"
            + ("" if i else ' AS "A"'),
            branch,
        )
        if not match:
            return False
        if match[1] is None:
            continue
        try:
            item: object = json.loads(match[1], object_pairs_hook=_single_key)
            if cast_object and isinstance(item, str):
                item = json.loads(item, object_pairs_hook=_single_key)
        except (ValueError, InputMismatch):
            return False
        if isinstance(item, float) and not math.isfinite(item):
            return False
        if cast_object and not isinstance(item, dict):
            return False
    return True


def _json_projection_sites(sql: str) -> set[str]:
    """Only direct projections of the registered writer's complete literal column."""
    _, marker, body = sql.partition(JSON_INPUT)
    query, end, projection = body.partition(") SELECT ")
    if (
        not marker
        or not end
        or not projection.removesuffix(') AS "_sqlbabel_output"').endswith(JSON_ORDER)
    ):
        return set()
    tags: Counter[str] = Counter(
        re.findall(
            r"sqlbabel\.json_checked_v7\('#([a-f0-9]{12})', CAST\(\"INPUT\"\.\"A\" AS VARCHAR\), "
            r"false, CAST\(\[\] AS VARCHAR\[\]\), \['\$'\]\)",
            projection,
        )
    )
    if (
        not tags
        or (JSON_TYPE_CALL not in projection and JSON_EXPONENT_CALL not in projection)
        or not _projection_input(query=query, cast_object=JSON_OBJECT_CAST in projection)
    ):
        return set()
    tags.update(
        re.findall(
            r"sqlbabel:100071#([a-f0-9]{12}): Failed to cast variant value to OBJECT", projection
        )
    )
    if JSON_OBJECT_CAST in projection:
        tags.update(
            re.findall(
                r"sqlbabel\.json_checked_v7\('#([a-f0-9]{12})', CAST\(json_extract_string\(v, "
                r"'\$'\) AS VARCHAR\), false, CAST\(\[\] AS VARCHAR\[\]\), \['\$'\]\)",
                projection,
            )
        )
    wrapper: re.Match[str] | None = re.match(
        r"^SELECT \* REPLACE \(CAST\(sqlbabel\.variant_json_text_v2\('#([a-f0-9]{12})', "
        r'"(\w+)"\) AS JSON\) AS "\2"\) FROM \(',
        sql,
    )
    if wrapper:
        tags[wrapper[1]] += 1
    return {tag for tag, count in tags.items() if sql.count("#" + tag) == count}


def _quotient_sites(sql: str) -> set[str]:
    """The registered helper raises only on zero. Check its divisor against the original guard."""
    sites: list[str] = re.findall(r"sqlbabel\.decimal_quotient_v2\('#([a-f0-9]{12})', ", sql)
    if len(sites) != 1 or sql.count(DECIMAL_QUOTIENT) != 1 or sql.count("#" + sites[0]) != 1:
        return set()
    before, _, args = sql.partition(DECIMAL_QUOTIENT)
    if re.search(r" AS HUGEINT\), 2678400000000000, 6, true\) AS DECIMAL\(38,0\)\)", args):
        return set(sites)
    guard: re.Match[str] | None = re.search(
        r'CASE WHEN (count\((?:DISTINCT )?"\w+"\."\w+"\)(?: OVER \([^()]*\))?) '
        r"< ([12]) THEN NULL ELSE CAST\(CAST\($",
        before,
    )
    if not guard:
        return set()
    count: str = guard[1]
    factor: str = count if int(guard[2]) == 1 else f"({count} - 1)"
    divisor: str = f", CAST(CAST({count} * {factor} AS DECIMAL(38,0)) AS HUGEINT), 6, true)"
    return set(sites) if divisor in args else set()


def _text_variance_sites(sql: str) -> set[str]:
    """The writer verifies the moment formula. Bound both sums in exact half units."""
    query, _, projection = sql.removeprefix(JSON_INPUT).partition(") SELECT ")
    branches: list[str] = query.split(" UNION ALL SELECT ")
    if not sql.startswith(JSON_INPUT) or len(branches) > MAX_VARIANCE_ROWS:
        return set()
    for i, branch in enumerate(branches):
        if not re.fullmatch(
            ("" if i else "SELECT ")
            + r"CAST\([0-9]+ AS DECIMAL\([0-9]+,0\)\)"
            + ("" if i else ' AS "ORDINAL"')
            + r", '-?[0-9]{1,3}(?:\.5)?'"
            + ("" if i else ' AS "X"'),
            branch,
        ):
            return set()
    casts: list[str] = re.findall(r"sqlbabel:100038#([a-f0-9]{12}):", projection)
    sums: list[str] = re.findall(r"float_sum_order#([a-f0-9]{12}):", projection)
    if (
        VARIANCE_INPUT not in projection
        or not projection.endswith(' FROM "INPUT"')
        or len(casts) != 1
        or len(sums) != VARIANCE_SUMS
        or sums[0] != sums[1]
        or casts[0] == sums[0]
        or projection.count("#") != len(casts) + len(sums)
    ):
        return set()
    return {casts[0], sums[0]}


def _text_parse_sites(*, sql: str, target: str) -> set[str]:
    """Each closed or literal text maps to its result, so the reader replay rules out raises."""
    inputs: list[str] = re.findall(PARSE_INPUT, sql)
    literal: bool = (
        bool(inputs)
        and all(re.fullmatch(LITERAL_TEXT, text) for text in inputs)
        and bool(re.fullmatch(CONSTANT_NUMBER, target))
    )
    if not any(f"lambda {name}:" in sql for name in PARSE_LAMBDAS) or not (
        literal or (sql.startswith(JSON_INPUT) and CLOSED_TEXT_ELSE in target)
    ):
        return set()
    return set(
        re.findall(
            r"CAST\('sqlbabel:10003[89]#([a-f0-9]{12}): "
            r"Numeric value (?:out of range|is not recognized)' AS INTEGER\)",
            sql,
        )
    )


def _fold_sites(sql: str) -> set[str]:
    """The writer matches the complete fold. Check every input against the safe alphabet."""
    query, _, projection = sql.removeprefix(JSON_INPUT).partition(") SELECT ")
    if not sql.startswith(JSON_INPUT) or not projection.endswith(JSON_ORDER):
        return set()
    wrapper: re.Match[str] | None = re.fullmatch(
        r'SELECT \* REPLACE \(CAST\("ORDINAL" AS DECIMAL\(\d+,0\)\) AS "ORDINAL"\) FROM \((.*)\)',
        query,
        re.DOTALL,
    )
    ordinal: str = r"\d+" if wrapper else r"CAST\(\d+ AS DECIMAL\(\d+,0\)\)"
    branches: list[str] = (wrapper[1] if wrapper else query).split(" UNION ALL SELECT ")
    if not re.fullmatch(
        rf'SELECT {ordinal} AS "ORDINAL", {FOLD_INPUT} AS "[AS]", '
        rf'{FOLD_INPUT} AS "P"(?:, {FOLD_INPUT} AS "R")?',
        branches[0],
    ) or not all(
        re.fullmatch(rf"{ordinal}, {FOLD_INPUT}, {FOLD_INPUT}(?:, {FOLD_INPUT})?", branch)
        for branch in branches[1:]
    ):
        return set()
    tags: list[str] = re.findall(
        r"lambda folded: CASE WHEN regexp_matches\(folded, '\[[^']+\]'\) THEN "
        r"CAST\(CAST\(CAST\('case_folding#([a-f0-9]{12}): "
        r"case-insensitive text holding a letter whose folding no recording shows' AS INTEGER\)",
        projection,
    )
    inputs: list[str] = re.findall(
        r'lower\(list_transform\(\[(?:list_transform\(\[)?"INPUT"\."([ASPR])"\]', projection
    )
    if (
        len(tags) != len(inputs)
        or len(tags) != sql.count("#")
        or len(tags) != projection.count("lambda folded:")
    ):
        return set()
    return set(tags)


def _literal_kind_sites(sql: str) -> set[str]:
    """Recheck every literal before discharging checked parsing or a typed-string guard."""
    query, separator, projection = sql.removeprefix(JSON_INPUT).partition(") SELECT ")
    if not separator or not projection.endswith(JSON_ORDER) or JSON_TYPE_CALL not in projection:
        return set()
    positional: re.Match[str] | None = re.fullmatch(
        r'SELECT \* REPLACE \(CAST\("ORDINAL" AS DECIMAL\(\d+,0\)\) AS "ORDINAL"\) FROM \((.*)\)',
        query,
    )
    ordinal: str = r"\d+" if positional else r"CAST\(\d+ AS DECIMAL\(\d+,0\)\)"
    tags: Counter[str] = Counter()
    branches: str = positional[1] if positional else query
    for i, branch in enumerate(branches.split(" UNION ALL SELECT ")):
        match: re.Match[str] | None = re.fullmatch(
            (f'SELECT {ordinal} AS "ORDINAL", ' if not i else f"{ordinal}, ")
            + r"(?:json\('([^']*)'\)|CAST\(NULL AS JSON\)|"
            r"sqlbabel\.json_checked_v7\('#([a-f0-9]{12})', CAST\('([^']*)' AS VARCHAR\), "
            r"false, CAST\(\[\] AS VARCHAR\[\]\), \['\$'\]\))" + ("" if i else r' AS "\w+"'),
            branch,
        )
        if not match:
            return set()
        text: str | None = match[3] if match[2] else match[1]
        if text is None:
            continue
        try:
            value: object = json.loads(text, parse_constant=_unsupported_number)
        except (ValueError, InputMismatch):
            return set()
        if re.search(r"[0-9]{4}-[0-9]{2}-[0-9]{2}", json.dumps(value)):
            return set()
        if match[2]:
            if not (
                (isinstance(value, str) and not re.search(r"\\u|\x00", text))
                or re.fullmatch(r"[1-9][0-9]{19,37}|(?:0|[1-9][0-9]{0,17})\.0", text)
            ):
                return set()
            tags[match[2]] += 1
    tags.update(
        re.findall(
            r"CAST\('variant_typed_values#([a-f0-9]{12}): a string that may be a typed value "
            r"in Snowflake' AS INTEGER\)",
            projection,
        )
    )
    return {tag for tag, count in tags.items() if sql.count("#" + tag) == count}


def _typed_literal_sites(sql: str) -> set[str]:
    """Check the hex pairs, retained decimal digits and UTC millisecond inputs independently."""
    query, separator, projection = sql.removeprefix(JSON_INPUT).partition(") SELECT ")
    if not separator or not projection.endswith(JSON_ORDER):
        return set()
    tags: Counter[str] = Counter()
    for branch in query.split(" UNION ALL SELECT "):
        cell: str = re.sub(
            r'^(?:SELECT )?CAST\(\d+ AS DECIMAL\(\d+,0\)\)(?: AS "ORDINAL")?, ', "", branch
        )
        clock: re.Match[str] | None = re.match(
            r"list_transform\(\[CAST\('\d{4}-\d\d-\d\d(?: \d\d:\d\d:\d\d(?:\.\d{1,3})?"
            r"(?:[+-]\d\d:\d\d)?)?' AS (?:DATE|TIMESTAMP|TIMESTAMP_NS|TIMESTAMPTZ)\)\], lambda t: ",
            cell,
        )
        binary: re.Match[str] | None = re.match(
            r"unhex\(list_transform\(\[(?:'(?:[0-9A-Fa-f]{2})*'|NULL)\], lambda src: ", cell
        )
        number: re.Match[str] | None = re.match(
            r"sqlbabel\.json_checked_v7\('#([a-f0-9]{12})', CAST\(list_transform\("
            r"\[CAST\(([0-9]{1,9})\.([0-9]{1,5}) AS DECIMAL\((\d+),(\d+)\)\)\], lambda d: ",
            cell,
        )
        floating: re.Match[str] | None = re.match(
            r"CAST\(list_transform\(\[CAST\(CAST\(([0-9]+(?:\.[0-9]+)?(?:[eE][+-]?[0-9]+)?)"
            r" AS DOUBLE\) AS DOUBLE\)\], lambda held_double: ",
            cell,
        )
        if floating and 0 < float(floating[1]) < math.inf:
            tags.update(
                re.findall(
                    r"json_fidelity#([a-f0-9]{12}): a FLOAT in a VARIANT that is negative zero",
                    cell,
                )
            )
        elif clock:
            tags.update(
                re.findall(r"variant_typed_values#([a-f0-9]{12}): a value whose VARIANT text", cell)
            )
        elif binary:
            tags.update(
                re.findall(
                    r"sqlbabel:100115#([a-f0-9]{12}): The following string is not a "
                    r"legal hex-encoded value",
                    cell,
                )
            )
        elif (
            number
            and len(number[3]) == int(number[5])
            and len(number[2] + number[3]) <= int(number[4])
        ):
            tags[number[1]] += 1
        else:
            return set()
    return {tag for tag, count in tags.items() if sql.count("#" + tag) == count}


def _point_sites(sql: str) -> set[str]:
    """Point constructors and their binary encodings preserve both coordinates."""
    query, separator, projection = sql.removeprefix(JSON_INPUT).partition(") SELECT ")
    if not separator or not projection.endswith(' FROM "INPUT"'):
        return set()
    cells: str = re.sub(r'^SELECT CAST\(\d+ AS DECIMAL\(\d+,0\)\) AS "ORDINAL", ', "", query)
    number: str = r"(?:0|-?[1-9]|-?[1-7][0-9]|-?80)"
    tags: Counter[str] = Counter(
        re.findall(
            r"CAST\('sqlbabel:10028[12]#([a-f0-9]{12}): Not a point' AS INTEGER\)", projection
        )
    )
    if re.fullmatch(rf"'POINT\({number} {number}\)' AS \"V\"", cells):
        parsed: list[str] = re.findall(
            r"CAST\('sqlbabel:100256#([a-f0-9]{12}): Error parsing geometry input' AS INTEGER\)",
            projection,
        )
        direct: int = projection.count(
            'list_transform(["INPUT"."V"], lambda raw: IF(regexp_matches(raw, '
        )
        binary: int = projection.count(
            'hex(list_transform([list_transform([list_transform(["INPUT"."V"]'
        )
        if (
            not direct
            or direct + binary != len(parsed)
            or binary != projection.count("Expected a point for binary output")
        ):
            return set()
        tags.update(parsed)
    elif not re.fullmatch(
        rf'CAST\({number} AS DOUBLE\) AS "X", CAST\({number} AS DOUBLE\) AS "Y"', cells
    ) or not projection.count('row("INPUT"."X","INPUT"."Y")],lambda pt:'):
        return set()
    return {tag for tag, count in tags.items() if sql.count("#" + tag) == count}


def _rectangle_sites(*, query: str, projection: str) -> set[str]:
    """Both operands parse and the denominator has positive width and height."""
    cells: str = re.sub(r'^SELECT CAST\(\d+ AS DECIMAL\(\d+,0\)\) AS "ORDINAL", ', "", query)
    left, separator, right = cells.removesuffix(' AS "W"').partition(' AS "V", ')
    if not separator or not cells.endswith(' AS "W"'):
        return set()
    for operand in (left, right):
        ring: re.Match[str] | None = re.fullmatch(
            r"'POLYGON\(\(([0-9]) 0,([0-9]) 0,\2 ([1-9]),\1 \3,\1 0\)\)'", operand
        )
        if not (ring and int(ring[1]) < int(ring[2])) and not re.fullmatch(
            r"CAST\(NULL AS VARCHAR\)|'POINT\([0-7]?[0-9] [0-7]?[0-9]\)'", operand
        ):
            return set()
    tags: Counter[str] = Counter(
        re.findall(
            r"CAST\('sqlbabel:100256#([a-f0-9]{12}): Error parsing geometry input' AS INTEGER\)",
            projection,
        )
    )
    if len(re.findall(r'list_transform\(\["INPUT"\."[VW]"\], lambda raw:', projection)) != sum(
        tags.values()
    ):
        return set()
    if left.startswith("'POLYGON((") and right.startswith("'POLYGON(("):
        tags.update(
            re.findall(
                r"CAST\('sqlbabel:100051#([a-f0-9]{12}): Division by zero' AS INTEGER\)", projection
            )
        )
    return {tag for tag, count in tags.items() if projection.count("#" + tag) == count}


def _pair_sites(*, query: str, projection: str) -> set[str]:
    """Canonical operands parse, and operands without a reference keep one shared reference."""
    coordinate: str = r"(?:0|-?[1-9][0-9]{0,8})"
    pair: str = rf"{coordinate} {coordinate}"
    shape: str = (
        rf"'(?:POINT\({pair}\)|LINESTRING\({pair}(?:,{pair})+\)"
        rf"|POLYGON\(\(({pair})(?:,{pair}){{2,3}},\1\)\))'|CAST\(NULL AS VARCHAR\)"
    )
    literal: str = r"('[^']*'|CAST\(NULL AS VARCHAR\))"
    points: bool = True
    for index, branch in enumerate(query.split(" UNION ALL SELECT ")):
        cell: str = re.sub(r"^CAST\(\d+ AS DECIMAL\(\d+,0\)\)", "", branch.removeprefix("SELECT "))
        layout: str = (
            rf' AS "ORDINAL", {literal} AS "V", {literal} AS "W"'
            if not index
            else rf", {literal}, {literal}"
        )
        operands: re.Match[str] | None = re.fullmatch(layout, cell)
        if not operands or not all(re.fullmatch(shape, operand) for operand in operands.groups()):
            return set()
        points = points and not any(
            operand.startswith(("'LINE", "'POLY")) for operand in operands.groups()
        )
    tags: Counter[str] = Counter(
        re.findall(
            r"CAST\('sqlbabel:100256#([a-f0-9]{12}): Error parsing geometry input' AS INTEGER\)",
            projection,
        )
    )
    if len(re.findall(r'list_transform\(\["INPUT"\."[VW]"\], lambda raw:', projection)) != sum(
        tags.values()
    ):
        return set()
    tags.update(re.findall(THOUSANDS_DIVISION, projection))
    if points:
        tags.update(re.findall(TWO_POINTS, projection))
    if len(set(re.findall(r"struct_pack\(wkt := g\[1\], srid := ([^)]+)\)", projection))) == 1:
        tags.update(
            re.findall(
                r"CAST\('sqlbabel:100388#([a-f0-9]{12}): Incompatible SRID' AS INTEGER\)",
                projection,
            )
        )
    return {tag for tag, count in tags.items() if projection.count("#" + tag) == count}


def _shape_sites(sql: str) -> set[str]:
    """A canonical WKT literal parses before the reader checks the shape's domain."""
    query, separator, projection = sql.removeprefix(JSON_INPUT).partition(") SELECT ")
    if not separator or not re.search(
        r' FROM "INPUT"(?: ORDER BY "INPUT"\."ORDINAL" ASC NULLS LAST)?$', projection
    ):
        return set()
    if query.endswith(' AS "W"'):
        return _rectangle_sites(query=query, projection=projection) | _pair_sites(
            query=query, projection=projection
        )
    if query.split(" UNION ALL SELECT ")[0].endswith(' AS "W"'):
        return _pair_sites(query=query, projection=projection)
    coordinate: str = r"(?:0|-?[1-9][0-9]{0,8})"
    pair: str = rf"{coordinate} {coordinate}"
    shape: str = (
        rf"POINT\({pair}\)|LINESTRING\({pair}(?:,{pair})+\)"
        rf"|POLYGON\(\(({pair})(?:,{pair}){{2,3}},\1\)\)"
    )
    branches: list[str] = query.split(" UNION ALL SELECT ")
    if len(branches) == 1:
        branches[0] = re.sub(NULL_NUMBER_COLUMN, "", branches[0])
    for index, branch in enumerate(branches):
        cell: str = re.sub(r"^CAST\(\d+ AS DECIMAL\(\d+,0\)\)", "", branch.removeprefix("SELECT "))
        if not index:
            if not cell.startswith(' AS "ORDINAL", ') or not cell.endswith(' AS "V"'):
                return set()
            cell = cell.removeprefix(' AS "ORDINAL", ').removesuffix(' AS "V"')
        elif cell.startswith(", "):
            cell = cell.removeprefix(", ")
        else:
            return set()
        if cell.startswith("'GEOMETRYCOLLECTION(") and cell.endswith(")'"):
            members: list[str] = re.split(
                r"(?<=\)),", cell.removeprefix("'GEOMETRYCOLLECTION(").removesuffix(")'")
            )
            if not all(re.fullmatch(shape, member) for member in members):
                return set()
        elif not re.fullmatch(rf"CAST\(NULL AS VARCHAR\)|'(?:{shape})'", cell):
            return set()
    tags: Counter[str] = Counter(
        re.findall(
            r"CAST\('sqlbabel:100256#([a-f0-9]{12}): Error parsing geometry input' AS INTEGER\)",
            projection,
        )
    )
    if projection.count('list_transform(["INPUT"."V"], lambda raw: IF(regexp_matches(raw, ') != sum(
        tags.values()
    ):
        return set()
    tags.update(re.findall(THOUSANDS_DIVISION, projection))
    return {tag for tag, count in tags.items() if sql.count("#" + tag) == count}


def _constructor_sites(sql: str) -> set[str]:
    """Canonical WKT and complete WKB literals always parse, so the constructor never raises."""
    query, separator, projection = sql.removeprefix(JSON_INPUT).partition(") SELECT ")
    if not separator or not re.search(
        r' FROM "INPUT"(?: ORDER BY "INPUT"\."ORDINAL" ASC NULLS LAST)?$', projection
    ):
        return set()
    sites: list[tuple[str, str, str]] = re.findall(
        r"lambda g: CASE WHEN g\[1\] IS NULL( OR g\[2\] <> 4326)? THEN "
        r"CAST\(CAST\('sqlbabel:(10025[45])#([a-f0-9]{12}): Error parsing geometry input'",
        projection,
    )
    if not sites or projection.count("lambda g: ") != len(sites):
        return set()
    geographic: bool = any(site[0] for site in sites)
    codes: set[str] = {site[1] for site in sites}
    wkb: bool = codes == {WKB_PARSE_CODE}
    binary: bool = BINARY_SHAPE_INPUT in projection
    if len(codes) != 1 or (binary and not wkb):
        return set()
    coordinate: str = r"(?:0|-?[1-9][0-9]{0,8})"
    pair: str = rf"{coordinate} {coordinate}"
    srid: str = "SRID=4326;" if geographic else r"SRID=[1-9][0-9]{0,8};"
    text: str = (
        rf"(?:{srid})?(?:POINT\({pair}\)|LINESTRING\({pair}(?:,{pair})+\)"
        rf"|POLYGON\(\(({pair})(?:,{pair}){{2,3}},\1\)\))"
    )
    reference: str = "E6100000" if geographic else "[0-9A-F]{6}[0-7][0-9A-F]"
    shape: str = (
        rf"0101000000[0-9A-F]{{32}}|0101000020{reference}[0-9A-F]{{32}}"
        r"|01030000000100000005000000[0-9A-F]{160}"
        if wkb
        else text
    )
    legal: str = (
        rf"unhex\(list_transform\(\['(?:{shape})'\], lambda src: CASE WHEN src IS NOT NULL THEN "
        r"coalesce\(CASE WHEN regexp_full_match\(src, '\(\?:\[0-9A-Fa-f\]\{2\}\)\*'\) THEN "
        r"upper\(src\) END, CAST\(CAST\(CAST\('sqlbabel:100115#([a-f0-9]{12}): The following "
        r"string is not a legal hex-encoded value' AS INTEGER\) AS \"NULL\"\) AS VARCHAR\)\) "
        r"END\)\[1\]\)"
    )
    column: str = "B" if binary else "V"
    call: str = BINARY_SHAPE_INPUT if binary else TEXT_SHAPE_INPUT
    if projection.count(f'"INPUT"."{column}"') != projection.count(call) or call not in projection:
        return set()
    checked: Counter[str] = Counter(site[2] for site in sites)
    for index, branch in enumerate(query.split(" UNION ALL SELECT ")):
        cell: str = re.sub(r"^CAST\(\d+ AS DECIMAL\(\d+,0\)\)", "", branch.removeprefix("SELECT "))
        if not index:
            if not cell.startswith(' AS "ORDINAL", ') or not cell.endswith(f' AS "{column}"'):
                return set()
            cell = cell.removeprefix(' AS "ORDINAL", ').removesuffix(f' AS "{column}"')
        elif cell.startswith(", "):
            cell = cell.removeprefix(", ")
        else:
            return set()
        if binary:
            hexed: re.Match[str] | None = re.fullmatch(legal, cell)
            if not hexed:
                return set()
            checked[hexed[1]] += 1
        elif not re.fullmatch(rf"CAST\(NULL AS VARCHAR\)|'(?:{shape})'", cell):
            return set()
    return {tag for tag, count in checked.items() if sql.count("#" + tag) == count}


def _singleton_sites(sql: str) -> set[str]:
    """The registered text writer gets a string, never a document requiring key sorting."""
    tags: Counter[str] = Counter(
        tag
        for tag, _ in re.findall(
            r"sqlbabel\.variant_text_v2\('#([a-f0-9]{12})', json_extract\("
            r"""json_object\('([a-zA-Z0-9_/-]+)', '[^'\\]*'\), '\$\."\2"'\)\)""",
            sql,
        )
    )
    if not tags or tags.total() != sql.count(JSON_TEXT_CALL):
        return set()
    tags.update(
        re.findall(
            r"json_object\('[a-zA-Z0-9_/-]+', '[^'\\]*'\)\], lambda o: \(CASE WHEN "
            r"o IS NULL OR json_type\(o\) = 'NULL' THEN NULL WHEN json_type\(o\) <> 'OBJECT' "
            r"THEN CAST\(CAST\(CAST\('sqlbabel:100071#([a-f0-9]{12}): Failed to cast "
            r"variant value to OBJECT",
            sql,
        )
    )
    return {tag for tag, count in tags.items() if sql.count("#" + tag) == count}


def _array_text_sites(sql: str) -> set[str]:
    """A singleton object anywhere in the array is already sorted by key."""
    query, separator, projection = sql.removeprefix(JSON_INPUT).partition(") SELECT ")
    match: re.Match[str] | None = re.match(
        r"sqlbabel\.variant_json_text_v2\('#([a-f0-9]{12})', \(CASE WHEN "
        r'\(\(list_transform\(\["INPUT"\."V"\], lambda j: ',
        projection,
    )
    if (
        not separator
        or not match
        or sql.count("#" + match[1]) != 1
        or not projection.endswith(JSON_ORDER)
    ):
        return set()
    inputs: re.Match[str] | None = re.fullmatch(
        r'SELECT \* REPLACE \(CAST\("ORDINAL" AS DECIMAL\(\d+,0\)\) AS "ORDINAL"\) FROM \((.*)\)',
        query,
    )
    if not inputs:
        return set()
    try:
        for index, branch in enumerate(inputs[1].split(" UNION ALL SELECT ")):
            cell: re.Match[str] | None = re.fullmatch(
                (r'SELECT \d+ AS "ORDINAL", ' if not index else r"\d+, ")
                + r"(?:json\('([^'\\]*)'\)|CAST\(NULL AS JSON\))"
                + ("" if index else ' AS "V"'),
                branch,
            )
            if not cell:
                return set()
            if cell[1] and cell[1].lstrip().startswith("["):
                json.loads(cell[1], object_pairs_hook=_single_key)
    except (ValueError, InputMismatch):
        return set()
    return {match[1]}


def masked(text: str) -> str:
    """Blank everything nested in quotes, parentheses or brackets, keeping the delimiters."""
    out: list[str] = []
    depth: int = 0
    quote: str = ""
    for char in text:
        if quote:
            out.append(" ")
            if char == quote:
                quote = ""
            continue
        if char in SQL_QUOTES:
            quote = char
            out.append(" " if depth else char)
            continue
        if char in SQL_OPENERS:
            depth += 1
            out.append(char if depth == 1 else " ")
            continue
        if char in SQL_CLOSERS:
            depth -= 1
            out.append(char if not depth else " ")
            continue
        out.append(" " if depth else char)
    return "".join(out) if not depth and not quote else ""


def call(*, expr: str, name: str) -> list[str] | None:
    """The top-level arguments of `name(...)` when the call spans all of `expr`."""
    if not expr.startswith(name + "(") or closing(text=expr, start=len(name)) != len(expr) - 1:
        return None
    inner: str = expr[len(name) + 1 : -1]
    cuts: list[int] = [i for i, c in enumerate(masked(inner)) if c == SQL_COMMA]
    return [inner[a + 1 : b].strip() for a, b in zip([-1, *cuts], [*cuts, len(inner)], strict=True)]


def closing(*, text: str, start: int) -> int:
    """The index closing the parenthesis or bracket opened at `start`, or -1."""
    depth: int = 0
    quote: str = ""
    for index in range(start, len(text)):
        char: str = text[index]
        if quote:
            quote = "" if char == quote else quote
        elif char in SQL_QUOTES:
            quote = char
        elif char in SQL_OPENERS:
            depth += 1
        elif char in SQL_CLOSERS:
            depth -= 1
            if not depth:
                return index
    return -1


def branches(expr: str) -> list[str] | None:
    """The result branches of a CASE spanning all of `expr`, with NULL for a missing ELSE."""
    blanked: str = masked(expr)
    words: list[re.Match[str]] = list(re.finditer(r"\b(CASE|WHEN|THEN|ELSE|END)\b", blanked))
    if not words or words[0][0] != CASE_OPEN or words[0].start() or words[-1].end() != len(expr):
        return None
    depth: int = 0
    top: list[re.Match[str]] = []
    for word in words:
        depth += word[1] == CASE_OPEN
        if depth == 1:
            top.append(word)
        depth -= word[1] == CASE_CLOSE
        if not depth and word is not words[-1]:
            return None
    values: list[str] = [
        expr[word.end() : after.start()].strip()
        for word, after in zip(top, top[1:], strict=False)
        if word[1] in CASE_RESULTS
    ]
    return values if CASE_ELSE in (w[1] for w in top) else [*values, SQL_NULL]


def _cell_list(*, expr: str, values: frozenset[str], lists: frozenset[str]) -> bool:
    """Every value is NULL, a raise, or JSON for a list of H3 cells: never an object or a double."""
    expr = expr.strip()
    if (
        expr == SQL_NULL
        or expr in values
        or re.fullmatch(rf"{RAISED_NULL}|CAST\({RAISED_NULL} AS JSON\)", expr)
    ):
        return True
    produced: list[str] | None = call(expr=expr, name="to_json")
    if produced is not None:
        return len(produced) == 1 and _cells(expr=produced[0], lists=lists)
    chosen: list[str] | None = branches(expr)
    choice: list[str] | None = call(expr=expr, name="IF")
    if choice is not None and len(choice) == IF_ARITY:
        chosen = choice[1:]
    if chosen is not None:
        return all(_cell_list(expr=value, values=values, lists=lists) for value in chosen)
    bound: tuple[str, str, str] | None = _singleton_lambda(expr)
    if bound is None:
        return False
    item, name, body = bound
    kept: bool = _cell_list(expr=item, values=values, lists=lists)
    listed: bool = bool(re.fullmatch(r"CAST\(\w+::JSON AS (?:BIGINT|VARCHAR)\[\]\)", item))
    return _cell_list(
        expr=body,
        values=(values - {name}) | ({name} if kept else set()),
        lists=(lists - {name}) | ({name} if listed else set()),
    )


def _singleton_lambda(expr: str) -> tuple[str, str, str] | None:
    """`list_transform([item], lambda name: body)[1]` applies `body` to `item` alone."""
    if not expr.endswith("[1]"):
        return None
    args: list[str] | None = call(expr=expr.removesuffix("[1]"), name="list_transform")
    if (
        not args
        or len(args) != LAMBDA_ARITY
        or not args[0].startswith("[")
        or closing(text=args[0], start=0) != len(args[0]) - 1
    ):
        return None
    lambda_: re.Match[str] | None = re.fullmatch(r"lambda (\w+):\s*(.*)", args[1], re.DOTALL)
    if SQL_COMMA in masked(args[0][1:-1]) or not lambda_:
        return None
    return args[0][1:-1], lambda_[1], lambda_[2]


def _cells(*, expr: str, lists: frozenset[str]) -> bool:
    """A list of integer cell IDs or their lower-case hex spellings."""
    expr = expr.strip()
    if expr == SQL_NULL or expr in lists or re.fullmatch(RAISED_NULL, expr):
        return True
    for name in H3_CELL_LISTS:
        if call(expr=expr, name=name) is not None:
            return True
    spelled: list[str] | None = call(expr=expr, name="list_transform")
    if spelled and len(spelled) == LAMBDA_ARITY:
        spelling: re.Match[str] | None = re.fullmatch(
            r"lambda (\w+): lower\(hex\(\1\)\)", spelled[1]
        )
        return bool(spelling) and _cells(expr=spelled[0], lists=lists)
    chosen: list[str] | None = branches(expr)
    return chosen is not None and all(_cells(expr=value, lists=lists) for value in chosen)


def _constant_sites(sql: str) -> set[str]:
    """A raise whose condition is false for the integer, weekday or radius literal it tests."""
    proved: Counter[str] = Counter()
    for site in re.finditer(
        r"WHEN ((?:(?!\bWHEN\b|\bTHEN\b).)*?) THEN CAST\(CAST\('sqlbabel:\d+#([a-f0-9]{12}):",
        sql,
        re.DOTALL,
    ):
        first: re.Match[str] | None = re.match(r"(\d+)(>=|<=|<>|>|<|=)(\d+)(?: AND |$)", site[1])
        blanked: str = masked(site[1])
        if not first or not blanked or re.search(r"\bOR\b", blanked):
            continue
        left, right = int(first[1]), int(first[3])
        holds: bool = {
            ">=": left >= right,
            "<=": left <= right,
            "<>": left != right,
            ">": left > right,
            "<": left < right,
            "=": left == right,
        }[first[2]]
        if not holds:
            proved[site[2]] += 1
    for site in re.finditer(UNSET_FLAG_SITE, sql, re.DOTALL):
        blanked = masked(site[1])
        if blanked and not re.search(r"\bOR\b", blanked):
            proved[site[2]] += 1
    for weekday in re.finditer(WEEKDAY_SITE, sql):
        if weekday[1].lstrip(" ")[:2].lower() in WEEKDAYS:
            proved[weekday[3]] += 1
    proved.update(radius[2] for radius in re.finditer(RADIUS_SITE, sql))
    for decode in re.finditer(BASE64_LITERAL_SITE, sql):
        if re.fullmatch(decode[2], decode[1].replace("''", "'").replace("\n", "")):
            proved[decode[3]] += 1
    return {tag for tag, count in proved.items() if sql.count("#" + tag) == count}


def _integer_input(*, sql: str, column: str) -> bool:
    """A one-row input whose column holds an integer that DuckDB's JSON reads as an integer."""
    fixture: re.Match[str] | None = re.match(
        r'WITH "INPUT" AS \(SELECT CAST\(\d+ AS DECIMAL\(\d+,0\)\) AS "ORDINAL", (.*?)\) SELECT ',
        sql,
    )
    if not fixture or SQL_SELECT in fixture[1]:
        return False
    cells: list[str] = [
        value
        for value, name in re.findall(
            r'CAST\((-?[0-9]+|NULL) AS DECIMAL\([0-9]+,0\)\) AS "(\w+)"', fixture[1]
        )
        if name == column
    ]
    return len(cells) == 1 and (cells[0] == SQL_NULL or int(cells[0]) in JSON_INTEGERS)


def _membership_sites(sql: str) -> set[str]:
    """ARRAY_CONTAINS of a JSON integer or string in an H3 cell list meets no fidelity raise."""
    proved: set[str] = set()
    for site in re.finditer(
        r"struct_pack\(v := CAST\((?:to_json\((?:-?[0-9]{1,18}|'[^'\\]*')\)|json\(CAST\(CAST\("
        r"-?[0-9]{1,18} AS DECIMAL\([0-9]{1,2},0\)\) AS VARCHAR\)\)|"
        + CHECKED_MEMBER
        + r") AS JSON\), a := (?=CAST\()",
        sql,
    ):
        if site[1] and (
            sql.count("#" + site[1]) != 1 or not _integer_input(sql=sql, column=site[2])
        ):
            continue
        end: int = closing(text=sql, start=site.end() + len("CAST"))
        operand: list[str] | None = call(expr=sql[site.end() : end + 1], name="CAST")
        guard: re.Match[str] | None = re.match(MEMBERSHIP_GUARD, sql[end + 1 :])
        if (
            operand
            and len(operand) == 1
            and operand[0].endswith(" AS JSON")
            and guard
            and sql.count("#" + guard[1]) == FIDELITY_RAISES
            and _cell_list(
                expr=operand[0].removesuffix(" AS JSON"), values=frozenset(), lists=frozenset()
            )
        ):
            proved.add(guard[1])
            if site[1]:
                proved.add(site[1])
    return proved


def cell_output_site(sql: str) -> str | None:
    """The key-sort raise in the output writer needs an object, which a cell list never holds."""
    match: re.Match[str] | None = re.fullmatch(
        r"SELECT \* REPLACE \(CAST\(sqlbabel\.variant_json_text_v2\('#([a-f0-9]{12})', "
        r'"(\w+)"\) AS JSON\) AS "\2"\) FROM \(WITH "INPUT" AS \(.*?\) SELECT (.*) AS "\2" '
        r'FROM "INPUT"\) AS "_sqlbabel_output"',
        sql,
        re.DOTALL,
    )
    if (
        not match
        or sql.count("#" + match[1]) != 1
        or not _cell_list(expr=match[3], values=frozenset(), lists=frozenset())
    ):
        return None
    return match[1]


def _entry_keys(entries: str) -> list[str] | None:
    """The key text of each `(key, value)` entry."""
    pairs: list[list[str] | None] = [
        call(expr=entry, name="") for entry in call(expr=f"({entries})", name="") or []
    ]
    if not pairs or any(not pair or len(pair) != MAP_ENTRY_FIELDS for pair in pairs):
        return None
    return [pair[0] for pair in pairs if pair]


def _whole_key(text: str) -> int | None:
    key: re.Match[str] | None = re.fullmatch(LITERAL_WHOLE_KEY, text)
    return int(key[1] or key[2]) if key else None


def _distinct_keys(*, entries: str, text_only: bool = False) -> list[str] | None:
    """Distinct letter-and-digit text keys or, unless `text_only`, distinct whole literal keys."""
    texts: list[str] = _entry_keys(entries) or []
    words: list[re.Match[str] | None] = [re.fullmatch(LITERAL_KEY, text) for text in texts]
    wholes: list[int | None] = [None if text_only else _whole_key(item) for item in texts]
    keys: list[str] = (
        [word[1] for word in words if word]
        if all(words)
        else [str(whole) for whole in wholes if whole is not None]
    )
    return keys if texts and len(keys) == len(texts) == len(set(keys)) else None


def _sorted_keys_sites(sql: str) -> set[str]:
    """ARRAY_SORT of checked map keys: an array, unambiguous for text or near-literal numbers."""
    sites: Counter[str] = Counter()
    for head in re.finditer(re.escape(SORTED_KEYS_HEAD), sql):
        opened: int = head.end() - 1
        end: int = closing(text=sql, start=opened)
        built: re.Match[str] | None = re.fullmatch(CHECKED_MAP_TEXT, sql[opened + 1 : end])
        stop: int = sql.find(SORTED_KEYS_END, end)
        tail: str = sql[end : stop + len(SORTED_KEYS_END)]
        tags: list[str] = re.findall(r"#([a-f0-9]{12}):", tail)
        if not built or stop < 0 or re.sub(r"#[a-f0-9]{12}:", "#?:", tail) != SORTED_KEYS_TAIL:
            continue
        sites[tags[0]] += 1
        keys: list[str] = _entry_keys(built[1]) or []
        wholes: list[int | None] = [_whole_key(key) for key in keys]
        computed: int = wholes.count(None)
        exact: bool = all(abs(w) < EXACT_DOUBLE_LIMIT for w in wholes if w is not None)
        if keys and (built[2] == TEXT_KEYS or (computed <= 1 and exact)):
            sites[tags[1]] += 1
    return {tag for tag, count in sites.items() if sql.count("#" + tag) == count}


def _literal_map_sites(sql: str) -> set[str]:
    """A map built only from distinct literal text keys never reaches its duplicate-key raise."""
    return {
        site[2]
        for site in re.finditer(LITERAL_MAP, sql)
        if _distinct_keys(entries=site[1]) and sql.count("#" + site[2]) == 1
    }


def _literal_keys(*, expr: str, text_only: bool = False) -> tuple[list[str], str] | None:
    """The keys and duplicate-key site of a map built from distinct literal keys."""
    site: re.Match[str] | None = re.match(r"list_transform\(\[" + LITERAL_MAP, expr)
    if not site or closing(text=expr, start=len(LIST_TRANSFORM)) != len(expr) - len(FIRST_ITEM) - 1:
        return None
    keys: list[str] | None = _distinct_keys(entries=site[1], text_only=text_only)
    return (keys, site[2]) if keys else None


def _present_value(*, sql: str, value: str) -> bool:
    """A literal whole number, or a column whose single input row holds one."""
    if re.fullmatch(r"CAST\(CAST\(-?\d+ AS DECIMAL\(\d+,0\)\) AS DECIMAL\(38,0\)\)", value):
        return True
    column: re.Match[str] | None = re.fullmatch(
        r'CAST\("INPUT"\."(\w+)" AS DECIMAL\(38,0\)\)', value
    )
    head: re.Match[str] | None = re.search(r'WITH "INPUT" AS \(SELECT (.*?)\) SELECT ', sql)
    if not column or not head or UNION_ROWS in head[1]:
        return False
    return bool(re.search(rf'CAST\(-?\d+ AS DECIMAL\(\d+,0\)\) AS "{column[1]}"(?:,|$)', head[1]))


def _insert_sites(sql: str) -> set[str]:
    """MAP_INSERT into a literal map: a held value is not NULL; a new or set key cannot repeat."""
    proved: Counter[str] = Counter()
    for site in re.finditer(MAP_INSERT_SITE, sql):
        start: int = site.start() + len("list_transform([")
        end: int = closing(text=sql, start=start)
        args: list[str] | None = call(expr=sql[start : end + 1], name="")
        if not args or len(args) != MAP_INSERT_ARGS or not sql.startswith(INSERT_BODY, end + 1):
            continue
        null_site, flag, duplicate_site = site[1], site[2], site[3]
        if _present_value(sql=sql, value=args[2]):
            proved[null_site] += 1
        built: tuple[list[str], str] | None = _literal_keys(expr=args[0], text_only=True)
        key: re.Match[str] | None = re.fullmatch(LITERAL_KEY, args[1])
        unseen: bool = bool(built and key and key[1] not in built[0])
        if built and built[1] == duplicate_site and (flag == SET_FLAG or unseen):
            proved[duplicate_site] += 2
    return {tag for tag, count in proved.items() if sql.count("#" + tag) == count}


def closed_sites(*, row: Row, program: Row, observed: str) -> set[str]:
    """Sites no input can reach, plus those closed for the formula the registered writer checks."""
    sql: str = row["conversion"].get("sql", "")
    return (
        _constant_sites(sql)
        | _membership_sites(sql)
        | _literal_map_sites(sql)
        | _insert_sites(sql)
        | _sorted_keys_sites(sql)
        | _closed_input_sites(row=row, program=program, observed=observed)
    )


def _closed_input_sites(*, row: Row, program: Row, observed: str) -> set[str]:
    """The registered writer checks the full formula. Recheck its closed input domain."""
    source: Row = row["conversion"]
    if (
        observed in (ROWS, MATCHING_ERROR)
        and not source.get("setup")
        and not program.get("registered_setup")
        and source.get("sql", "").startswith(JSON_INPUT)
        and (GEOMETRY_GUARD in source["sql"] or re.search(r"sqlbabel:10028[12]#", source["sql"]))
        and program["sql"].startswith("WITH `INPUT` AS (SELECT ")
    ):
        if observed == MATCHING_ERROR:
            return _shape_sites(source["sql"])
        return _shape_sites(source["sql"]) | _point_sites(source["sql"])
    if (
        observed == ROWS
        and not source.get("setup")
        and not program.get("registered_setup")
        and source.get("sql", "").startswith(JSON_INPUT)
        and re.search(r"sqlbabel:10025[45]#", source["sql"])
        and program["sql"].startswith("WITH `INPUT` AS (SELECT ")
    ):
        constructed: set[str] = _constructor_sites(source["sql"])
        if constructed:
            return constructed
    if (
        observed == ROWS
        and source.get("sql", "").startswith(JSON_INPUT)
        and source.get("setup") == program.get("registered_setup", [])
        and (source["setup"] or not re.search(r"sqlbabel\.json_checked_v7\(", source["sql"]))
        and re.search(
            r"CASE `\w+` WHEN |`\w+` RLIKE |CASE WHEN `\w+` IS NOT NULL THEN TRUE END",
            program["sql"],
        )
        and row.get("expected", {}).get("columns")
        and all(c["type_name"] == BOOLEAN for c in row["expected"]["columns"])
    ):
        sites: set[str] = _literal_kind_sites(source["sql"]) or _typed_literal_sites(source["sql"])
        if sites:
            return sites
    if (
        observed == ROWS
        and not source.get("setup")
        and not program.get("registered_setup")
        and FOLD_GUARD in source.get("sql", "")
        and FOLD_COMPARISON in program["sql"]
    ):
        return _fold_sites(source["sql"])
    if (
        observed == ROWS
        and not source.get("setup")
        and not program.get("registered_setup")
        and VARIANCE_GUARD in source.get("sql", "")
        and VARIANCE_SQUARES in program["sql"]
    ):
        return _text_variance_sites(source["sql"])
    if observed == ROWS and not source.get("setup") and not program.get("registered_setup"):
        parsed: set[str] = _text_parse_sites(
            sql=source.get("sql", ""), target=program.get("sql", "")
        )
        if parsed:
            return parsed
    if (
        observed == ROWS
        and MAP_CHECK in source.get("sql", "")
        and source["setup"] == program.get("registered_setup", [])
        and (source["setup"] or all(c["type_name"] == BOOLEAN for c in row["expected"]["columns"]))
    ):
        return _map_sites(source["sql"])
    if (
        observed != ROWS
        or not program.get("registered_setup")
        or program["registered_setup"] != source["setup"]
    ):
        return set()
    sql: str = source["sql"]
    target: str = program["sql"]
    if JSON_TEXT_CALL in sql and JSON_OBJECT_CALL in sql:
        return _singleton_sites(sql)
    if ARRAY_TEXT_OUTPUT in target:
        return _array_text_sites(sql)
    if DECIMAL_QUOTIENT in sql:
        return _quotient_sites(sql)
    vector: bool = VECTOR_CHECK in sql and VECTOR_LENGTH in sql
    normalize: bool = NORM_CHECK in sql
    zipped: bool = ZIP_CALL in target and ZIP_INPUT in sql
    sorted_array: bool = SORTED_OUTPUT in target and (
        UNIQUE_VALUES in target or UNION_VALUES in target
    )
    union: bool = UNION_CHECK in sql and UNION_VALUES in target
    appended: bool = APPEND_CALL in target and SLICE_CALL in sql
    sliced: bool = (SLICE_CALL in sql and SLICE_FILTER in target) or (
        REMOVE_AT_CALL in sql and REMOVE_AT_FILTER in target
    )
    wrapped: bool = _wrapped(source)
    if not (wrapped or vector or zipped or sorted_array or union or appended or sliced):
        return _json_projection_sites(sql)
    if not _inputs(
        sql=sql,
        vector=vector,
        zipped=zipped,
        appended=appended,
        wrapped=wrapped,
    ):
        return set()
    tags: Counter[str] = Counter(
        re.findall(
            r"sqlbabel\.json_checked_v7\('#([a-f0-9]{12})', CAST\("
            r'(?:"INPUT"\."[ABCJ]"|CAST\("INPUT"\."X" AS VARCHAR\)) AS VARCHAR\), '
            r"false, CAST\(\[\] AS VARCHAR\[\]\), \['\$'\]\)",
            sql,
        )
    )
    if vector and normalize and VECTOR_NORM in target:
        tags.update(
            re.findall(
                r"sqlbabel\.variant_float_v[12]\('#([a-f0-9]{12})', json_extract\(list_transform\(",
                sql,
            )
        )
    if appended:
        tags.update(
            re.findall(
                r"CAST\('sqlbabel:100098#([a-f0-9]{12}): (?:Left|Right) argument of "
                r"ARRAY_CAT is not an array' AS INTEGER\)",
                sql,
            )
        )
    if appended or wrapped:
        tags.update(
            re.findall(
                r"CAST\('json_fidelity#([a-f0-9]{12}): an array element Snowflake keeps "
                r"as undefined' AS INTEGER\)",
                sql,
            )
        )
        tags.update(
            re.findall(
                r"sqlbabel\.json_checked_v7\('#([a-f0-9]{12})', CAST\(list_transform\("
                r'\["INPUT"\."\w+"\], lambda d: \(CASE WHEN d = trunc\(d\) THEN ',
                sql,
            )
        )
    if sorted_array or zipped or sliced or appended:
        tags.update(
            re.findall(
                r"CAST\('sqlbabel:100098#([a-f0-9]{12}): argument is not an array' AS INTEGER\)",
                sql,
            )
        )
    if sorted_array:
        tags.update(
            re.findall(
                r"CAST\('array_sort_order#([a-f0-9]{12}): ARRAY_SORT of objects, arrays or "
                r"numbers whose order no recording shows' AS INTEGER\)",
                sql,
            )
        )
    if zipped or appended or wrapped:
        for column in row["expected"]["columns"]:
            if column["type_name"] == ARRAY:
                name: str = re.escape(column["name"])
                tags.update(
                    re.findall(
                        r"CAST\(sqlbabel\.variant_json_text_v2\('#([a-f0-9]{12})', "
                        rf'"{name}"\) AS JSON\) AS "{name}"',
                        sql,
                    )
                )
    return {tag for tag, count in tags.items() if sql.count("#" + tag) == count}


def effect_receipts() -> dict[str, Row]:
    data: bytes = Path("coverage/translation-duckdb/databricks/route-effects.json").read_bytes()
    if digest(data) != ROUTE_EFFECTS:
        raise InputMismatch("changed Databricks effect observations")
    return json.loads(data)


def effect_key(*, row: Row, program: Row) -> str:
    return fingerprint(
        {
            "source": row["hash"],
            "source_setup": row["source_setup"],
            "source_profile": row["profile"],
            "source_sql": row["source_sql"],
            "source_policy": row["policy_sha256"],
            "effect": row["effect"],
            "reader": row["conversion"],
            "profile": program["profile"],
            "writer": {k: program[k] for k in ("setup", "statements", "probes")},
            "order": row["order"],
            "parameters": row["parameters"],
            "pin": row["pin"],
        }
    )


def _snapshot(
    *,
    cursor: duckdb.DuckDBPyConnection,
    data: bytes,
    source: Row,
    target: Row,
    catalogue: str | None,
) -> bool:
    original: pyarrow.Table = _table(data=data, metadata=source)
    if len(source["columns"]) != len(target["columns"]) or len(cursor.description) != len(
        source["columns"]
    ):
        return False
    fields: tuple[str, ...] | None = CATALOGUE_FIELDS.get(catalogue) if catalogue else None
    if catalogue not in (None, STAGE_ROWS) and (
        not fields or tuple(original.column_names) != fields
    ):
        return False
    for position, (first, middle, last) in enumerate(
        zip(source["columns"], cursor.description, target["columns"], strict=True)
    ):
        if fields:
            if not (
                first["name"] == last["name"] == fields[position]
                and middle[0] == fields[position].lower()
                and (first["type_name"], str(middle[1]), last["type_text"]) == CATALOGUE_TYPES
            ):
                return False
            continue
        physical: str = f"DECIMAL({first['precision']},{first['scale']})"
        if not (
            first["name"] == last["name"]
            and middle[0] == (first["name"].lower() if catalogue == STAGE_ROWS else first["name"])
            and first["type_name"] == FIXED
            and physical == str(middle[1]) == last["type_text"]
            and first["precision"] == last["type_precision"]
            and first["scale"] == last["type_scale"]
        ):
            return False
    actual: list[tuple] = []
    for record in target["rows"]:
        actual.append(
            tuple(record) if fields else tuple(None if v is None else Decimal(v) for v in record)
        )
    expected: list[tuple] = _values(original)
    return (
        len(actual) == target["row_count"]
        and same_rows(order=BAG, left=expected, right=cursor.fetchall())
        and same_rows(order=BAG, left=expected, right=actual)
    )


def replay_effect(*, row: Row, program: Row, receipt: Row, results: Path) -> str:
    reader: Row = row["conversion"]
    if (
        row["expected"]["outcome"] != EFFECT
        or row["order"] != BAG
        or row["baseline_statement"]["outcome"] != MATCH
        or (row["expected"]["duckdb_version"], duckdb.__version__) != REPLAY_ENGINES
        or any(row[k] for k in ("clock", "bindings", "overrides", "expected_divergence"))
        or reader.get("raises")
        or reader.get("python")
        or reader["provenance"]["divergences"]
        or program["provenance"]["divergences"]
    ):
        return "context_review"
    prefix: Path = results / row["hash"]
    source: Row = json.loads(prefix.with_suffix(".effect.json").read_bytes())
    if source["case_hash"] != row["hash"] or receipt["case_hash"] != row["hash"]:
        raise InputMismatch("wrong effect reference")
    nonempty: bool = False
    with duckdb.connect(config={"enable_external_access": False}) as connection:
        connection.execute(REPLAY_SESSION)
        for sql in reader["setup"]:
            connection.execute(sql)
        for phase in ("before", "after"):
            for position, (probe, state, target, spec) in enumerate(
                zip(
                    reader["probes"],
                    source["probes"],
                    receipt[phase],
                    row["effect"]["state"],
                    strict=True,
                )
            ):
                if not _snapshot(
                    cursor=connection.execute(probe),
                    data=prefix.with_suffix(f".p{position}.{phase}.arrow").read_bytes(),
                    source=state[phase],
                    target=target,
                    catalogue=spec.get("catalogue"),
                ):
                    return "state_mismatch"
                nonempty |= state[phase]["row_count"] > 0
            if phase == BEFORE:
                for sql, expected, actual, emitted in zip(
                    reader["statements"],
                    source["outcomes"],
                    receipt["statements"],
                    program["statements"],
                    strict=True,
                ):
                    if (
                        expected["outcome"] != EFFECT_DONE
                        or actual["state"] != STATE_SUCCEEDED
                        or actual["command"] != emitted.split()[0]
                    ):
                        return "statement_mismatch"
                    changed: list[tuple] = connection.execute(sql).fetchall()
                    if AFFECTED_ROWS in expected and (
                        changed != [(expected[AFFECTED_ROWS],)]
                        or actual.get(AFFECTED_ROWS) != expected[AFFECTED_ROWS]
                    ):
                        return "count_mismatch"
    return ROWS if nonempty else EMPTY
