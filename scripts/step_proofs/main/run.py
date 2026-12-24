"""Run a step proof's warehouse queries and write their results beside them."""

from __future__ import annotations

import argparse
import json
import re
import sys
import uuid
from pathlib import Path

from scripts.bigquery_receipts._helpers.engine import environment_transport
from scripts.bigquery_receipts._helpers.names import run_names, run_project
from scripts.bigquery_receipts.models import RunNames
from scripts.databricks_receipts.classes.client import Client as DatabricksClient
from scripts.step_proofs._helpers.bigquery import bigquery_run
from scripts.step_proofs._helpers.clickhouse import clickhouse_run
from scripts.step_proofs._helpers.databricks import databricks_run
from scripts.step_proofs._helpers.results import normalized
from scripts.step_proofs.constants import (
    BIGQUERY,
    CLICKHOUSE,
    DATABRICKS,
    QUERY_PATTERN,
    QUERY_SUFFIX,
    RUN_ID_PREFIX,
    WRITER_QUERY,
)


def _results(*, writer: str, queries: list[str]) -> tuple[str, list[str]]:
    """The engine and each query's result text, or its error line, on `writer`'s warehouse."""
    if writer == BIGQUERY:
        names: RunNames = run_names(
            run_id=RUN_ID_PREFIX + uuid.uuid4().hex[:12], project=run_project()
        )
        return bigquery_run(queries=queries, transport=environment_transport(), names=names)
    if writer == DATABRICKS:
        return databricks_run(queries=queries, client=DatabricksClient())
    return clickhouse_run(queries=queries)


def _order(path: Path) -> tuple[int, int]:
    """The writer's query first, then each mutation's, each followed by its guard rows'."""
    found: re.Match[str] | None = re.fullmatch(QUERY_PATTERN, path.name)
    if found is None:
        raise ValueError(path.name)
    return (int(found["mutation"] or -1), int(found["guard"] or -1))


def run_step_proof(argv: list[str] | None = None) -> int:
    """Run the writer's, each mutation's and their guard rows' queries; print the engine."""
    parser: argparse.ArgumentParser = argparse.ArgumentParser(description=run_step_proof.__doc__)
    parser.add_argument("--writer", required=True, choices=[BIGQUERY, CLICKHOUSE, DATABRICKS])
    parser.add_argument("--dir", type=Path, required=True)
    arguments: argparse.Namespace = parser.parse_args(argv)
    directory: Path = arguments.dir
    queries: list[Path] = sorted(
        (
            path
            for path in directory.glob(f"*{QUERY_SUFFIX}")
            if re.fullmatch(QUERY_PATTERN, path.name)
        ),
        key=_order,
    )
    engine: str
    results: list[str]
    engine, results = _results(
        writer=arguments.writer,
        queries=[query.read_text(encoding="utf-8") for query in queries],
    )
    for query, text in zip(queries, results, strict=True):
        error: object = _error(text)
        if error is not None and query.name == WRITER_QUERY:
            raise SystemExit(f"{query.name} failed on {engine}: {error}")
        name: str = query.name.removesuffix(QUERY_SUFFIX) + ".jsonl"
        (directory / name).write_text(normalized(text), encoding="utf-8")
    print(engine)
    print(f"step proofs: ran {len(queries)} queries on {engine}", file=sys.stderr)
    return 0


def _error(text: str) -> object:
    """The engine's error when `text` is the one error line of a failed statement, else None."""
    lines: list[str] = [line for line in text.splitlines() if line.strip()]
    if len(lines) != 1 or not lines[0].lstrip().startswith("{"):
        return None
    row: object = json.loads(lines[0])
    return row.get("error") if isinstance(row, dict) else None
