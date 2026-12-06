"""Write coverage/syntax-sqlite obligations and cases, or with --check compare them."""

from __future__ import annotations

import argparse
import json
import sys
import tempfile
from pathlib import Path

from scripts.grammar_obligations._helpers.shared_state import isolated_shared_state
from scripts.grammar_obligations.types import Row
from scripts.syntax_obligations_sqlite._helpers.cases import stale_files, write_family
from scripts.syntax_obligations_sqlite._helpers.root import merged_root, planned_families
from scripts.syntax_obligations_sqlite.constants import DEFAULT_ROOT


@isolated_shared_state()
def run_build(argv: list[str] | None = None) -> int:
    """Regenerate every family's obligations and cases, or write nothing if an id would vanish."""
    parser: argparse.ArgumentParser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", type=Path, default=DEFAULT_ROOT)
    parser.add_argument(
        "--evidence",
        type=Path,
        help="with --check: the directory whose receipts/ the build reads and cases/ it writes",
    )
    parser.add_argument(
        "--check", action="store_true", help="write nothing; fail when a committed file differs"
    )
    arguments: argparse.Namespace = parser.parse_args(argv)
    if arguments.evidence is not None and not arguments.check:
        parser.error("--evidence is for --check")
    evidence: Path = arguments.evidence or arguments.root
    with tempfile.TemporaryDirectory() as directory:
        source: Path = merged_root(root=arguments.root, evidence=evidence, into=Path(directory))
        planned: dict[str, tuple[list[Row], list[Row]]] = planned_families(source)
    if arguments.check:
        return _check(root=arguments.root, evidence=evidence, planned=planned)
    for family, (rows, cases) in planned.items():
        write_family(root=arguments.root, family=family, rows=rows, cases=cases)
        print(json.dumps({"family": family, "obligations": len(rows), "cases": len(cases)}))
    return 0


def _check(*, root: Path, evidence: Path, planned: dict[str, tuple[list[Row], list[Row]]]) -> int:
    """Print each committed file that differs from the build, and fail when any does."""
    stale: list[Path] = stale_files(root=root, evidence=evidence, planned=planned)
    for path in stale:
        print(f"stale: {path} is missing, differs, or is not written by the build", file=sys.stderr)
    print(f"dialect cases: {root}: {len(stale)} stale files; run without --check to regenerate")
    return 1 if stale else 0
