"""The recorder's arguments, the pending cases it reads, and the journal it appends to."""

from __future__ import annotations

import argparse
import hashlib
import json
import random
from pathlib import Path

from scripts.bigquery_receipts._helpers.values import row_of
from scripts.bigquery_receipts.exceptions import StopRun
from scripts.bigquery_receipts.types import Row
from scripts.bigquery_results._helpers.record import (
    effect_row,
    journal_line,
    query_row,
    worst_case,
)
from scripts.bigquery_results.constants import (
    COMMAND_DEFAULTS,
    COMMAND_EFFECTS,
    COMMAND_QUERIES,
    DEFAULT_BUDGET,
    FAILED,
    PROGRESS_EVERY,
    RECORDABLE_REASONS,
    RECORDER_HELP,
    SOURCE_DIALECT,
    SUCCEEDED,
)
from scripts.bigquery_results.exceptions import SkipCase
from scripts.bigquery_results.models import Engine


def parser() -> argparse.ArgumentParser:
    parser: argparse.ArgumentParser = argparse.ArgumentParser(description=RECORDER_HELP)
    commands: argparse._SubParsersAction = parser.add_subparsers(dest="command", required=True)
    for name in (COMMAND_QUERIES, COMMAND_EFFECTS):
        command: argparse.ArgumentParser = commands.add_parser(name)
        command.add_argument("pending", type=Path)
        command.add_argument("journal", type=Path)
        command.add_argument("--seed", type=int, default=1)
        command.add_argument(
            "--sample", type=int, default=0, help="queries: a percentage; effects: a count"
        )
        command.add_argument("--budget", type=int, default=DEFAULT_BUDGET, help="effects: bytes")
    defaults: argparse.ArgumentParser = commands.add_parser(COMMAND_DEFAULTS)
    defaults.add_argument("out", type=Path)
    return parser


def pending_cases(*, pending: Path, effects: bool, done: set[str]) -> list[Row]:
    """The pending BigQuery cases of one kind, by file name, less those the journal answers."""
    cases: list[Row] = [json.loads(path.read_text()) for path in sorted(pending.glob("*.json"))]
    return [
        case
        for case in cases
        if case.get("source_dialect") == SOURCE_DIALECT
        and bool(case.get("effect")) == effects
        and answer_of(case) not in done
    ]


def answer_of(case: Row) -> str:
    """What names a pending case's answer: an effect case's hash, or a query's reference and SQL."""
    if case.get("effect"):
        return str(case.get("case_hash"))
    sql_sha256: str = hashlib.sha256(str(case.get("source_sql")).encode()).hexdigest()
    return f"{case.get('case_reference')} {sql_sha256}"


def _recorded(row: Row) -> str | None:
    """The answer a journal row gives the importer an outcome for, or None."""
    if row.get("effect"):
        return str(row_of(row.get("effect")).get("case_hash"))
    reason: object = row_of(row.get("error")).get("reason")
    if row.get("state") == SUCCEEDED or (
        row.get("state") == FAILED and reason in RECORDABLE_REASONS
    ):
        return f"{row.get('key')} {row.get('sql_sha256')}"
    return None


def journaled(journal: Path) -> set[str]:
    """The answers the journal already records an outcome for; a partial last line stops the run."""
    if not journal.exists():
        return set()
    text: str = journal.read_text()
    if text and not text.endswith("\n"):
        raise StopRun(f"{journal} ends in a partial line; remove it before recording again")
    answers: list[str | None] = [_recorded(json.loads(line)) for line in text.splitlines() if line]
    return {answer for answer in answers if answer is not None}


def record(*, arguments: argparse.Namespace, engine: Engine) -> int:
    """Record the chosen cases in a shuffled order, appending one journal line per case."""
    effects: bool = arguments.command == COMMAND_EFFECTS
    done: set[str] = journaled(arguments.journal)
    cases: list[Row] = pending_cases(pending=arguments.pending, effects=effects, done=done)
    chooser: random.Random = random.Random(arguments.seed)
    chooser.shuffle(cases)
    if arguments.sample:
        kept: int = arguments.sample if effects else len(cases) * arguments.sample // 100
        cases = cases[: max(1, kept)]
    total: int = 0
    skipped: int = 0
    with arguments.journal.open("a") as journal:
        for number, case in enumerate(cases, 1):
            if effects and total + worst_case(case) > arguments.budget:
                print(f"stopped before case {number}: {total} bytes billed")
                break
            try:
                row, billed = (
                    effect_row(engine=engine, case=case)
                    if effects
                    else (query_row(engine=engine, case=case), 0)
                )
            except SkipCase as skip:
                total += skip.billed
                skipped += 1
                print(f"not recorded: {case['case_reference']}: {skip}", flush=True)
                continue
            total += billed
            journal.write(journal_line(row))
            journal.flush()
            if effects or number % PROGRESS_EVERY == 0:
                print(f"{number}/{len(cases)} {row['state']}, {total} bytes billed", flush=True)
    print(f"done: {len(cases) - skipped} cases, {skipped} not recorded, {total} bytes billed")
    return 0
