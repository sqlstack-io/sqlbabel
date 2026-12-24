"""Protected change detection and approval entry point."""

from __future__ import annotations

import argparse
import json
import sys
import tomllib
from pathlib import Path

from scripts.protected_changes._helpers.approval import approved
from scripts.protected_changes._helpers.paths import changed_paths, protected
from scripts.protected_changes.constants import (
    APPROVAL_PREFIX,
    PATHS_KEY,
    PROTECTED_PATHS_FILE,
)


def run_protected_check(argv: list[str] | None = None) -> int:
    """List the protected files a branch changes; with comments, fail unless one approves head."""
    parser: argparse.ArgumentParser = argparse.ArgumentParser(
        description=run_protected_check.__doc__
    )
    parser.add_argument("--base", help="the revision the branch merges into")
    parser.add_argument(
        "--changed-files", type=Path, help="a file listing the changed paths, one per line"
    )
    parser.add_argument(
        "--comments", type=Path, help="the pull request's comment bodies, one JSON string per line"
    )
    parser.add_argument("--head", help="the pull request head's full SHA, with --comments")
    parser.add_argument("--repository", type=Path, default=Path.cwd())
    arguments: argparse.Namespace = parser.parse_args(argv)
    if (arguments.base is None) == (arguments.changed_files is None):
        parser.error("give exactly one of --base and --changed-files")
    if (arguments.comments is None) != (arguments.head is None):
        parser.error("--comments and --head go together")
    repository: Path = arguments.repository.resolve()
    listed: dict[str, list[str]] = tomllib.loads(
        (repository / PROTECTED_PATHS_FILE).read_text(encoding="utf-8")
    )
    changed: tuple[str, ...] = (
        changed_paths(repository=repository, base=arguments.base)
        if arguments.changed_files is None
        else tuple(
            line
            for line in arguments.changed_files.read_text(encoding="utf-8").splitlines()
            if line
        )
    )
    found: tuple[str, ...] = protected(changed=changed, patterns=tuple(listed[PATHS_KEY]))
    for path in found:
        print(path)
    print(f"protected changes: {len(found)} protected files changed", file=sys.stderr)
    if arguments.comments is None or not found:
        return 0
    comments: tuple[str, ...] = tuple(
        json.loads(line)
        for line in arguments.comments.read_text(encoding="utf-8").splitlines()
        if line
    )
    if approved(comments=comments, head=arguments.head):
        print(f"protected changes: approved at {arguments.head}", file=sys.stderr)
        return 0
    print(
        f"protected changes: no comment opens with '{APPROVAL_PREFIX}{arguments.head}'",
        file=sys.stderr,
    )
    return 1
