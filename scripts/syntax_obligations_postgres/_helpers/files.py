"""The generated files of a root, kept so a failed build leaves the root as it was."""

from __future__ import annotations

import os
import shutil
from pathlib import Path

from scripts.syntax_obligations_postgres.constants import (
    CASES_DIR,
    FAMILIES,
    OBLIGATIONS_DIR,
    RECEIPTS_DIR,
)


def snapshot(root: Path) -> dict[Path, bytes]:
    """The bytes of every generated file under obligations/ and cases/, at any depth."""
    kept: dict[Path, bytes] = {}
    for directory in (OBLIGATIONS_DIR, CASES_DIR):
        for path in sorted((root / directory).rglob("*")):
            if path.is_file():
                kept[path] = path.read_bytes()
    return kept


def restore(*, root: Path, kept: dict[Path, bytes]) -> None:
    """Put the generated files back as `snapshot` read them, removing new files and directories."""
    for path, data in kept.items():
        path.parent.mkdir(parents=True, exist_ok=True)
        staged: Path = path.with_name(f".{path.name}.restore")
        staged.write_bytes(data)
        os.replace(staged, path)
    for directory in (OBLIGATIONS_DIR, CASES_DIR):
        top: Path = root / directory
        for path in sorted(top.rglob("*"), reverse=True):
            if path.is_file() and path not in kept:
                path.unlink()
            elif path.is_dir() and not any(path.iterdir()):
                path.rmdir()


def merged_copy(*, root: Path, evidence: Path, into: Path) -> Path:
    """A writable copy of the root with the evidence's receipts and family cases in its place."""
    merged: Path = into / "root"
    shutil.copytree(root, merged)
    for name in (RECEIPTS_DIR, CASES_DIR):
        shutil.rmtree(merged / name, ignore_errors=True)
    if (evidence / RECEIPTS_DIR).is_dir():
        shutil.copytree(evidence / RECEIPTS_DIR, merged / RECEIPTS_DIR)
    (merged / CASES_DIR).mkdir()
    for family in FAMILIES:
        cases: Path = evidence / CASES_DIR / f"{family}.jsonl"
        if cases.exists():
            shutil.copyfile(cases, merged / CASES_DIR / cases.name)
    for path in merged.rglob("*"):
        path.chmod(path.stat().st_mode | 0o200)
    return merged


def stale_files(*, root: Path, evidence: Path, built: Path) -> list[Path]:
    """Committed obligations, and the evidence's cases, that differ from a build or none writes."""
    pairs: list[tuple[Path, Path]] = [(root, Path(OBLIGATIONS_DIR)), (evidence, Path(CASES_DIR))]
    stale: list[Path] = []
    for base, directory in pairs:
        written: set[Path] = {
            path.relative_to(built) for path in (built / directory).rglob("*") if path.is_file()
        }
        committed: set[Path] = {
            path.relative_to(base) for path in (base / directory).rglob("*") if path.is_file()
        }
        stale.extend(
            base / relative
            for relative in sorted(written | committed)
            if relative not in written
            or relative not in committed
            or (base / relative).read_bytes() != (built / relative).read_bytes()
        )
    return stale
