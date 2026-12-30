"""What a warehouse is asked on, and what it answers."""

from __future__ import annotations

type Answer = str | dict[str, str] | None
type Row = tuple[str | None, ...]
