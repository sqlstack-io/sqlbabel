"""What tells one dialect's hand receipts apart: its list, its engine, and how its cases run."""

from __future__ import annotations

from dataclasses import dataclass
from pathlib import Path


@dataclass(frozen=True)
class HandDialect:
    """A dialect whose hand statements are recorded outside its catalogue and scanned by `check`."""

    name: str
    title: str
    engine: str
    engine_version: str
    image_sha256: str | None
    list_path: Path
    review_path: Path
    case_prefix: str
    session: dict[str, str]
