"""Write, or check, the registry entries of the PostgreSQL and SQLite rule codes."""

from __future__ import annotations

import argparse
import sys
from pathlib import Path

from scripts.dialect_rule_codes._helpers.registry import (
    issued_rules,
    lock_text,
    message_problems,
    read_rules,
    registry_text,
    rule_problems,
    shared_rules,
    shared_text,
)
from scripts.dialect_rule_codes.constants import (
    LOCK_FILE,
    REGISTRY_FILE,
    RULES_FILE,
    SEMANTICS_SOURCE,
)
from scripts.dialect_rule_codes.models import DialectRule


def run_dialect_rule_codes(argv: list[str] | None = None) -> int:
    """Write each dialect rule's registry entry and lock line; --check fails where they differ."""
    parser: argparse.ArgumentParser = argparse.ArgumentParser(
        description=run_dialect_rule_codes.__doc__
    )
    _ = parser.add_argument(
        "--check", action="store_true", help="Write nothing; fail on a difference."
    )
    _ = parser.add_argument("--root", type=Path, default=Path.cwd(), help="The repository root.")
    arguments: argparse.Namespace = parser.parse_args(argv)
    root: Path = arguments.root
    rules: tuple[DialectRule, ...] = read_rules(path=root / RULES_FILE)
    shared: set[str] = shared_rules(source=root / SEMANTICS_SOURCE)
    problems: list[str] = rule_problems(
        rules=rules, issued=issued_rules(source=root / SEMANTICS_SOURCE), shared=shared
    ) + message_problems(
        rules=rules, shared=shared, text=shared_text(source=root / SEMANTICS_SOURCE)
    )
    registry: Path = root / REGISTRY_FILE
    lock: Path = root / LOCK_FILE
    wanted: dict[Path, str] = {
        registry: registry_text(source=registry.read_text(), rules=rules),
        lock: lock_text(lock=lock.read_text(), rules=rules),
    }
    for path, text in wanted.items():
        if path.read_text() == text:
            continue
        if arguments.check:
            problems.append(f"{path.relative_to(root)} differs from what {RULES_FILE} gives")
        else:
            path.write_text(text)
    for problem in problems:
        print(f"dialect rule codes: {problem}", file=sys.stderr)
    if problems and arguments.check:
        print("dialect rule codes: run `make dialect-rule-codes` and commit it", file=sys.stderr)
    return 1 if problems else 0
