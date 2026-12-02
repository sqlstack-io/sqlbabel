from dataclasses import dataclass

from scripts.postgres_receipts.types import Row


@dataclass(frozen=True)
class ReceiptProblemTestCase:
    description: str
    receipts: dict[str, Row]
    expected_problems: list[str]


@dataclass(frozen=True)
class ScanTestCase:
    description: str
    phase: str
    exit_code: int
    expected_problems: list[str]
    expected_figures: dict[str, tuple[int, int]]


@dataclass(frozen=True)
class EntryTestCase:
    description: str
    text: str
    expected_problem: str


@dataclass(frozen=True)
class SignedTestCase:
    description: str
    review_text: str
    read_name: str
    expected_signed: bool
