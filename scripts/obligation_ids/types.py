"""Type aliases of the stable obligation ids."""

from __future__ import annotations

from typing import Any

type Row = dict[str, Any]
type Key = tuple[str, str]
type History = tuple[list[Row], set[str]]
