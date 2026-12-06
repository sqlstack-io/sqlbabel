"""Write coverage/syntax-bigquery obligations and cases, or with --check compare them."""

from __future__ import annotations

import argparse
import itertools
import json
import sys
from pathlib import Path

from scripts.grammar_obligations._helpers.shared_state import isolated_shared_state
from scripts.grammar_obligations.types import Row
from scripts.syntax_obligations_bigquery._helpers.cases import receipt_view
from scripts.syntax_obligations_bigquery._helpers.parser import (
    agreement,
    analysis_shaped,
    engine_confirmed,
    gate,
)
from scripts.syntax_obligations_bigquery._helpers.root import (
    plan,
    refuse_vanished,
    stale_files,
    write_root,
)
from scripts.syntax_obligations_bigquery.constants import DEFAULT_ROOT, RECEIPTS_DIR
from scripts.syntax_obligations_bigquery.models import EngineEvidence, FamilyPlan, Verdict


@isolated_shared_state()
def run_build(argv: list[str] | None = None) -> int:
    """Build the root from the catalogue and receipts, or with --check compare it."""
    parser: argparse.ArgumentParser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", type=Path, default=DEFAULT_ROOT)
    parser.add_argument("--parser", type=Path, help="the pinned GoogleSQL execute_query_linux")
    parser.add_argument(
        "--evidence",
        type=Path,
        help="with --check: the directory whose receipts/ the build reads and cases/ it writes",
    )
    parser.add_argument(
        "--check",
        action="store_true",
        help="write nothing and skip the parser gate; fail when a committed file differs",
    )
    arguments: argparse.Namespace = parser.parse_args(argv)
    if arguments.check:
        return _check(root=arguments.root, evidence=arguments.evidence or arguments.root)
    if arguments.parser is None or arguments.evidence is not None:
        parser.error("a build writes the root and needs --parser; --evidence is for --check")
    return _build(root=arguments.root, parser=arguments.parser)


def _build(*, root: Path, parser: Path) -> int:
    """Plan every family, gate every case through the parser, then write the root."""
    planned: dict[str, FamilyPlan] = plan(root)
    refuse_vanished(root=root, planned=planned)
    cases: list[Row] = list(itertools.chain.from_iterable(p.cases for p in planned.values()))
    settle: set[str] = set()
    withdrawn: list[tuple[str, str]] = []
    for family_plan in planned.values():
        settle |= family_plan.settle
        withdrawn += family_plan.withdrawn
    phases: dict[tuple[str, str], str] = receipt_view(root / RECEIPTS_DIR).phases
    confirmed: frozenset[str] = engine_confirmed(cases=cases, phases=phases)
    found: dict[str, Verdict] = gate(
        parser=parser,
        cases=cases,
        settle=frozenset(settle),
        withdrawn=withdrawn,
        evidence=EngineEvidence(confirmed=confirmed, shaped=analysis_shaped(root / RECEIPTS_DIR)),
    )
    write_root(root=root, planned=planned)
    print(json.dumps({"parser": agreement(cases=cases, found=found, confirmed=confirmed)}))
    return 0


def _check(*, root: Path, evidence: Path) -> int:
    """Print each committed file that differs from the build, and fail when any does."""
    stale: list[Path] = stale_files(root=root, evidence=evidence)
    for path in stale:
        print(f"stale: {path} is missing, differs, or is not written by the build", file=sys.stderr)
    print(f"dialect cases: {root}: {len(stale)} stale files; run without --check to regenerate")
    return 1 if stale else 0
