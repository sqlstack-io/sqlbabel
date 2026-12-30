"""Sealed cases, and what is recorded about them."""

from __future__ import annotations

from dataclasses import dataclass

from scripts.form_progress.models import Requirement
from scripts.form_progress.types import Row


@dataclass(frozen=True)
class Sealed:
    """Every hidden case with the exact rows it runs on, and the file's hash."""

    digest: str
    form: str
    requirements: tuple[Requirement, ...]
    rows: tuple[tuple[Row, ...], ...]


@dataclass(frozen=True)
class Code:
    """The commit a run is on, and a hash of the files its result depends on."""

    head: str
    source: str


@dataclass(frozen=True)
class Recorded:
    """One entry of a form's record: cases sealed before a run, or the result of judging them."""

    kind: str
    sealed: str
    head: str
    outcome: str
    made: str
    answers: str
    source: str
