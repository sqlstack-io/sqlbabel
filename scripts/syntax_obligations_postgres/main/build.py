"""Write coverage/syntax-postgres/obligations/<family>.toml and the cases of the focus forms."""

from __future__ import annotations

import argparse
import json
import sys
import tempfile
import tomllib
from pathlib import Path

from scripts.grammar_obligations._helpers.shared_state import isolated_shared_state
from scripts.grammar_obligations.exceptions import ObligationError
from scripts.grammar_obligations.models import DialectConfig, ReceiptView
from scripts.syntax_obligations_postgres._helpers.adapt import postgres_config, retired_ids
from scripts.syntax_obligations_postgres._helpers.cases import (
    focus_forms,
    receipt_view,
    write_family,
)
from scripts.syntax_obligations_postgres._helpers.files import (
    merged_copy,
    restore,
    snapshot,
    stale_files,
)
from scripts.syntax_obligations_postgres.constants import (
    DEFAULT_FOCUS,
    DEFAULT_ROOT,
    FAMILIES,
    OBLIGATIONS_DIR,
    RECEIPTS_DIR,
)


def _issued_ids(root: Path) -> set[str]:
    """Every obligation id written under the root's obligations/."""
    issued: set[str] = set()
    for family in FAMILIES:
        path: Path = root / OBLIGATIONS_DIR / f"{family}.toml"
        if not path.exists():
            continue
        rows: list[dict[str, object]] = tomllib.loads(path.read_text()).get("obligation", [])
        issued.update(str(row["id"]) for row in rows)
    return issued


@isolated_shared_state()
def run_build(argv: list[str] | None = None) -> int:
    """Regenerate every family's obligations and the focus forms' cases, or with --check compare."""
    parser: argparse.ArgumentParser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", type=Path, default=DEFAULT_ROOT)
    parser.add_argument("--focus", type=Path, default=DEFAULT_FOCUS)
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
        evidence: Path = arguments.evidence or arguments.root
        with tempfile.TemporaryDirectory() as directory:
            built: Path = merged_copy(root=arguments.root, evidence=evidence, into=Path(directory))
            _build(root=built, focus_file=arguments.focus, previous=_issued_ids(built))
            stale: list[Path] = stale_files(root=arguments.root, evidence=evidence, built=built)
        for path in stale:
            print(
                f"stale: {path} is missing, differs, or is not written by the build",
                file=sys.stderr,
            )
        print(
            f"dialect cases: {arguments.root}: {len(stale)} stale files; "
            "run without --check to regenerate"
        )
        return 1 if stale else 0
    previous: set[str] = _issued_ids(arguments.root)
    kept: dict[Path, bytes] = snapshot(arguments.root)
    try:
        _build(root=arguments.root, focus_file=arguments.focus, previous=previous)
    except BaseException:
        restore(root=arguments.root, kept=kept)
        raise
    return 0


def _build(*, root: Path, focus_file: Path, previous: set[str]) -> None:
    """Write every family, then refuse a reissued id or one that left without a tombstone."""
    config: DialectConfig = postgres_config(root=root)
    receipts: ReceiptView = receipt_view(root / RECEIPTS_DIR)
    focus: set[str] = set(focus_forms(focus_file))
    for family in FAMILIES:
        obligations, cases = write_family(
            config=config, root=root, family=family, focus=focus, receipts=receipts
        )
        print(json.dumps({"family": family, "obligations": obligations, "cases": cases}))
    retired: set[str] = retired_ids(root)
    issued: set[str] = _issued_ids(root)
    reissued: set[str] = retired & issued
    if reissued:
        raise ObligationError(f"retired obligation ids issued again: {sorted(reissued)}")
    vanished: set[str] = previous - issued - retired
    if vanished:
        raise ObligationError(
            f"obligation ids left the root without a tombstone: {sorted(vanished)}"
        )
