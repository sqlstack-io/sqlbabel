"""Requirements, saved answers and what comes of comparing them with the code."""

from __future__ import annotations

from dataclasses import dataclass, field
from fractions import Fraction
from typing import Any

from scripts.form_progress.types import Answer, Operand, Row
from scripts.form_requirements.types import NumberType


@dataclass(frozen=True)
class Step:
    """One operation. `hides` is beside what it may not notice a divide by zero in an operand.

    `answer_type` is the warehouse's own type where that is larger than `result`.
    """

    operation: str
    operands: tuple[Operand, ...]
    result: NumberType | None
    settings: dict[str, Any] = field(hash=False)
    hides: str | None = None
    answer_type: NumberType | None = None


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
    answer_type: NumberType | None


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
    """A floating-point answer worked out by hand, how the source fails, and why others may."""

    number: float | None
    errors: frozenset[str]
    past: bool
    too_large: bool


@dataclass(frozen=True)
class SavedAnswers:
    """What one real warehouse answered for one expression, by its input row."""

    answers: dict[Row, Answer]
    answer_type: NumberType | None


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
    """The counts for every reader and direction, and everything that is wrong."""

    readers: dict[str, dict[str, int]]
    directions: dict[str, dict[str, int]]
    problems: tuple[str, ...]
