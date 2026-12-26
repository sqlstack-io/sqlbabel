"""What the translation efficiency metrics hold for one writer mode and one frozen list."""

from __future__ import annotations

from dataclasses import dataclass


@dataclass(frozen=True)
class ModeMetrics:
    """One writer's credit in one mode, against the base reports when there are any."""

    forms: int
    change: int | None
    lost: tuple[str, ...]
    mismatches: int
    stepped: int
    native: int


@dataclass(frozen=True)
class ListChange:
    """How one frozen Fensu list moved between the base and the change."""

    before: int
    after: int
    added: int
    lines_deleted: int
