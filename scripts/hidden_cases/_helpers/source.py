"""Which code a result is about."""

from __future__ import annotations

import hashlib
import subprocess
from pathlib import Path

from scripts.form_progress.constants import REQUIREMENTS_DIRECTORY, WAREHOUSES
from scripts.hidden_cases.constants import SHARED_SOURCES, WAREHOUSE_SOURCES
from scripts.hidden_cases.exceptions import HiddenCasesError


def head(root: Path) -> str:
    """The commit checked out, which must be all there is."""
    if _git(root=root, arguments=("status", "--porcelain")).strip():
        raise HiddenCasesError("commit or remove every change first")
    return _git(root=root, arguments=("rev-parse", "HEAD")).strip()


def source_digest(*, root: Path, form: str) -> str:
    """A hash of every file a form's trees, SQL, rows and comparisons come from, as committed."""
    paths: list[str] = [*SHARED_SOURCES, f"{REQUIREMENTS_DIRECTORY}/{form}.toml"]
    for warehouse in WAREHOUSES:
        paths += [pattern.format(warehouse) for pattern in WAREHOUSE_SOURCES]
    found: str = _git(root=root, arguments=("rev-parse", *(f"HEAD:{path}" for path in paths)))
    return hashlib.sha256(found.encode()).hexdigest()


def _git(*, root: Path, arguments: tuple[str, ...]) -> str:
    done: subprocess.CompletedProcess[str] = subprocess.run(
        ["git", *arguments], cwd=root, capture_output=True, text=True, check=False
    )
    if done.returncode:
        raise HiddenCasesError(done.stderr.strip())
    return done.stdout
