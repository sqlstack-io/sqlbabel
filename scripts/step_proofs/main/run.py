"""Run a step proof's warehouse queries and write their results beside them."""

from __future__ import annotations

import argparse
import sys
import uuid
from pathlib import Path

from scripts.bigquery_receipts._helpers.engine import environment_transport
from scripts.bigquery_receipts._helpers.names import run_names, run_project
from scripts.bigquery_receipts.models import RunNames
from scripts.clickhouse_receipts.classes.client import Client
from scripts.databricks_receipts.classes.client import Client as DatabricksClient
from scripts.step_proofs._helpers.bigquery import bigquery_run
from scripts.step_proofs._helpers.clickhouse import clickhouse_run
from scripts.step_proofs._helpers.databricks import databricks_run
from scripts.step_proofs._helpers.results import normalized
from scripts.step_proofs.constants import (
    BIGQUERY,
    CLICKHOUSE,
    DATABRICKS,
    MUTATION_PREFIX,
    MUTATION_QUERY_SUFFIX,
    RUN_ID_PREFIX,
    WRITER_QUERY_FILE,
    WRITER_RESULTS_FILE,
)


def _required(*, client: Client, sql: str) -> str:
    return client.require(sql=sql)


def _results(*, writer: str, queries: list[str]) -> tuple[str, list[str]]:
    """The engine and each query's result text on `writer`'s warehouse."""
    if writer == BIGQUERY:
        names: RunNames = run_names(
            run_id=RUN_ID_PREFIX + uuid.uuid4().hex[:12], project=run_project()
        )
        return bigquery_run(queries=queries, transport=environment_transport(), names=names)
    if writer == DATABRICKS:
        return databricks_run(queries=queries, client=DatabricksClient())
    return clickhouse_run(queries=queries, run=_required)


def run_step_proof(argv: list[str] | None = None) -> int:
    """Run the writer's query and every mutation's on the writer's warehouse; print its engine."""
    parser: argparse.ArgumentParser = argparse.ArgumentParser(description=run_step_proof.__doc__)
    parser.add_argument("--writer", required=True, choices=[BIGQUERY, CLICKHOUSE, DATABRICKS])
    parser.add_argument("--dir", type=Path, required=True)
    arguments: argparse.Namespace = parser.parse_args(argv)
    directory: Path = arguments.dir
    mutations: list[Path] = sorted(
        directory.glob(f"{MUTATION_PREFIX}*{MUTATION_QUERY_SUFFIX}"),
        key=lambda path: int(path.name.removeprefix(MUTATION_PREFIX).split(".")[0]),
    )
    queries: list[Path] = [directory / WRITER_QUERY_FILE, *mutations]
    engine: str
    results: list[str]
    engine, results = _results(
        writer=arguments.writer,
        queries=[query.read_text(encoding="utf-8") for query in queries],
    )
    outputs: list[str] = [
        WRITER_RESULTS_FILE,
        *(path.name.removesuffix(MUTATION_QUERY_SUFFIX) + ".jsonl" for path in mutations),
    ]
    for name, text in zip(outputs, results, strict=True):
        (directory / name).write_text(normalized(text), encoding="utf-8")
    print(engine)
    print(f"step proofs: ran {len(queries)} queries on {engine}", file=sys.stderr)
    return 0
