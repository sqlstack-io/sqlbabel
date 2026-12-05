"""Write coverage/syntax-bigquery/signatures.toml from the pinned GoogleSQL sources."""

from __future__ import annotations

import argparse
import difflib
import sys
from pathlib import Path

from scripts.syntax_obligations_bigquery._helpers.signatures import signatures_text
from scripts.syntax_obligations_bigquery.constants import (
    DEFAULT_ROOT,
    GOOGLESQL_EVIDENCE_DIR,
    SIGNATURES_FILE,
)


def run_signatures(argv: list[str] | None = None) -> int:
    """Regenerate the signature table; with --check, exit 1 when the committed one differs."""
    parser: argparse.ArgumentParser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", type=Path, default=DEFAULT_ROOT)
    parser.add_argument(
        "--evidence",
        type=Path,
        required=True,
        help="the BigQuery syntax evidence, which holds the pinned GoogleSQL sources",
    )
    parser.add_argument("--check", action="store_true")
    arguments: argparse.Namespace = parser.parse_args(argv)
    text: str = signatures_text(
        googlesql=arguments.evidence / GOOGLESQL_EVIDENCE_DIR, root=arguments.root
    )
    target: Path = arguments.root / SIGNATURES_FILE
    if not arguments.check:
        target.write_text(text)
        return 0
    committed: str = target.read_text() if target.exists() else ""
    if committed == text:
        print("signatures: passed, 0 differences")
        return 0
    sys.stdout.writelines(
        difflib.unified_diff(
            committed.splitlines(keepends=True),
            text.splitlines(keepends=True),
            str(target),
            "regenerated",
            n=1,
        )
    )
    print(f"signatures: {target} differs from the pinned sources; run without --check")
    return 1
