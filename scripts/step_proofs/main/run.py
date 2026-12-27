"""Run a step proof's warehouse queries and write their results beside them."""

from __future__ import annotations

import argparse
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
from scripts.step_proofs._helpers.queries import proof_queries
from scripts.step_proofs._helpers.results import error_of, normalized, run_line
from scripts.step_proofs.constants import (
    BIGQUERY,
    CLICKHOUSE,
    DATABRICKS,
    QUERY_SUFFIX,
    RUN_ID_PREFIX,
    RUNS_FILE,
    WRITER_QUERY,
)
from scripts.step_proofs.models import Ran


def _results(*, writer: str, queries: list[str]) -> tuple[str, list[Ran]]:
    """The engine and what each query gave on `writer`'s warehouse."""
    if writer == BIGQUERY:
        names: RunNames = run_names(
            run_id=RUN_ID_PREFIX + uuid.uuid4().hex[:12], project=run_project()
        )
        return bigquery_run(queries=queries, transport=environment_transport(), names=names)
    if writer == DATABRICKS:
        return databricks_run(queries=queries, client=DatabricksClient())
    return clickhouse_run(queries=queries)


def run_step_proof(argv: list[str] | None = None) -> int:
    """Run the writer's, each mutation's and their guard rows' queries; print the engine."""
    parser: argparse.ArgumentParser = argparse.ArgumentParser(description=run_step_proof.__doc__)
    parser.add_argument("--writer", required=True, choices=[BIGQUERY, CLICKHOUSE, DATABRICKS])
    parser.add_argument("--dir", type=Path, required=True)
    arguments: argparse.Namespace = parser.parse_args(argv)
    directory: Path = arguments.dir
    queries: list[Path] = proof_queries(directory)
    engine: str
    results: list[Ran]
    engine, results = _results(
        writer=arguments.writer,
        # Universal newline conversion would change CR and CRLF inside SQL literals.
        queries=[query.read_bytes().decode("utf-8") for query in queries],
    )
    for query, ran in zip(queries, results, strict=True):
        error: object = error_of(ran.text)
        if error is not None and query.name == WRITER_QUERY:
            raise SystemExit(f"{query.name} failed on {engine}: {error}")
        name: str = query.name.removesuffix(QUERY_SUFFIX) + ".jsonl"
        (directory / name).write_text(normalized(ran.text), encoding="utf-8")
    if any(ran.id for ran in results):
        lines: list[str] = [
            run_line(query=query.name, ran=ran) for query, ran in zip(queries, results, strict=True)
        ]
        (directory / RUNS_FILE).write_text("".join(lines), encoding="utf-8")
    print(engine)
    print(f"step proofs: ran {len(queries)} queries on {engine}", file=sys.stderr)
    return 0
