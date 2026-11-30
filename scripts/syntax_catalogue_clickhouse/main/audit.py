"""Check the catalogue against ClickHouse's parser lists: every gap needs a reviewed reason."""

from __future__ import annotations

import argparse
import json
import sys
import tomllib
from pathlib import Path

from scripts.syntax_catalogue_clickhouse._helpers.audit import audit
from scripts.syntax_catalogue_clickhouse._helpers.fetch import pinned
from scripts.syntax_catalogue_clickhouse._helpers.review import (
    audit_summary,
    problems_of,
    source_hashes,
)
from scripts.syntax_catalogue_clickhouse.constants import AUDIT_FILE
from scripts.syntax_catalogue_clickhouse.models import AuditResult


def run_audit(argv: list[str] | None = None) -> int:
    """Print the audit's counts; exit 1 when anything is unreviewed or stale."""
    parser: argparse.ArgumentParser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--cache", type=Path, required=True)
    parser.add_argument("--root", type=Path, default=Path("coverage/syntax-clickhouse"))
    arguments: argparse.Namespace = parser.parse_args(argv)
    record, _ = pinned(arguments.cache)
    path: Path = arguments.root / AUDIT_FILE
    review: dict[str, object] = tomllib.loads(path.read_text()) if path.exists() else {}
    result: AuditResult = audit(cache=arguments.cache, root=arguments.root, record=record)
    problems: list[str] = problems_of(
        result=result, review=review, hashes=source_hashes(cache=arguments.cache, record=record)
    )
    print(json.dumps(audit_summary(result=result, problems=problems)))
    if problems:
        print("\n".join(problems), file=sys.stderr)
        return 1
    return 0
