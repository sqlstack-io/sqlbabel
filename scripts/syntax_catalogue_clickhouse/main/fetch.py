"""Fetch the pinned ClickHouse reference pages, parser sources and function rows into a cache."""

from __future__ import annotations

import argparse
import json
import shlex
import sys
from pathlib import Path

from scripts.syntax_catalogue_clickhouse._helpers.fetch import fetch, pinned
from scripts.syntax_catalogue_clickhouse._helpers.pages import pin_differences
from scripts.syntax_catalogue_clickhouse.types import Row


def run_fetch(argv: list[str] | None = None) -> int:
    """Fetch into an empty cache; with --root, exit 1 when the fetch differs from its pins."""
    parser: argparse.ArgumentParser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("cache", type=Path)
    parser.add_argument("--root", type=Path)
    parser.add_argument(
        "--docker",
        default="docker",
        help="the command that runs docker, such as 'sudo -n docker' (default: docker)",
    )
    arguments: argparse.Namespace = parser.parse_args(argv)
    cache: Path = fetch(cache=arguments.cache, docker=shlex.split(arguments.docker))
    print(cache)
    if arguments.root is None:
        return 0
    record, _ = pinned(cache)
    found: list[str] = pin_differences(cache=cache, root=arguments.root, record=record)
    summary: Row = {"differences_from_pins": len(found)}
    print(json.dumps(summary))
    if found:
        print("\n".join(found), file=sys.stderr)
        return 1
    return 0
