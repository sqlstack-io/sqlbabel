"""What the referee sent and observed for one case, and one run."""

from __future__ import annotations

from dataclasses import dataclass
from pathlib import Path


@dataclass(frozen=True)
class Failure:
    """One error the server answered with: its SQLSTATE and its primary message."""

    sqlstate: str
    message: str


@dataclass(frozen=True)
class Observation:
    """One case's phase, the SQLSTATE that decided it and what the parse-only check answered."""

    phase: str
    basis: str
    engine_code: str | None
    parse_only_code: str | None
    message: str | None
    parser_check: str
    raw_parser: str | None = None


@dataclass(frozen=True)
class Undecided:
    """A case the engine's answers do not place in a phase; it gets no receipt."""

    reason: str


@dataclass(frozen=True)
class Run:
    """One referee run: its id, its container and where it writes."""

    run_id: str
    container: str
    out: Path
    private: Path
    image: str
