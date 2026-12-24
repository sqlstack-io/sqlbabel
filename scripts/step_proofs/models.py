"""What one warehouse query of a step proof gave."""

from __future__ import annotations

from dataclasses import dataclass


@dataclass(frozen=True)
class Ran:
    """A query's result or error line, its run ID if any, and whether a cache answered it."""

    text: str
    id: str = ""
    cached: bool | None = None
