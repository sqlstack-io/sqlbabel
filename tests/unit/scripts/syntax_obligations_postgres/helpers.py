"""A copy of the PostgreSQL root with its cases built and published apart, as evidence."""

from __future__ import annotations

import shutil
from pathlib import Path

from scripts.syntax_obligations_postgres.main.build import run_build

REPOSITORY: Path = Path(__file__).parents[4]
ROOT: Path = REPOSITORY / "coverage" / "syntax-postgres"


def root_with_evidence(directory: Path) -> tuple[Path, Path]:
    """A built copy of the root and an evidence directory holding the cases it wrote."""
    root: Path = directory / "root"
    shutil.copytree(ROOT, root)
    assert run_build(["--root", str(root), "--focus", str(root / "focus.toml")]) == 0
    evidence: Path = directory / "evidence"
    evidence.mkdir()
    shutil.move(root / "cases", evidence / "cases")
    return root, evidence
