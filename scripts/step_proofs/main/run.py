"""Run a step proof's warehouse queries and write their results beside them."""

from __future__ import annotations

import argparse
import sys
from pathlib import Path

from scripts.clickhouse_receipts.classes.client import Client
from scripts.step_proofs._helpers.clickhouse import clickhouse_run
from scripts.step_proofs._helpers.results import normalized
from scripts.step_proofs.constants import (
    CLICKHOUSE,
    MUTATION_PREFIX,
    MUTATION_QUERY_SUFFIX,
    WRITER_QUERY_FILE,
    WRITER_RESULTS_FILE,
)


def _required(*, client: Client, sql: str) -> str:
    return client.require(sql=sql)


def run_step_proof(argv: list[str] | None = None) -> int:
    """Run the writer's query and every mutation's on the writer's warehouse; print its engine."""
    parser: argparse.ArgumentParser = argparse.ArgumentParser(description=run_step_proof.__doc__)
    parser.add_argument("--writer", required=True, choices=[CLICKHOUSE])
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
    engine, results = clickhouse_run(
        queries=[query.read_text(encoding="utf-8") for query in queries], run=_required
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
