"""Type aliases for syntax obligation tables."""

from __future__ import annotations

from typing import Any

type Row = dict[str, Any]
type Key = tuple[str, str, str, str, str]
type NodePath = tuple[Any, ...]
type Container = dict[Any, Any] | list[Any] | set[Any]
type ModuleState = tuple[dict[Any, dict[str, Any]], dict[int, tuple[Container, Container]]]
