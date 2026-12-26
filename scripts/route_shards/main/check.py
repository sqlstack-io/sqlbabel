"""Fail when a branch drops, edits or renames a route shard on main without retiring it."""

from __future__ import annotations

import argparse
import sys
from pathlib import Path

from scripts.route_shards._helpers.history import merge_base, problems


def run_shard_check(argv: list[str] | None = None) -> int:
    """Fail when a shard at the merge base with `--base` is gone without a retirement."""
    parser: argparse.ArgumentParser = argparse.ArgumentParser(description=run_shard_check.__doc__)
    parser.add_argument("--base", required=True, help="the revision the branch merges into")
    parser.add_argument("--repository", type=Path, default=Path.cwd())
    arguments: argparse.Namespace = parser.parse_args(argv)
    repository: Path = arguments.repository.resolve()
    common: str | None = merge_base(repository=repository, base=arguments.base)
    if common is None:
        print(f"route shards: no merge base with {arguments.base}", file=sys.stderr)
        return 2
    found: list[str] = problems(repository=repository, base=common)
    for line in found:
        print(line, file=sys.stderr)
    print(f"route shards: {len(found)} problems against {arguments.base}", file=sys.stderr)
    return 1 if found else 0
