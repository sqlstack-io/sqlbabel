"""Models of the relation-name probe."""

from __future__ import annotations

from collections.abc import Callable
from dataclasses import dataclass


@dataclass(frozen=True)
class Probe:
    """One engine's version, the words to try, and whether a statement fails to parse there."""

    engine: str
    version: str
    words: frozenset[str]
    fails_to_parse: Callable[[str], bool]
    bare: tuple[str, ...]
    qualified: tuple[str, ...]
    workers: int = 1
