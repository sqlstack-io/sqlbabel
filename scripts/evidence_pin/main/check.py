"""Evidence pin check entry point."""

from __future__ import annotations

import argparse
import sys
from pathlib import Path

from scripts.evidence_pin._helpers.content_hash import content_sha256
from scripts.evidence_pin._helpers.history import main_branch_problems, moved_pin_problems
from scripts.evidence_pin._helpers.pin_file import parsed_pins
from scripts.evidence_pin._helpers.snapshot import evidence_clone, pinned_snapshot
from scripts.evidence_pin.constants import PIN_FILE, SHORT_COMMIT
from scripts.evidence_pin.exceptions import PinFileError, SnapshotError
from scripts.evidence_pin.models import EvidencePins


def run_pin_check(argv: list[str] | None = None) -> int:
    """Check each dialect's pin: its shape and snapshot hash, its commit on main, and its moves."""
    parser: argparse.ArgumentParser = argparse.ArgumentParser(description=run_pin_check.__doc__)
    parser.add_argument("--base", help="the SQLBabel revision whose pins the current ones replace")
    parser.add_argument("--repository", type=Path, default=Path.cwd())
    arguments: argparse.Namespace = parser.parse_args(argv)
    repository: Path = arguments.repository.resolve()
    try:
        pins: EvidencePins = parsed_pins((repository / PIN_FILE).read_text(encoding="utf-8"))
    except (OSError, PinFileError) as error:
        return _failed([str(error)])
    problems: list[str] = _snapshot_problems(repository=repository, pins=pins)
    if problems:
        return _failed(problems)
    clone: Path = evidence_clone(repository)
    commits: list[str] = sorted({pin.commit for pin in pins.pins.values()})
    for commit in commits:
        problems.extend(main_branch_problems(clone=clone, commit=commit))
    if arguments.base is not None:
        problems.extend(
            moved_pin_problems(repository=repository, clone=clone, base=arguments.base, pins=pins)
        )
    if problems:
        return _failed(problems)
    shown: str = ", ".join(commit[:SHORT_COMMIT] for commit in commits)
    print(f"evidence pin: passed, {len(pins.pins)} dialects pinned at {shown}", file=sys.stderr)
    return 0


def _snapshot_problems(*, repository: Path, pins: EvidencePins) -> list[str]:
    """Why a pinned snapshot cannot be had or does not hash to its pin; each commit hashed once."""
    problems: list[str] = []
    hashes: dict[str, str] = {}
    for dialect, pin in sorted(pins.pins.items()):
        try:
            snapshot: Path = pinned_snapshot(repository=repository, dialect=dialect)
        except SnapshotError as error:
            problems.append(str(error))
            continue
        actual: str = hashes.get(pin.commit) or content_sha256(snapshot)
        hashes[pin.commit] = actual
        if actual != pin.content_sha256:
            problems.append(
                f"content hash mismatch in {snapshot}: {PIN_FILE}'s {dialect} pin expects "
                f"{pin.content_sha256}, but its files hash to {actual}"
            )
    return problems


def _failed(problems: list[str]) -> int:
    for problem in problems:
        print(f"evidence pin: {problem}", file=sys.stderr)
    return 1
