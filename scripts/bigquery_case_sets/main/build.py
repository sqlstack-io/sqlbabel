"""Write the case-mapping sets the BigQuery UPPER and LOWER guards test, or check them."""

from __future__ import annotations

import argparse
import sys
from pathlib import Path

from scripts.bigquery_case_sets._helpers.rendering import quick_check_text, sets_text
from scripts.bigquery_case_sets.constants import (
    CASE_FOLDING,
    DUCKDB_UNICODE,
    LATEST_UNICODE,
    NORMALIZATION_PROPS,
    QUICK_CHECK_TARGET,
    SPECIAL_CASING,
    TARGET,
    UCD_URL,
    UNICODE_DATA,
)


def run_build(argv: list[str] | None = None) -> int:
    """Regenerate the sets from --ucd; with --check, exit 1 when a committed file differs."""
    sources: str = ", ".join(
        UCD_URL.format(version=version, name=name)
        for version, name in (
            (DUCKDB_UNICODE, UNICODE_DATA),
            (LATEST_UNICODE, UNICODE_DATA),
            (LATEST_UNICODE, SPECIAL_CASING),
            (LATEST_UNICODE, NORMALIZATION_PROPS),
            (LATEST_UNICODE, CASE_FOLDING),
        )
    )
    parser: argparse.ArgumentParser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--ucd",
        type=Path,
        required=True,
        help=f"a directory of <stem>-<version>.txt copies of {sources}",
    )
    parser.add_argument("--check", action="store_true")
    arguments: argparse.Namespace = parser.parse_args(argv)
    texts: dict[Path, str] = {
        TARGET: sets_text(arguments.ucd),
        QUICK_CHECK_TARGET: quick_check_text(arguments.ucd),
    }
    if not arguments.check:
        for target, text in texts.items():
            target.write_text(text)
        return 0
    differing: list[str] = [
        str(target)
        for target, text in texts.items()
        if not target.exists() or target.read_text() != text
    ]
    if not differing:
        print("case sets: passed, 0 differences")
        return 0
    print(
        f"case sets: {', '.join(differing)} differs from the pinned Unicode data; "
        "run without --check"
    )
    sys.stdout.flush()
    return 1
