"""Requirements, saved answers and what comes of comparing them with the code."""

from __future__ import annotations

from dataclasses import dataclass
from typing import Any

from scripts.form_progress.types import Answer, Operand, Row
from scripts.form_requirements.models import DecimalType


@dataclass(frozen=True)
class Requirement:
    """One expression on one set of column types, and the operation it must be read as."""

    form: str
    warehouse: str
    features: tuple[str, ...]
    sql: str
    operands: tuple[Operand, Operand]
    inner: DecimalType | None
    columns: dict[str, DecimalType]
    constant_type: DecimalType | None
    result: DecimalType | None
    answer_type: DecimalType | None
    rounding: str
    on_zero: str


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
