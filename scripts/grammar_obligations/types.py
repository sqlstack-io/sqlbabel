"""Type aliases for syntax obligation tables."""

from __future__ import annotations

from typing import TYPE_CHECKING, Any

if TYPE_CHECKING:
    from scripts.grammar_obligations.classes.renderer import Renderer
    from scripts.grammar_obligations.classes.walk import Walk

type Row = dict[str, Any]
type Key = tuple[str, str, str, str, str]
type NodePath = tuple[Any, ...]
type WalkClass = type[Walk]
type RendererClass = type[Renderer]
