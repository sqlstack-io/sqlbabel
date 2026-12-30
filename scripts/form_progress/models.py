"""Requirements, saved answers and what comes of comparing them with the code."""

from __future__ import annotations

from dataclasses import dataclass, field
from fractions import Fraction
from typing import Any

from scripts.form_progress.types import Answer, Operand, Row
from scripts.form_requirements.models import DecimalType


@dataclass(frozen=True)
class Step:
    """One operation. An operand is a column, a constant or a step of its own."""

    operation: str
    operands: tuple[Operand, ...]
    result: DecimalType | None
    settings: dict[str, str] = field(hash=False)


@dataclass(frozen=True)
class Requirement:
    """One expression on one set of column types, and what it must be read as."""

    form: str
    warehouse: str
    features: tuple[str, ...]
    sql: str
    asks: Operand
    columns: dict[str, DecimalType]
    constant_type: DecimalType | None
    answer_type: DecimalType | None


@dataclass(frozen=True)
class NotCovered:
    """What a form's requirements leave out, each with its reason."""

    features: dict[str, str]
    columns: dict[str, str]


@dataclass(frozen=True)
class Worked:
    """An answer worked out by hand, and whether it or a number on the way is past its type."""

    number: Fraction | None
    too_large: bool


@dataclass(frozen=True)
class SavedAnswers:
    """What one real warehouse answered for one expression, by its input row."""

    answers: dict[Row, Answer]
    answer_type: DecimalType | None


@dataclass(frozen=True)
class AnswerFile:
    """Every saved answer of one warehouse for one form, by expression and columns."""

    saved: dict[tuple[str, tuple[tuple[str, DecimalType], ...]], SavedAnswers]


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
