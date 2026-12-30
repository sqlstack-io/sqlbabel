"""Which code a result is about."""

from __future__ import annotations

import hashlib
from pathlib import Path

from scripts.form_progress.constants import REQUIREMENTS_DIRECTORY
from scripts.hidden_cases._helpers.build import built_from
from scripts.hidden_cases._helpers.command import output_of
from scripts.hidden_cases.constants import HIDDEN_DIRECTORY, SHARED_SOURCES
from scripts.hidden_cases.exceptions import HiddenCasesError


def head(root: Path) -> str:
    """The commit checked out. Nothing but the record of hidden cases may differ from it."""
    others: tuple[str, ...] = ("status", "--porcelain", "--", ".", f":!{HIDDEN_DIRECTORY}")
    if output_of(root=root, command=("git", *others)).strip():
        raise HiddenCasesError("commit or remove every change first")
    return output_of(root=root, command=("git", "rev-parse", "HEAD")).strip()


def source_digest(*, root: Path, form: str) -> str:
    """A hash of every file a form's trees, SQL, rows and comparisons come from, as committed."""
    lines: list[str] = []
    for path in (*SHARED_SOURCES, f"{REQUIREMENTS_DIRECTORY}/{form}.toml", *built_from(root)):
        held: str = output_of(root=root, command=("git", "rev-parse", f"HEAD:{path}"))
        lines.append(f"{path} {held}")
    return hashlib.sha256("".join(lines).encode()).hexdigest()
