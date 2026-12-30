"""The record of every attempt, which only grows."""

from __future__ import annotations

import tomllib
from pathlib import Path
from typing import Any

from scripts.hidden_cases.constants import HIDDEN_DIRECTORY
from scripts.hidden_cases.models import Recorded


def read_record(*, root: Path, form: str) -> tuple[Recorded, ...]:
    """Every entry, oldest first."""
    path: Path = _path(root=root, form=form)
    if not path.is_file():
        return ()
    entries: list[dict[str, Any]] = tomllib.loads(path.read_text(encoding="utf-8"))["entry"]
    return tuple(
        Recorded(
            kind=entry["kind"],
            sealed=entry["sealed"],
            head=entry["head"],
            outcome=entry.get("outcome", ""),
            made=entry.get("made", ""),
            answers=entry.get("answers", ""),
            source=entry.get("source", ""),
        )
        for entry in entries
    )


def append_entry(*, root: Path, form: str, lines: dict[str, str]) -> None:
    """One more entry at the end. Each value is already TOML."""
    path: Path = _path(root=root, form=form)
    path.parent.mkdir(parents=True, exist_ok=True)
    before: str = path.read_text(encoding="utf-8") + "\n" if path.is_file() else ""
    entry: str = "".join(f"{key} = {value}\n" for key, value in lines.items())
    path.write_text(f"{before}[[entry]]\n{entry}", encoding="utf-8")


def _path(*, root: Path, form: str) -> Path:
    return root / HIDDEN_DIRECTORY / f"{form}.toml"
