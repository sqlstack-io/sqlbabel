"""Write the hand cases from the reviewed list, or check the receipts and scan the signed ones."""

from __future__ import annotations

import argparse
import subprocess
from collections.abc import Callable
from pathlib import Path

from scripts.postgres_hand_receipts._helpers.checks import receipt_problems, scan
from scripts.postgres_hand_receipts._helpers.entries import (
    cases_text,
    hand_case,
    read_entries,
    signed,
)
from scripts.postgres_hand_receipts.constants import (
    CASES_FILE,
    CHECK_ARGUMENTS,
    CHECK_TIMEOUT_SECONDS,
    COMMAND_CASES,
    COMMAND_CHECK,
    HAND_DIR,
    LIST_PATH,
    RECEIPTS_DIR,
    REVIEW_PATH,
)
from scripts.postgres_receipts._helpers.run import by_case
from scripts.postgres_receipts.types import Row


def _parser() -> argparse.ArgumentParser:
    """The command line: cases and check."""
    parser: argparse.ArgumentParser = argparse.ArgumentParser(description=__doc__)
    commands: argparse._SubParsersAction = parser.add_subparsers(dest="command", required=True)
    cases: argparse.ArgumentParser = commands.add_parser(COMMAND_CASES)
    cases.add_argument("--out", type=Path, required=True)
    check: argparse.ArgumentParser = commands.add_parser(COMMAND_CHECK)
    check.add_argument(
        "--evidence", type=Path, required=True, help="the syntax/postgres evidence directory"
    )
    check.add_argument(
        "--binary", type=Path, required=True, help="the sqlbabel binary whose check scans them"
    )
    return parser


def _check_exit(binary: Path) -> Callable[[str], int]:
    """A function giving `sqlbabel check --dialect postgres`'s exit code on SQL."""

    def run(sql: str) -> int:
        done: subprocess.CompletedProcess[str] = subprocess.run(  # noqa: S603
            [str(binary), *CHECK_ARGUMENTS],
            input=sql,
            capture_output=True,
            text=True,
            timeout=CHECK_TIMEOUT_SECONDS,
            check=False,
        )
        return done.returncode

    return run


def run_hand_receipts(argv: list[str] | None = None) -> int:
    """`cases` writes the referee cases; `check` fails on a bad receipt or a wrong refusal."""
    arguments: argparse.Namespace = _parser().parse_args(argv)
    list_text: str = LIST_PATH.read_text(encoding="utf-8")
    entries, problems = read_entries(list_text)
    if arguments.command == COMMAND_CASES:
        if problems:
            print("\n".join(problems))
            return 1
        arguments.out.parent.mkdir(parents=True, exist_ok=True)
        arguments.out.write_text(cases_text(entries), encoding="utf-8")
        return 0
    hand: Path = arguments.evidence / HAND_DIR
    cases_path: Path = hand / CASES_FILE
    if not cases_path.exists() or cases_path.read_text(encoding="utf-8") != cases_text(entries):
        problems.append(
            f"{cases_path}: differs from {LIST_PATH}; write it with `cases` and record it again"
        )
    cases: list[Row] = [hand_case(entry) for entry in entries]
    receipts: dict[str, Row] = (
        by_case([hand / RECEIPTS_DIR]) if (hand / RECEIPTS_DIR).exists() else {}
    )
    problems.extend(receipt_problems(cases, receipts))
    if problems:
        print("\n".join(problems))
        return 1
    if not signed(list_text, REVIEW_PATH):
        print(f"hand receipts: {LIST_PATH} has no current sign-off, so they feed no scan")
        return 0
    found, figures = scan(cases, receipts, _check_exit(arguments.binary))
    for phase, (total, refused) in sorted(figures.items()):
        print(f"hand receipts: check refuses {refused} of {total} {phase}")
    print("\n".join(found))
    return 1 if found else 0
