"""Write the PostgreSQL translation obligations from the cases, or with --check compare them."""

from __future__ import annotations

import argparse
import json
import sys
from pathlib import Path

from scripts.obligation_ids._helpers.ids import committed_rows, retired_ids
from scripts.obligation_ids._helpers.receipts import source_outcomes
from scripts.translation_obligations_postgres._helpers.obligations import (
    family_entries,
    family_text,
    live_forms,
    set_aside_statements,
)
from scripts.translation_obligations_postgres.constants import (
    CASES_PREFIX,
    DEFAULT_CATALOGUE,
    DEFAULT_DECLARED,
    DEFAULT_OUT,
    DEFAULT_RETIRED,
    DEFAULT_REVIEW,
)
from scripts.translation_obligations_postgres.types import Entry


def _check(*, out: Path, texts: dict[Path, str]) -> int:
    """Fail on a committed file the build writes otherwise, or does not write."""
    stale: list[str] = [
        path.as_posix()
        for path, text in texts.items()
        if not path.exists() or path.read_text() != text
    ]
    extra: list[str] = [path.as_posix() for path in sorted(out.glob("*.toml")) if path not in texts]
    for path in stale + extra:
        print(f"translation obligations: {path} differs from the build", file=sys.stderr)
    return 1 if stale or extra else 0


def run_build(argv: list[str] | None = None) -> int:
    """Write every family's obligations, or with --check fail when a committed file differs."""
    parser: argparse.ArgumentParser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--cases", type=Path, required=True, help="the published cases' root")
    parser.add_argument("--catalogue", type=Path, default=DEFAULT_CATALOGUE)
    parser.add_argument("--out", type=Path, default=DEFAULT_OUT)
    parser.add_argument("--declared", type=Path, default=DEFAULT_DECLARED)
    parser.add_argument("--review", type=Path, default=DEFAULT_REVIEW)
    parser.add_argument("--retired", type=Path, default=DEFAULT_RETIRED)
    parser.add_argument(
        "--hashes",
        type=Path,
        help="the list `sqlbabel pending --hashes` writes, naming every case's hash",
    )
    parser.add_argument(
        "--receipts", type=Path, help="the source engine's results, whose outcomes label the cases"
    )
    parser.add_argument(
        "--check", action="store_true", help="write nothing; fail when a committed file differs"
    )
    arguments: argparse.Namespace = parser.parse_args(argv)
    sources: dict[str, str] = source_outcomes(
        hashes=arguments.hashes, receipts=arguments.receipts, prefix=CASES_PREFIX
    )
    families: dict[str, list[Entry]] = family_entries(
        cases=arguments.cases,
        live=live_forms(catalogue=arguments.catalogue),
        set_aside=set_aside_statements(declared=arguments.declared, review=arguments.review),
        sources=sources,
    )
    retired: set[str] = retired_ids(retired=arguments.retired)
    texts: dict[Path, str] = {
        arguments.out / f"{family}.toml": family_text(
            family=family,
            entries=entries,
            sources=sources,
            history=(committed_rows(path=arguments.out / f"{family}.toml"), retired),
        )
        for family, entries in sorted(families.items())
    }
    if arguments.check:
        return _check(out=arguments.out, texts=texts)
    arguments.out.mkdir(parents=True, exist_ok=True)
    for path, text in texts.items():
        path.write_text(text)
        print(json.dumps({"file": path.as_posix(), "obligations": text.count("[[obligation]]")}))
    return 0
