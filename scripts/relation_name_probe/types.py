"""Types of the relation-name probe."""

from __future__ import annotations

from typing import TypedDict


class Fixture(TypedDict):
    """One engine's recorded answers, as `reserves_name`'s tests read them."""

    engine: str
    version: str
    bare_statements: list[str]
    qualified_statements: list[str]
    refused: list[str]
    refused_qualified: list[str]
    accepted: list[str]
