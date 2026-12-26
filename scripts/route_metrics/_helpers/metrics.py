"""Compare two sets of route reports and two revisions' frozen per-dialect lists."""

from __future__ import annotations

import dataclasses
import subprocess
import tomllib
from pathlib import Path

from scripts.route_metrics.constants import (
    FENSU_FILE,
    FROZEN_LISTS,
    MODES,
    NATIVE,
    RULE_OPTIONS,
    STEPPED,
)
from scripts.route_metrics.exceptions import MetricsInputError
from scripts.route_metrics.models import ListChange, ModeMetrics
from scripts.route_metrics.types import Report


def writer_metrics(*, base: Report | None, head: Report) -> dict[str, ModeMetrics]:
    """One writer's credit per mode, the forms it lost, and how its credit is carried."""
    result: dict[str, ModeMetrics] = {}
    for mode in MODES:
        summary: Report = head["summary"][mode]
        forms: set[str] = set(head[mode]["candidates"])
        before: set[str] = set(base[mode]["candidates"]) if base else set()
        credit: dict[str, int] = summary.get("credit", {})
        result[mode] = ModeMetrics(
            forms=len(forms),
            change=len(forms) - len(before) if base else None,
            lost=tuple(sorted(before - forms)),
            mismatches=summary["mismatches"],
            stepped=credit.get(STEPPED, 0),
            native=credit.get(NATIVE, 0),
        )
    return result


def _git(*, repository: Path, arguments: tuple[str, ...]) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        ("git", "-C", str(repository), *arguments), capture_output=True, text=True, check=False
    )


def frozen_lists(*, repository: Path, ref: str) -> dict[str, dict[str, int]]:
    """Each frozen list at `ref`: its entries, with the line count of each entry that is a file."""
    shown: subprocess.CompletedProcess[str] = _git(
        repository=repository, arguments=("show", f"{ref}:{FENSU_FILE}")
    )
    if shown.returncode != 0:
        raise MetricsInputError(f"cannot read {FENSU_FILE} at {ref}: {shown.stderr.strip()}")
    options: Report = tomllib.loads(shown.stdout)
    for key in RULE_OPTIONS:
        options = options.get(key, {})
    result: dict[str, dict[str, int]] = {}
    for rule, option, files in FROZEN_LISTS:
        entries: list[str] = options.get(rule, {}).get(option, [])
        result[option] = {
            entry: _lines(repository=repository, ref=ref, path=entry) if files else 0
            for entry in entries
        }
    return result


def _lines(*, repository: Path, ref: str, path: str) -> int:
    shown: subprocess.CompletedProcess[str] = _git(
        repository=repository, arguments=("show", f"{ref}:{path}")
    )
    return len(shown.stdout.splitlines()) if shown.returncode == 0 else 0


def list_changes(
    *, base: dict[str, dict[str, int]], head: dict[str, dict[str, int]]
) -> dict[str, ListChange]:
    """Per frozen list: entries before and after, entries added, and lines its files lost."""
    return {
        option: ListChange(
            before=len(base.get(option, {})),
            after=len(entries),
            added=len(set(entries) - set(base.get(option, {}))),
            lines_deleted=sum(base.get(option, {}).values()) - sum(entries.values()),
        )
        for option, entries in head.items()
    }


def failures(*, writers: dict[str, dict[str, ModeMetrics]], lists: dict[str, ListChange]) -> int:
    """How many efficiency gates fail: lost forms, mismatches, entries added to a frozen list."""
    count: int = sum(bool(change.added) for change in lists.values())
    for item in writers.values():
        count += sum(bool(metrics.lost) + bool(metrics.mismatches) for metrics in item.values())
    return count


def render(*, writers: dict[str, dict[str, ModeMetrics]], lists: dict[str, ListChange]) -> str:
    """The efficiency block for a pull request body."""
    lines: list[str] = [
        "| Writer | Default | Allowed | Lost | Mismatches | Through steps | Native |",
        "| --- | --- | --- | --- | --- | --- | --- |",
    ]
    for writer, item in writers.items():
        default: ModeMetrics = item["default"]
        allowed: ModeMetrics = item["allowed"]
        lines.append(
            f"| {writer} | {_count(default)} | {_count(allowed)}"
            f" | {len(default.lost)}/{len(allowed.lost)}"
            f" | {default.mismatches}/{allowed.mismatches}"
            f" | {_share(count=default.stepped, forms=default.forms)}"
            f" | {_share(count=default.native, forms=default.forms)} |"
        )
    lines.append("")
    for option, change in lists.items():
        lines.append(
            f"- {option}: {change.before} → {change.after}, {change.added} added"
            + _lines_change(change.lines_deleted)
        )
    return "\n".join(lines)


def document(
    *, writers: dict[str, dict[str, ModeMetrics]], lists: dict[str, ListChange]
) -> dict[str, object]:
    """The metrics as one JSON document."""
    shown: dict[str, dict[str, object]] = {}
    for writer, item in writers.items():
        shown[writer] = {mode: dataclasses.asdict(metrics) for mode, metrics in item.items()}
    changes: dict[str, object] = {option: dataclasses.asdict(c) for option, c in lists.items()}
    return {"writers": shown, "frozen_lists": changes}


def _lines_change(deleted: int) -> str:
    if deleted > 0:
        return f", {deleted} lines deleted"
    return f", {-deleted} lines added" if deleted else ""


def _count(item: ModeMetrics) -> str:
    return f"{item.forms}" + ("" if item.change is None else f" ({item.change:+d})")


def _share(*, count: int, forms: int) -> str:
    return f"{count} ({100 * count / forms if forms else 0.0:.1f}%)"
