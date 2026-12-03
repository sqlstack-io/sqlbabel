"""Type aliases for syntax obligation tables."""

from __future__ import annotations

from typing import Any

type Row = dict[str, Any]
type Key = tuple[str, str, str, str, str]
type NodePath = tuple[Any, ...]
