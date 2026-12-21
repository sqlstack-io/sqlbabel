"""Bind one writer invocation to an exact reader emission, independently per mode."""

import json
import subprocess
from collections.abc import Iterator
from itertools import product
from pathlib import Path

from scripts.compatibility._helpers.receipts import digest, direct_key, fingerprint
from scripts.compatibility.constants import (
    ALLOWED,
    DIRECT_ONLY,
    OBSERVED,
    REFERENCE,
    REFUSAL,
    SNOWFLAKE,
    UNPROVED,
)
from scripts.compatibility.exceptions import InputMismatch
from scripts.compatibility.types import Row
from sqlbabel import ConvertOptions, convert


def reader_rows(*, contracts: Path, links: Path) -> Iterator[Row]:
    data: bytes = links.read_bytes()
    scope: str = digest(data)
    index: Row = json.loads(data)
    expected: set[tuple[str, str]] = set(product(("default", "allowed"), index["forms"]))
    hashes: dict[str, str] = {item["reference"]: item["hash"] for item in index["statements"]}
    revisions: set[str] = set()
    with contracts.open() as stream:
        for line in stream:
            row: Row = json.loads(line)
            key: tuple[str, str] = row["mode"], row["ref"]
            revisions.add(row["revision"])
            if (
                key not in expected
                or row["source"] != SNOWFLAKE
                or row["version"] != 1
                or row["links_sha256"] != scope
                or row["hash"] != hashes[row["ref"]]
                or row["expected"]["case_hash"] != row["hash"]
                or row["forms"] != index["forms"][row["ref"]]
                or row["policy_sha256"] != index["policy_sha256"]
                or len(revisions) != 1
            ):
                raise InputMismatch(f"duplicate or stale reader link: {key}")
            expected.remove(key)
            yield row
    if expected:
        raise InputMismatch(f"missing reader link: {min(expected)}")


def contract_key(row: Row) -> str:
    fields: tuple[str, ...] = (
        "conversion",
        "inputs",
        "bindings",
        "order",
        "clock",
        "effect",
        "values",
        "family",
        "profile",
        "parameters",
        "pinned",
        "fixture_schema",
        "policy_sha256",
        "expected_divergence",
    )
    observation: Row = {k: row["expected"].get(k) for k in ("columns", "outcome", "duckdb_version")}
    return fingerprint({**{k: row[k] for k in fields}, "observation": observation})


def writer_link(*, row: Row, writer: Row, receipts: dict[str, str]) -> Row:
    source: Row = row["conversion"]
    link: Row = {
        "version": 1,
        "writer": writer,
        "reader_sha256": fingerprint(row),
        "ref": row["ref"],
        "mode": row["mode"],
        "hash": row["hash"],
    }
    if REFUSAL in source:
        return {**link, "state": "reader_refused"}
    link["contract"] = contract_key(row)
    link["shape"] = {
        "rules": sorted(source.get("provenance", {}).get("shapes", {})),
        "inputs": [item["type"] for item in row["inputs"]],
        "order": row["order"],
        "effect": bool(row["effect"]),
        "guards": sorted(source.get("raises", {})),
    }
    if row["effect"] or source["setup"] or source.get("python"):
        return {**link, "state": "requires_script"}
    target: str = writer["target"]
    options: ConvertOptions = ConvertOptions(
        dialect="duckdb",
        target=target,
        no_config=True,
        allow={"all": True} if row["mode"] == ALLOWED else {},
    )
    program: Row = dict(convert(sql=source["sql"], options=options).report)
    link["program"] = program
    link["invocation"] = fingerprint(link)
    if not program["converted"]:
        return {**link, "state": "writer_refused"}
    reference, key = direct_key(target=target, source_hash=row["hash"], program=program)
    if key in receipts:
        return {
            **link,
            "state": "direct_only",
            "reference": reference,
            "key": key,
            "metadata_sha256": receipts[key],
        }
    return {**link, "state": "unproved", "reference": reference, "key": key}


def attach_supplements(*, link: Row, extra: dict[tuple[str, str, str], list[Row]]) -> Row:
    if REFERENCE not in link:
        return link
    key: str = link["reference"].split("#")[1]
    matches: list[Row] = extra.get((link["mode"], link["ref"], key), [])
    if not matches:
        return link
    state: str = link["state"]
    if state == UNPROVED:
        states: set[str] = {item["state"] for item in matches}
        state = DIRECT_ONLY if states == {OBSERVED} else "held_or_failed"
    return {**link, "state": state, "supplements": matches}


def setup_programs(contracts: Path) -> dict[tuple[str, str], Row]:
    binary: Path = Path("target/gate/examples/route_setup")
    with contracts.open("rb") as stream:
        data: bytes = subprocess.check_output([binary], stdin=stream)
    identity: str = digest(binary.read_bytes())
    return {
        (r["mode"], r["ref"]): {**r, "binary_sha256": identity}
        for r in map(json.loads, data.splitlines())
    }


def setup_link(*, link: Row, program: Row) -> Row:
    bound: Row = {**link, "program": program}
    return {**bound, "invocation": fingerprint(bound), "state": DIRECT_ONLY}
