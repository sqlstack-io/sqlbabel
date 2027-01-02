"""Test types for the required values."""

from __future__ import annotations

from dataclasses import dataclass

from scripts.form_requirements.models import DecimalType, FloatType, NestedDivide, WholeType


@dataclass(frozen=True)
class DivideCasesTestCase:
    description: str
    dividend: DecimalType
    divisor: DecimalType
    result: DecimalType | None
    expected_count: int
    expected_pairs: tuple[tuple[str, str | None, str | None], ...]


@dataclass(frozen=True)
class InnerRoundingTestCase:
    description: str
    nested: NestedDivide
    expected_pairs: tuple[tuple[str, str], ...]


@dataclass(frozen=True)
class StepPairsTestCase:
    description: str
    left: DecimalType
    right: DecimalType
    result: DecimalType
    expected_pairs: set[tuple[int, int]]


@dataclass(frozen=True)
class StorageEdgesTestCase:
    description: str
    operator: str
    left: DecimalType
    right: DecimalType
    result: DecimalType
    expected_pairs: set[tuple[int, int]]


@dataclass(frozen=True)
class WholePairsTestCase:
    description: str
    operator: str
    left: WholeType
    right: WholeType
    result: WholeType
    written: tuple[int | None, int | None]
    expected_pairs: set[tuple[int, int]]


@dataclass(frozen=True)
class WrittenTestCase:
    description: str
    written: tuple[int | None, int | None]
    expected_side: int


@dataclass(frozen=True)
class WholeRoundingTestCase:
    description: str
    kind: WholeType
    digits: int
    expected_numbers: set[int]


@dataclass(frozen=True)
class RoundedDecimalsTestCase:
    description: str
    value: float
    decimals: int
    rule: str
    expected_number: str
    rounding: str = "half away from zero"


@dataclass(frozen=True)
class FloatRoundingTestCase:
    description: str
    kind: FloatType
    expected_numbers: set[str]


@dataclass(frozen=True)
class FloatRoundedPairTestCase:
    description: str
    operator: str
    kind: DecimalType | FloatType
    expected_pairs: set[tuple[str, str]]


@dataclass(frozen=True)
class ExtremesTestCase:
    description: str
    kind: WholeType
    beside: tuple[DecimalType, ...]
    expected_values: set[str | None]


@dataclass(frozen=True)
class FloatResultTestCase:
    description: str
    operator: str
    left: float
    right: float
    kind: FloatType
    expected_number: str
    expected_past: bool


@dataclass(frozen=True)
class HalfwayTestCase:
    description: str
    digits: int
    decimals: int
    rule: str
    other_rule: str
    expected_same: bool


@dataclass(frozen=True)
class RoundingStepsTestCase:
    description: str
    kind: DecimalType
    digits: int
    expected_steps: set[int]


@dataclass(frozen=True)
class SignedRoundingTestCase:
    description: str
    rounding: str
    expected_answers: tuple[int, ...]


@dataclass(frozen=True)
class RoundedQuotientTestCase:
    description: str
    kind: DecimalType
    expected_pairs: set[tuple[int, int]]


@dataclass(frozen=True)
class ListLengthTestCase:
    description: str
    of: str
    numbers: list[float]
    expected_number: str
    expected_past: bool


@dataclass(frozen=True)
class ListProductTestCase:
    description: str
    numbers: list[float]
    expected_number: str
    expected_past: bool


@dataclass(frozen=True)
class ListStepsTestCase:
    description: str
    of: str
    numbers: list[float]
    expected_steps: int


@dataclass(frozen=True)
class HalvesTestCase:
    description: str
    decimals: int
    kind: FloatType
    expected_numbers: set[str]


@dataclass(frozen=True)
class CutsTestCase:
    description: str
    value: float
    decimals: int
    rule: str
    expected_number: float
    expected_elsewhere: float


@dataclass(frozen=True)
class RoundedProductsTestCase:
    description: str
    operator: str
    constant: str
    expected_numbers: set[str]
