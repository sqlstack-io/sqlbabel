"""What the referee sent and observed for one case, and one run."""

from __future__ import annotations

from dataclasses import dataclass
from pathlib import Path


@dataclass(frozen=True)
class Reply:
    """One HTTP request's answer: whether it ran, and the error code and message when it did not."""

    ok: bool
    code: int | None
    message: str
    timed_out: bool = False
    query_id: str = ""


@dataclass(frozen=True)
class Logged:
    """The query_log row of an execution: how it ended, its exception code and its AST's kind."""

    log_type: str
    exception_code: int
    query_kind: str


@dataclass(frozen=True)
class Observation:
    """One case's phase, the code that decided it and whether the parse-only probe refused it."""

    phase: str
    basis: str
    engine_code: str | None
    parse_only_code: str | None
    message: str | None
    query_id: str = ""


@dataclass(frozen=True)
class Undecided:
    """A case the engine's evidence does not place in a phase; it gets no receipt."""

    reason: str


@dataclass(frozen=True)
class Run:
    """One referee run: its id, the stem of its case databases and where it writes."""

    run_id: str
    database_stem: str
    container: str
    out: Path
    private: Path
    seed: int | None = None
