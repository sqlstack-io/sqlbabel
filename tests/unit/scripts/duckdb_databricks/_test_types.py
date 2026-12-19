"""Databricks result transport cases."""

from dataclasses import dataclass


@dataclass(frozen=True)
class TransportTestCase:
    description: str
    kind: str
    expected_arrow: bool


@dataclass(frozen=True)
class FallbackTestCase:
    description: str
    kind: str
    expected_error: str
