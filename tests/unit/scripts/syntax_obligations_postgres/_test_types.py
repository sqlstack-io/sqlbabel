"""Test types for the PostgreSQL obligation build's typed fills."""

from __future__ import annotations

from dataclasses import dataclass


@dataclass(frozen=True)
class TypedFillTestCase:
    description: str
    grammar: str
    expected_fills: dict[str, str]


@dataclass(frozen=True)
class StyleFillTestCase:
    description: str
    typed: dict[str, str]
    placeholder: str
    expected_fill: str


@dataclass(frozen=True)
class EvidenceCheckTestCase:
    description: str
    edited: str
    old: str
    new: str
    stray: str
    expected_code: int


@dataclass(frozen=True)
class RepeatedItemTestCase:
    description: str
    catalogue: str
    expected_message: str
