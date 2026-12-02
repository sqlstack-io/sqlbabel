from dataclasses import dataclass

from scripts.postgres_receipts.types import Row


@dataclass(frozen=True)
class ReceiptProblemTestCase:
    description: str
    receipts: dict[str, Row]
    expected_problem: str


@dataclass(frozen=True)
class ScanTestCase:
    description: str
    phase: str
    exit_code: int
    expected_problem: str
    expected_figures: dict[str, tuple[int, int]]


@dataclass(frozen=True)
class EntryTestCase:
    description: str
    text: str
    expected_problem: str
