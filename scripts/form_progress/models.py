"""Requirements, saved answers and what comes of comparing them with the code."""

from __future__ import annotations

from dataclasses import dataclass, field
from fractions import Fraction
from typing import Any

from scripts.form_progress.types import Answer, Operand, Row
from scripts.form_requirements.types import AnswerType, NumberType


@dataclass(frozen=True)
class Step:
    """One operation. `hides` is what can hide a zero divisor, `answer_type` the type if larger."""

    operation: str
    operands: tuple[Operand, ...]
    result: AnswerType | None
    settings: dict[str, Any] = field(hash=False)
    hides: str | None = None
    answer_type: AnswerType | None = None


@dataclass(frozen=True)
class Requirement:
    """One expression on one set of column types, and what it must be read as."""

    form: str
    warehouse: str
    features: tuple[str, ...]
    sql: str
    asks: Operand
    columns: dict[str, NumberType]
    constant_type: NumberType | None
    answer_type: AnswerType | None


@dataclass(frozen=True)
class NotCovered:
    """What a form's requirements leave out, each with its reason."""

    features: dict[str, str]
    columns: dict[str, str]


@dataclass(frozen=True)
class LeftOutExample:
    """SQL a form leaves out, which the reader must refuse, or SQL beside it that it must read."""

    claim: str
    warehouse: str
    sql: str
    columns: dict[str, NumberType]
    is_refused: bool


@dataclass(frozen=True)
class Worked:
    """An answer worked out by hand, and whether it or a number on the way is past its type."""

    number: Fraction | None
    too_large: bool


@dataclass(frozen=True)
class WorkedFloat:
    """An answer worked out by hand, its failures, and what its last digits hang on."""

    number: float | None
    errors: frozenset[str]
    past: bool
    too_large: bool
    base: float | None = None
    function: str | None = None
    steps_past: int | None = None
    steps: int = 0


@dataclass(frozen=True)
class Allowance:
    """How far an answer may be from the exact one: neighbouring 64-bit numbers, or a plain gap."""

    steps: int = 0
    gap: float = 0.0


@dataclass(frozen=True)
class SavedAnswers:
    """What one real warehouse answered for one expression, by its input row."""

    answers: dict[Row, Answer]
    answer_type: AnswerType | None
    under_null: str | None = None


@dataclass(frozen=True)
class AnswerFile:
    """Every saved answer of one warehouse for one form, by expression and columns."""

    saved: dict[tuple[str, tuple[tuple[str, NumberType], ...]], SavedAnswers]


@dataclass(frozen=True)
class Shown:
    """A reader's tree and each writer's SQL for one requirement, as the code makes them now."""

    tree: dict[str, Any] | None
    unread: str | None
    written: dict[str, dict[str, Any]]


@dataclass(frozen=True)
class Progress:
    """Each reader's and direction's counts, the longest SQL for another warehouse, and faults."""

    readers: dict[str, dict[str, int]]
    directions: dict[str, dict[str, int]]
    longest_sql: int
    problems: tuple[str, ...]
