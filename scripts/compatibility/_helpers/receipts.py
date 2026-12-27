"""Read immutable route observations. An execution is never a comparison verdict."""

import base64
import gzip
import hashlib
import json
import re
from collections import defaultdict
from collections.abc import Iterator
from datetime import date
from pathlib import Path

import duckdb
import pyarrow.ipc

from scripts.compatibility.constants import (
    CHANGES,
    CLICKHOUSE,
    CLICKHOUSE_DATE,
    CLICKHOUSE_FLOAT,
    DATABRICKS,
    DATE_TYPE,
    ERROR,
    EXACT_TYPES,
    FIXED,
    GROUPED_PATH,
    NAN_TEXT,
    ROUTE_MANIFEST,
    ROUTE_PROFILES,
    ROWS,
    SIGNED_NAN,
    SQL,
    SUPPLEMENT,
)
from scripts.compatibility.exceptions import InputMismatch
from scripts.compatibility.types import Row
from scripts.route_shards._helpers.shards import shards
from scripts.route_shards.constants import CONTROL_SHARDS, OBSERVATION_SHARDS, PROVENANCE
from scripts.route_shards.exceptions import ShardMismatch


def digest(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def fingerprint(data: Row) -> str:
    return digest(json.dumps(data, sort_keys=True, separators=(",", ":"), allow_nan=False).encode())


def source_context(row: Row) -> str:
    """Bind a receipt to this source case and recording, independently of unrelated pin changes."""
    fields: tuple[str, ...] = (
        "source",
        "ref",
        "hash",
        "source_setup",
        "source_sql",
        "profile",
        "policy_sha256",
        "parameters",
        "pinned",
        "order",
        "bindings",
        "clock",
        "inputs",
        "overrides",
        "effect",
        "expected",
    )
    return fingerprint({key: row[key] for key in fields})


def frozen_files(root: Path) -> Row:
    manifest: bytes = (root / "manifest.json").read_bytes()
    if digest(manifest) != ROUTE_MANIFEST:
        raise InputMismatch("expected the version 1 route receipt manifest")
    return json.loads(manifest)["files"]


def frozen_target(*, root: Path, target: str) -> bool:
    """Whether the version 1 receipts froze a measurement of `target`; a later route has none."""
    return any(name.startswith(target + "/") for name in frozen_files(root))


def payload(*, root: Path, name: str) -> bytes:
    files: Row = frozen_files(root)
    if name not in files:
        name += ".gz"
    expected: Row = files[name]
    data: bytes = (root / name).read_bytes()
    if name.endswith(".gz"):
        data: bytes = gzip.decompress(data)
    if expected != {"bytes": len(data), "sha256": digest(data)}:
        raise InputMismatch(f"stale payload: {name}")
    return data


def observations(*, root: Path, target: str) -> Iterator[Row]:
    for name in sorted(frozen_files(root)):
        if name.startswith(target + "/") and name.endswith(("/results.jsonl", "/results.jsonl.gz")):
            for line in payload(root=root, name=name).splitlines():
                record: Row = json.loads(line)
                validate_receipt(record=record, target=target)
                yield {"file": name, **record}


def validate_receipt(*, record: Row, target: str) -> None:
    metadata: Row = json.loads(record["metadata"])
    if (
        metadata["case_hash"] != record["key"]
        or metadata["source_dialect"] != target
        or digest(record["metadata"].encode()) != record["metadata_sha256"]
    ):
        raise InputMismatch(f"invalid metadata: {record['key']}")
    arrow: str | None = record.get("arrow")
    if (arrow is not None) != (metadata["outcome"] == ROWS) or metadata["arrow_sha256"] != (
        digest(base64.b64decode(arrow, validate=True)) if arrow is not None else None
    ):
        raise InputMismatch(f"invalid Arrow payload: {record['key']}")


def direct_key(*, target: str, source_hash: str, program: Row) -> tuple[str, str]:
    sql: str = ";\n".join([*program["setup"], program["sql"]])
    reference: str = f"snowflake/{source_hash}#{digest(sql.encode())}"
    return reference, digest(f"sqlbabel-reverse/{target}/1\n{reference}\n{sql}".encode())


def supplements(*, root: Path, target: str) -> dict[tuple[str, str, str], list[Row]]:
    """Keep direct observations, failed executions and pre-execution holds distinguishable."""
    index: dict[tuple[str, str, str], list[Row]] = {}
    for name in sorted(frozen_files(root)):
        if not name.startswith(target + "/") or not name.endswith(
            ("/observations.jsonl", "/failure.jsonl", "/held.jsonl")
        ):
            continue
        plan: Row = {}
        if GROUPED_PATH in name:
            plan = json.loads(
                payload(root=root, name=name.replace("observations.jsonl", "plan.json"))
            )
        for number, line in enumerate(payload(root=root, name=name).splitlines(), 1):
            item: Row = json.loads(line)
            if name.endswith("/held.jsonl"):
                key, links, state = item["sha256"], [(item["mode"], item["ref"])], "held"
            else:
                key: str = item["sql_sha256"] if plan else item["digest"]
                links: list[tuple[str, str]] = plan[key]["links"] if plan else item["links"]
                state: str = "failed" if ERROR in item else "observed"
            for mode, ref in links:
                index.setdefault((mode, ref, key), []).append(
                    {"file": name, "line": number, "sha256": digest(line), "state": state}
                )
    return index


def backfill(*, root: Path, target: str) -> dict[tuple[str, str, str], Row]:
    sources: dict[tuple[str, str], str] = {}
    for line in payload(root=root, name="reader/snowflake.jsonl").splitlines():
        item: Row = json.loads(line)
        sources[item["mode"], item["ref"]] = item["hash"]
    reused: Row = {}
    if target == DATABRICKS:
        reused = json.loads(
            payload(root=root, name="databricks/supplements/distribution/plan.json")
        )
    records: dict[tuple[str, str, str], Row] = {}
    for name in frozen_files(root):
        if not name.startswith(target + "/") or not name.endswith("/observations.jsonl"):
            continue
        plan: Row = {}
        if GROUPED_PATH in name:
            plan = json.loads(
                payload(root=root, name=name.replace("observations.jsonl", "plan.json"))
            )
        for line in payload(root=root, name=name).splitlines():
            raw: Row = json.loads(line)
            if ERROR in raw:
                continue
            key: str = raw["sql_sha256"] if plan else raw["digest"]
            program: Row = plan[key] if plan else raw
            if SQL in program and digest(program[SQL].encode()) != key:
                raise InputMismatch(f"stale supplemental SQL: {key}")
            columns: list[Row] = [
                {
                    "name": c["name"],
                    "type_name": c["type_text"] if target == DATABRICKS else c["type"],
                    "precision": c.get("type_precision"),
                    "scale": c.get("type_scale"),
                }
                for c in raw["columns"]
            ]
            links: list[list[str]] = list(program["links"])
            if key in reused and reused[key]["reuse"]:
                links.extend(reused[key]["links"])
            for mode, ref in links:
                identity: tuple[str, str, str] = mode, ref, key
                if identity in records:
                    raise InputMismatch(f"ambiguous observation: {identity}")
                records[identity] = {
                    SUPPLEMENT: raw,
                    "metadata": json.dumps({"columns": columns, "outcome": ROWS}),
                    "file": name,
                    "sha256": digest(line),
                    "hash": sources[mode, ref],
                }
    return records


def _shards(directory: str) -> tuple[bytes, ...]:
    try:
        return tuple(shards(root=Path.cwd(), directory=directory).values())
    except ShardMismatch as error:
        raise InputMismatch(str(error)) from error


def _agree(
    *, seen: dict[tuple[str, ...], str], key: tuple[str, ...], result: str
) -> dict[tuple[str, ...], str]:
    """Refuse a second record of `key` with another result, in the same shard or another."""
    if seen.setdefault(key, result) != result:
        raise InputMismatch(
            f"two route records disagree on {'/'.join(key)}; retire the older shard"
        )
    return seen


def _unique(pairs: list[tuple[str, object]]) -> Row:
    """A JSON object, refusing a name it holds twice: plain loading keeps only the last."""
    names: Row = {}
    for name, value in pairs:
        if name in names:
            raise InputMismatch(f"a route control shard names {name} twice")
        names[name] = value
    return names


def route_controls(target: str) -> dict[tuple[str, str, str], list[Row]]:
    """Each route control and observation for `target`, from shards read in name order."""
    pairs: dict[tuple[str, str, str], list[Row]] = defaultdict(list)
    seen: dict[tuple[str, ...], str] = {}
    profile: str = ROUTE_PROFILES[target]
    for data in _shards(OBSERVATION_SHARDS):
        for record in map(json.loads, data.splitlines()):
            if record["target"] == target:
                key: tuple[str, str, str] = profile, record["reader"], record["writer"]
                result: str = json.dumps(
                    {name: value for name, value in record.items() if name not in PROVENANCE},
                    sort_keys=True,
                )
                seen = _agree(seen=seen, key=key, result=result)
                pairs[key].append({"ordinary": record})
    if target != DATABRICKS:
        return pairs
    observations: Row = {}
    controls: list[tuple[str, Row]] = []
    control_seen: dict[tuple[str, ...], str] = {}
    for data in _shards(CONTROL_SHARDS):
        fixture: Row = json.loads(data, object_pairs_hook=_unique)
        if fixture["engine"] != duckdb.__version__:
            continue
        for name, value in fixture["observations"].items():
            if observations.setdefault(name, value) != value:
                raise InputMismatch(f"two Databricks control shards record {name} differently")
        for item in fixture["controls"]:
            held: tuple[str, ...] = (
                fixture["profile"],
                item["reader"],
                item["writer"],
                item.get("databricks") or "",
            )
            control_seen = _agree(
                seen=control_seen, key=held, result=json.dumps(item, sort_keys=True)
            )
            controls.append((fixture["profile"], item))
    for control_profile, item in controls:
        pair: tuple[str, str, str] = control_profile, item["reader"], item["writer"]
        pairs[pair].append(
            {
                **item,
                "result": observations.get(item.get("databricks")),
                "ordinary": observations.get(item["writer"]),
            }
        )
    return pairs


def _substitute(*, sql: str, edit: list) -> str:
    """Apply offsets right to left. A slice isolates one projection with its own raise ID."""
    positions, width, value = edit
    for start in reversed(positions):
        replacement: str = (
            value if isinstance(value, str) else sql[start + value[0] : start + value[0] + value[1]]
        )
        sql = sql[:start] + replacement + sql[start + width :]
    return sql


def clickhouse_column(column: Row) -> Row:
    """A ClickHouse result column as the route compares it: non-null, a decimal as DECIMAL(p,s)."""
    name: str = column["type_text"]
    if name.startswith("Nullable(") and name.endswith(")"):
        name = name[len("Nullable(") : -1]
    decimal: re.Match[str] | None = re.fullmatch(r"Decimal\((\d+), (\d+)\)", name)
    if decimal:
        precision, scale = int(decimal[1]), int(decimal[2])
        return {
            "name": column["name"],
            "type_name": f"DECIMAL({precision},{scale})",
            "precision": precision,
            "scale": scale,
        }
    return {"name": column["name"], "type_name": name, "precision": None, "scale": None}


def _unsigned_nan(*, value: object, column: Row) -> object:
    """ClickHouse prints a NaN's sign bit as `-nan`; route rows compare a FLOAT as text, `nan`."""
    if value == SIGNED_NAN and clickhouse_column(column)["type_name"] == CLICKHOUSE_FLOAT:
        return NAN_TEXT
    return value


def clickhouse_rows(result: Row) -> list[list]:
    output: list[list] = []
    for row in result["rows"]:
        output.append(
            [_unsigned_nan(value=v, column=c) for v, c in zip(row, result["columns"], strict=True)]
        )
    return output


def control_receipt(*, result: Row, source: str) -> Row:
    if ERROR in result:
        failed: Row = {"columns": [], "outcome": ERROR, "error": result[ERROR]}
        return {
            SUPPLEMENT: result,
            "metadata": json.dumps({**failed, "source_dialect": result["target"]}),
            "sha256": fingerprint(result),
            "hash": source,
        }
    columns: list[Row] = [
        clickhouse_column(c)
        if result.get("target") == CLICKHOUSE
        else {
            "name": c["name"],
            "type_name": c["type_text"],
            "precision": c.get("type_precision"),
            "scale": c.get("type_scale"),
        }
        for c in result["columns"]
    ]
    raw: Row = result
    if result.get("target") == CLICKHOUSE:
        result = {**result, "rows": clickhouse_rows(result)}
    return {
        SUPPLEMENT: result,
        "metadata": json.dumps({"columns": columns, "outcome": ROWS}),
        "sha256": fingerprint(raw),
        "hash": source,
    }


def replay_controls(
    *, connection: duckdb.DuckDBPyConnection, row: Row, program: Row, controls: list[Row]
) -> Row:
    proof: Row = {}
    for item in controls:
        if CHANGES not in item:
            continue
        reader: str = row["conversion"]["sql"]
        writer: str = program["sql"]
        for left, right in item["changes"]:
            reader = _substitute(sql=reader, edit=left)
            writer = _substitute(sql=writer, edit=right)
        if (
            digest(reader.encode()) != item["duckdb"]
            or digest(writer.encode()) != item["databricks"]
        ):
            raise InputMismatch("changed route control")
        result: Row = item["result"]
        if ERROR not in result:
            proof["clock"] = {"sql": reader, "result": result, "key": item["databricks"]}
            continue
        try:
            with connection.cursor() as isolated:
                for statement in row["conversion"]["setup"]:
                    isolated.execute(statement)
                isolated.execute(reader).fetchall()
        except duckdb.ConversionException as exc:
            message: str = (
                result["error"]
                .removeprefix("[USER_RAISED_EXCEPTION] ")
                .removesuffix(" SQLSTATE: P0001")
            )
            if (
                result["error"] == f"[USER_RAISED_EXCEPTION] {message} SQLSTATE: P0001"
                and f"'{message}'" in str(exc).splitlines()[0]
            ):
                proof[message] = item["databricks"]
                continue
        raise InputMismatch(f"guard result changed: {row['ref']}")
    return proof


def checked_table(*, data: bytes, metadata: Row) -> pyarrow.Table:
    if digest(data) != metadata["arrow_sha256"]:
        raise InputMismatch("stale result data")
    table: pyarrow.Table = pyarrow.ipc.open_file(data).read_all()
    if table.num_rows != metadata["row_count"] or table.num_columns != len(metadata["columns"]):
        raise InputMismatch("receipt dimensions disagree")
    return table


def table_rows(table: pyarrow.Table) -> list[tuple]:
    return list(zip(*(column.to_pylist() for column in table.columns), strict=True))


def physical_rows(table: pyarrow.Table) -> list[tuple]:
    """Keep epoch days and nanoseconds outside Python datetime's range and precision limits."""
    column: pyarrow.ChunkedArray = table.column(0)
    if column.type == pyarrow.date32():
        return list(zip(column.cast(pyarrow.int32()).to_pylist(), strict=True))
    return list(
        zip(column.cast(pyarrow.time64("ns")).cast(pyarrow.int64()).to_pylist(), strict=True)
    )


def _clock_ns(value: str | None) -> int | None:
    if value is None:
        return None
    match: re.Match[str] | None = re.fullmatch(
        r"([01][0-9]|2[0-3]):([0-5][0-9]):([0-5][0-9])(?:\.([0-9]{1,9}))?", value
    )
    if match is None:
        raise InputMismatch("invalid clock observation")
    seconds: int = int(match[1]) * 3600 + int(match[2]) * 60 + int(match[3])
    return seconds * 1_000_000_000 + int((match[4] or "").ljust(9, "0"))


def _epoch_day(value: str | None) -> int | None:
    """Each 400-year Gregorian cycle has the same leap days, even across year zero."""
    if value is None:
        return None
    match: re.Match[str] | None = re.fullmatch(r"([+-]?[0-9]{4,7})-([0-9]{2})-([0-9]{2})", value)
    if match is None:
        raise InputMismatch("invalid date observation")
    cycles, year = divmod(int(match[1]) - 2000, 400)
    equivalent: date = date(2000 + year, int(match[2]), int(match[3]))
    return cycles * 146097 + (equivalent - date(1970, 1, 1)).days


def observed_rows(*, receipt: Row, target: Row, physical: bool) -> list[tuple]:
    if SUPPLEMENT not in receipt:
        return table_rows(
            checked_table(data=base64.b64decode(receipt["arrow"], validate=True), metadata=target)
        )
    rows: list[tuple] = receipt[SUPPLEMENT]["rows"]
    if not physical:
        return rows
    if target["columns"][0]["type_name"] in (DATE_TYPE, CLICKHOUSE_DATE):
        return [(_epoch_day(value),) for (value,) in rows]
    return [(_clock_ns(value),) for (value,) in rows]


def supported(*, source: Row, target: Row, intermediate: tuple) -> bool:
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
