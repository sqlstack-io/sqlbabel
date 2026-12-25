"""Models of the relation-name probe."""

from __future__ import annotations

from collections.abc import Callable
from dataclasses import dataclass

from scripts.relation_name_probe.constants import DOUBLE_QUOTES


@dataclass(frozen=True)
class Probe:
    """One engine's version, words to try, identifier quotes, and whether a statement parses."""

    engine: str
    version: str
    words: frozenset[str]
    fails_to_parse: Callable[[str], bool]
    bare: tuple[str, ...]
    qualified: tuple[str, ...]
    workers: int = 1
    quotes: tuple[str, str] = DOUBLE_QUOTES
