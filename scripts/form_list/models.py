"""The form list as read from its files."""

from __future__ import annotations

from dataclasses import dataclass


@dataclass(frozen=True)
class Form:
    """One thing SQL can do, however each warehouse spells it."""

    name: str
    group: str
    origin: str
    tested_on: str


@dataclass(frozen=True)
class Placement:
    """Where one warehouse's features belong, beside its catalogue's ids, retired and current."""

    catalogued: frozenset[str]
    current: frozenset[str]
    pages: frozenset[str]
    listed: dict[str, tuple[str, ...]]
    refused: dict[str, str]
    tested_on: dict[str, str]
    notes: frozenset[str]


@dataclass(frozen=True)
class FormList:
    """Every form and feature placement, with the approved totals they must add up to."""

    forms: tuple[Form, ...]
    groups: dict[str, int]
    refusals: frozenset[str]
    types_entry: str
    total_forms: int
    totals: dict[str, tuple[int, int]]
    spelled: tuple[str, ...]
    placements: dict[str, Placement]
