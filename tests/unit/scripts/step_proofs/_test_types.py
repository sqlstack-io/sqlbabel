"""Test types for step proof runs."""

from __future__ import annotations

from dataclasses import dataclass


@dataclass(frozen=True)
class NormalizedTestCase:
    description: str
    text: str
    expected_text: str


@dataclass(frozen=True)
class BigQueryRunTestCase:
    description: str
    pages: tuple[dict[str, object], ...]
    job: dict[str, object]
    expected_text: str
    expected_last_path_end: str


@dataclass(frozen=True)
class DatabricksRunTestCase:
    description: str
    rows: tuple[tuple[str | None, ...], ...]
    queries: tuple[str, ...]
    expected_engine: str
    expected_texts: tuple[str, ...]


@dataclass(frozen=True)
class RunStepProofTestCase:
    description: str
    results: tuple[str, ...]
    expected_files: dict[str, str]
    expected_exit: str
