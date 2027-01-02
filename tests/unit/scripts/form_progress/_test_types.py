"""Test types for form progress."""

from __future__ import annotations

from dataclasses import dataclass
from fractions import Fraction
from typing import Any

from scripts.form_progress.models import Requirement, Shown
from scripts.form_progress.types import Answer, Row
from scripts.form_requirements.types import NumberType


@dataclass(frozen=True)
class ReaderTestCase:
    description: str
    change: dict[str, Any]
    expected_outcome: str


@dataclass(frozen=True)
class DirectionTestCase:
    description: str
    own: dict[tuple[str | None, ...], Answer]
    theirs: dict[tuple[str | None, ...], Answer]
    differences: list[str]
    expected_outcome: str


@dataclass(frozen=True)
class AnswersTestCase:
    description: str
    own: Answer
    theirs: Answer
    differences: list[str]
    expected_outcome: str


@dataclass(frozen=True)
class NestedTestCase:
    description: str
    tree: dict[str, Any]
    expected_match: bool


@dataclass(frozen=True)
class OverflowTestCase:
    description: str
    row: tuple[str, str]
    answer: str | None
    differences: list[str]
    expected_outcome: str


@dataclass(frozen=True)
class BareFieldTestCase:
    description: str
    sql: str
    expected_is_found: bool


@dataclass(frozen=True)
class FeatureTestCase:
    description: str
    left_out: dict[str, str]
    expected_problems: list[str]


@dataclass(frozen=True)
class LeftOutTestCase:
    description: str
    claims: dict[str, str]
    shown: tuple[Shown, Shown]
    expected_problems: list[str]


@dataclass(frozen=True)
class ElsewhereTestCase:
    description: str
    row: tuple[str, str]
    theirs: Answer
    differences: list[str]
    expected_outcome: str


@dataclass(frozen=True)
class KeptAsTestCase:
    description: str
    kept_as: dict[str, NumberType] | None
    expected_outcome: str


@dataclass(frozen=True)
class FloatRowTestCase:
    description: str
    requirement: Requirement
    row: Row
    own: Answer
    theirs: Answer
    differences: list[str]
    expected_outcome: str
    target: str = "postgres"


@dataclass(frozen=True)
class KeptUnderNullTestCase:
    description: str
    sql: str
    under_null: str | None
    expected_problem: bool


@dataclass(frozen=True)
class OwnFloatTestCase:
    description: str
    requirement: Requirement
    row: Row
    own: Answer
    expected_match: bool


@dataclass(frozen=True)
class RootEndingTestCase:
    description: str
    ending: int
    expected_misses: int


@dataclass(frozen=True)
class RootPairTestCase:
    description: str
    own: Answer
    theirs: Answer
    differences: list[str]
    target: str
    expected_match: bool


@dataclass(frozen=True)
class MissedFailureTestCase:
    description: str
    requirement: Requirement
    row: Row
    own: Answer
    theirs: Answer
    expected_difference: str | None


@dataclass(frozen=True)
class SafeDivideTestCase:
    description: str
    on_zero: str
    row: Row
    expected_number: Fraction | None


@dataclass(frozen=True)
class TooLargeTestCase:
    description: str
    row: Row
    own: Answer
    theirs: Answer
    expected_match: bool


@dataclass(frozen=True)
class WholeDivideTestCase:
    description: str
    operation: str
    sign: str | None
    row: Row
    expected_number: Fraction


@dataclass(frozen=True)
class QuotientLimitTestCase:
    description: str
    target: str
    dividend: str
    expected_too_large: bool


@dataclass(frozen=True)
class QuotientRowTestCase:
    description: str
    expected_row: Row


@dataclass(frozen=True)
class ExtremeTestCase:
    description: str
    sql: str
    row: Row
    expected_number: Fraction | None
    expected_too_large: bool


@dataclass(frozen=True)
class FloatExtremeTestCase:
    description: str
    sql: str
    row: Row
    expected_answer: str


@dataclass(frozen=True)
class ExtremeRowTestCase:
    description: str
    sql: str
    expected_row: Row


@dataclass(frozen=True)
class LosingSideTestCase:
    description: str
    target: str
    losing: str
    expected_excused: bool


@dataclass(frozen=True)
class SquareRootTestCase:
    description: str
    sql: str
    number: str
    expected_answer: str
    expected_errors: frozenset[str]


@dataclass(frozen=True)
class NegativeRootTestCase:
    description: str
    number: str
    theirs: Answer
    expected_outcome: str


@dataclass(frozen=True)
class PowerTestCase:
    description: str
    sql: str
    row: Row
    expected_answer: str
    expected_errors: frozenset[str]


@dataclass(frozen=True)
class SameAnswerTestCase:
    description: str
    sql: str
    row: Row
    answer: Answer
    expected_outcome: str


@dataclass(frozen=True)
class PowerDigitsTestCase:
    description: str
    row: Row
    theirs: float
    target: str
    expected_outcome: str
    differences: tuple[str, ...] = ("last digits of a power",)


@dataclass(frozen=True)
class WrappedRoundTestCase:
    description: str
    past: str
    rounding: str
    row: Row
    expected_own: str


@dataclass(frozen=True)
class FailedRoundingTestCase:
    description: str
    past: str
    target: str
    operation: str
    scale: int
    row: Row
    own: Answer
    expected_outcome: str


@dataclass(frozen=True)
class AnsweredTestCase:
    description: str
    target: str
    sql: str
    row: Row
    theirs: Answer
    expected_answered: bool


@dataclass(frozen=True)
class FloatCheckTestCase:
    description: str
    sql: str
    row: Row
    own: Answer
    expected_true: bool


@dataclass(frozen=True)
class CheckedElsewhereTestCase:
    description: str
    sql: str
    own: Answer
    theirs: Answer
    expected_outcome: str


@dataclass(frozen=True)
class MathsGapTestCase:
    description: str
    number: str
    gap: float
    expected_verdict: str


@dataclass(frozen=True)
class MathsStepsTestCase:
    description: str
    sql: str
    number: str
    target: str
    expected_steps: int


@dataclass(frozen=True)
class LargestTestCase:
    description: str
    sql: str
    row: Row
    target: str
    differences: list[str]
    expected_allowed: bool


@dataclass(frozen=True)
class LargestPairTestCase:
    description: str
    pair: tuple[Answer, Answer]
    row: Row
    expected_verdict: str


@dataclass(frozen=True)
class PastTheTopTestCase:
    description: str
    target: str
    row: Row
    answer: Answer
    expected_verdict: str


@dataclass(frozen=True)
class OwnOverflowTestCase:
    description: str
    sql: str
    row: Row
    own: Answer
    theirs: Answer
    expected_verdict: str
    target: str = "duckdb"


@dataclass(frozen=True)
class SameLargestTestCase:
    description: str
    target: str
    differences: list[str]
    expected_verdict: str


@dataclass(frozen=True)
class DigitsTestCase:
    """What every warehouse must answer for one row where the answer is text."""

    description: str
    sql: str
    row: tuple[str | None, ...]
    expected_answer: str | dict[str, str] | None


@dataclass(frozen=True)
class AskedRowTestCase:
    """A row that must be among those an expression is tested on."""

    description: str
    sql: str
    expected_row: tuple[str | None, ...]


@dataclass(frozen=True)
class SeededOutcomeTestCase:
    description: str
    target: str
    sql: str | None
    answer: Answer
    expected_outcome: str
    saved: int = 2


@dataclass(frozen=True)
class SeededNumberTestCase:
    description: str
    function: str
    answer: Answer
    expected_number: bool


@dataclass(frozen=True)
class ListRowsTestCase:
    description: str
    requirement: Requirement
    expected_rows: set[Row]


@dataclass(frozen=True)
class WrittenDivisorTestCase:
    description: str
    first: str
    divisor: str
    expected_ends: str


@dataclass(frozen=True)
class BigintEndsTestCase:
    description: str
    requirement: Requirement
    bits: int
    ends: str
    expected_match: bool


@dataclass(frozen=True)
class ZeroSignTreeTestCase:
    description: str
    tree: dict[str, Any]
    warehouse: str
    expected_match: bool


@dataclass(frozen=True)
class ZeroSignPowerTestCase:
    description: str
    exponent: str
    expected_names: set[str]
