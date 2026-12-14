"""Translation changes and inconsistent receipts."""

from dataclasses import dataclass


@dataclass(frozen=True)
class OutcomeTestCase:
    description: str
    outcome: str
    expected_count: int
    expected_percent: float


@dataclass(frozen=True)
class StaleTestCase:
    description: str
    outcome: str
    expected_message: str
