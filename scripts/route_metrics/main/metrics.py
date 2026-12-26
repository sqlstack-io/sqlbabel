"""Print the efficiency metrics: credit, losses and step share, and frozen per-dialect code."""

from __future__ import annotations

import argparse
import json
from pathlib import Path

from scripts.route_metrics._helpers.metrics import (
    document,
    failures,
    frozen_lists,
    list_changes,
    render,
    writer_metrics,
)
from scripts.route_metrics.constants import WRITERS
from scripts.route_metrics.exceptions import MetricsInputError
from scripts.route_metrics.models import ListChange, ModeMetrics


def run_metrics(argv: list[str] | None = None) -> int:
    """Compare route reports `<writer>.json` in two directories; fail on any efficiency gate."""
    parser: argparse.ArgumentParser = argparse.ArgumentParser(description=run_metrics.__doc__)
    parser.add_argument("head_reports", type=Path, help="route reports of the change")
    parser.add_argument("--base-reports", type=Path, help="route reports of the base revision")
    parser.add_argument("--base", required=True, help="the revision the change merges into")
    parser.add_argument("--head", default="HEAD", help="the revision of the change")
    parser.add_argument("--repository", type=Path, default=Path.cwd())
    parser.add_argument("--json", action="store_true")
    arguments: argparse.Namespace = parser.parse_args(argv)
    writers: dict[str, dict[str, ModeMetrics]] = {}
    for writer in WRITERS:
        head: Path = arguments.head_reports / f"{writer}.json"
        if not head.is_file():
            continue
        base: Path | None = (
            arguments.base_reports / f"{writer}.json" if arguments.base_reports else None
        )
        writers[writer] = writer_metrics(
            base=json.loads(base.read_bytes()) if base and base.is_file() else None,
            head=json.loads(head.read_bytes()),
        )
    try:
        lists: dict[str, ListChange] = list_changes(
            base=frozen_lists(repository=arguments.repository, ref=arguments.base),
            head=frozen_lists(repository=arguments.repository, ref=arguments.head),
        )
    except MetricsInputError as error:
        parser.error(str(error))
    if arguments.json:
        print(json.dumps(document(writers=writers, lists=lists), sort_keys=True))
    else:
        print(render(writers=writers, lists=lists))
    return 1 if failures(writers=writers, lists=lists) else 0
