"""Read immutable route observations. An execution is never a comparison verdict."""

import base64
import gzip
import hashlib
import json
from collections.abc import Iterator
from pathlib import Path

from scripts.compatibility.constants import (
    DATABRICKS,
    ERROR,
    GROUPED_PATH,
    ROUTE_MANIFEST,
    ROWS,
    SQL,
    SUPPLEMENT,
)
from scripts.compatibility.exceptions import InputMismatch
from scripts.compatibility.types import Row


def digest(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def fingerprint(data: Row) -> str:
    return digest(json.dumps(data, sort_keys=True, separators=(",", ":"), allow_nan=False).encode())


def frozen_files(root: Path) -> Row:
    manifest: bytes = (root / "manifest.json").read_bytes()
    if digest(manifest) != ROUTE_MANIFEST:
        raise InputMismatch("expected the version 1 route receipt manifest")
    return json.loads(manifest)["files"]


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
