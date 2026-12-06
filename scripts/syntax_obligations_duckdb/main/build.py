"""Write coverage/syntax-duckdb obligations and cases, or with --check compare them."""

from __future__ import annotations

import argparse
import json
import shutil
import sys
import tempfile
from pathlib import Path

from scripts.grammar_obligations._helpers.shared_state import isolated_shared_state
from scripts.grammar_obligations.exceptions import ObligationError
from scripts.grammar_obligations.models import DialectConfig, ReceiptView
from scripts.syntax_obligations_duckdb._helpers.adapt import duckdb_config, issued_ids, retired_ids
from scripts.syntax_obligations_duckdb._helpers.cases import (
    receipt_view,
    stale_files,
    write_family,
)
from scripts.syntax_obligations_duckdb.constants import (
    CASES_DIR,
    DEFAULT_ROOT,
    FAMILIES,
    RECEIPTS_DIR,
)


@isolated_shared_state()
def run_build(argv: list[str] | None = None) -> int:
    """Regenerate every family's obligations and cases, or with --check compare them."""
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
    if arguments.check:
        return _check(root=arguments.root, evidence=arguments.evidence or arguments.root)
    _build(arguments.root)
    return 0


def _build(root: Path) -> None:
    """Write every family's obligations and cases into the root; fail if an id vanished."""
    previous: set[str] = issued_ids(root)
    config: DialectConfig = duckdb_config()
    receipts: ReceiptView = receipt_view(root / RECEIPTS_DIR)
    for family in FAMILIES:
        obligations, cases = write_family(
            config=config, root=root, family=family, receipts=receipts
        )
        print(json.dumps({"family": family, "obligations": obligations, "cases": cases}))
    retired: set[str] = retired_ids(root)
    issued: set[str] = issued_ids(root)
    reissued: set[str] = retired & issued
    if reissued:
        raise ObligationError(f"retired obligation ids issued again: {sorted(reissued)}")
    vanished: set[str] = previous - issued - retired
    if vanished:
        raise ObligationError(
            f"obligation ids left the root without a tombstone: {sorted(vanished)}"
        )


def _check(*, root: Path, evidence: Path) -> int:
    """Build a copy of the root with the evidence's receipts and cases; print each stale file."""
    with tempfile.TemporaryDirectory() as directory:
        built: Path = Path(directory) / "root"
        shutil.copytree(root, built)
        for name in (RECEIPTS_DIR, CASES_DIR):
            shutil.rmtree(built / name, ignore_errors=True)
            if (evidence / name).is_dir():
                shutil.copytree(evidence / name, built / name, copy_function=shutil.copyfile)
        _build(built)
        stale: list[Path] = stale_files(root=root, evidence=evidence, built=built)
    for path in stale:
        print(f"stale: {path} is missing, differs, or is not written by the build", file=sys.stderr)
    print(f"dialect cases: {root}: {len(stale)} stale files; run without --check to regenerate")
    return 1 if stale else 0
