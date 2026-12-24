"""Which changed paths a protected pattern covers, and which paths a branch changed."""

from __future__ import annotations

import subprocess
from fnmatch import fnmatchcase
from pathlib import Path


def protected(*, changed: tuple[str, ...], patterns: tuple[str, ...]) -> tuple[str, ...]:
    """Return each changed path some pattern matches, sorted; `*` matches across folders."""
    found: set[str] = set()
    for pattern in patterns:
        found.update(path for path in changed if fnmatchcase(path, pattern))
    return tuple(sorted(found))


def changed_paths(*, repository: Path, base: str) -> tuple[str, ...]:
    """Return every path changed since the merge base with `base`, a rename as both its names."""
    listed: subprocess.CompletedProcess[str] = subprocess.run(
        ["git", "diff", "--name-only", "--no-renames", f"{base}...HEAD"],
        cwd=repository,
        capture_output=True,
        text=True,
        check=True,
    )
    return tuple(line for line in listed.stdout.splitlines() if line)
