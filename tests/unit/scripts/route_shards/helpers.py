"""Throwaway trees of route shards and retirements, and the base they are checked against."""

from __future__ import annotations

import hashlib
import json
import subprocess
from pathlib import Path

import duckdb

from scripts.route_shards.constants import CONTROL_SHARDS, OBSERVATION_SHARDS, RETIRED_SHARDS_FILE

OBSERVATION: dict[str, object] = {
    "columns": [],
    "reader": "r1",
    "rows": [[1]],
    "source": "s1",
    "statement_sha256": "t1",
    "target": "clickhouse",
    "writer": "w1",
}


def add(root: Path, directory: str, data: bytes, suffix: str) -> Path:
    """Write `data` as a shard of `directory` named by its digest."""
    path: Path = root / directory / f"{hashlib.sha256(data).hexdigest()}{suffix}"
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(data)
    return path


def controls(
    observations: dict[str, object], writer: str = "w", result: str = "d", duckdb_sql: str = "q"
) -> bytes:
    """A Databricks control shard for the running DuckDB: one control of `writer` and `result`."""
    control: dict[str, str] = {"reader": "r", "writer": writer, "databricks": result}
    fixture: dict[str, object] = {
        "engine": duckdb.__version__,
        "profile": "p",
        "controls": [{**control, "duckdb": duckdb_sql}],
        "observations": observations,
    }
    return json.dumps(fixture).encode()


def tree(root: Path) -> None:
    """One observation shard and one control shard."""
    add(root, OBSERVATION_SHARDS, (json.dumps(OBSERVATION) + "\n").encode(), ".jsonl")
    add(root, CONTROL_SHARDS, controls({"w": "ordinary", "d": "result"}), ".json")


def retire(root: Path, digest: str, directory: str = OBSERVATION_SHARDS) -> None:
    """Append a retirement of `digest` from `directory`."""
    path: Path = root / RETIRED_SHARDS_FILE
    path.parent.mkdir(parents=True, exist_ok=True)
    with path.open("a", encoding="utf-8") as listed:
        listed.write(
            f'[[retired]]\ndirectory = "{directory}"\nsha256 = "{digest}"\nreason = "re-recorded"\n'
        )


def only(root: Path, directory: str) -> Path:
    """The one shard `directory` holds."""
    (path,) = (root / directory).iterdir()
    return path


def replace(root: Path) -> None:
    """Re-record the observation shard: a new shard, and the old one retired."""
    old: Path = only(root, OBSERVATION_SHARDS)
    old.unlink()
    add(root, OBSERVATION_SHARDS, b"{}\n", ".jsonl")
    retire(root, old.stem)


def base_commit(root: Path) -> None:
    """Commit `tree` plus one already-retired shard as the base a branch is checked against."""
    tree(root)
    gone: Path = add(root, OBSERVATION_SHARDS, b"[]\n", ".jsonl")
    gone.unlink()
    retire(root, gone.stem)
    for arguments in (
        ("init", "-q"),
        ("add", "-A"),
        ("-c", "user.name=t", "-c", "user.email=t@t", "commit", "-qm", "base"),
    ):
        subprocess.run(("git", "-C", str(root), *arguments), check=True)


def link(root: Path) -> None:
    """A shard that is a symbolic link to a file outside the shard folder, named by its digest."""
    outside: Path = root / "elsewhere.jsonl"
    outside.write_bytes(b"{}\n")
    folder: Path = root / OBSERVATION_SHARDS
    (folder / f"{hashlib.sha256(outside.read_bytes()).hexdigest()}.jsonl").symlink_to(outside)


def overlap(root: Path, rows: tuple[object, object] = ([[1]], [[2]])) -> None:
    """Two observation shards recording the same Databricks reader and writer from two sources."""
    for source, shard_rows in zip(("s1", "s2"), rows, strict=True):
        again: dict[str, object] = {
            **OBSERVATION,
            "target": "databricks",
            "rows": shard_rows,
            "source": source,
        }
        add(root, OBSERVATION_SHARDS, (json.dumps(again) + "\n").encode(), ".jsonl")


def twice(root: Path) -> None:
    """One observation shard recording the same Databricks reader and writer with two results."""
    lines: str = "".join(
        json.dumps({**OBSERVATION, "target": "databricks", "rows": rows}) + "\n"
        for rows in ([[1]], [[2]])
    )
    add(root, OBSERVATION_SHARDS, lines.encode(), ".jsonl")


def control_twice(root: Path) -> None:
    """One control shard holding one control twice with other DuckDB SQL."""
    fixture: dict[str, object] = json.loads(controls({}))
    control: dict[str, str] = {"reader": "r", "writer": "w", "databricks": "d", "duckdb": "q"}
    fixture["controls"] = [control, {**control, "duckdb": "q2"}]
    add(root, CONTROL_SHARDS, json.dumps(fixture).encode(), ".json")


def named_twice(root: Path) -> None:
    """One control shard whose observations name `d` twice; plain JSON loading keeps the last."""
    text: str = (
        controls({"d": "result"}).decode().replace('"d": "result"', '"d": "result", "d": "x"')
    )
    add(root, CONTROL_SHARDS, text.encode(), ".json")
