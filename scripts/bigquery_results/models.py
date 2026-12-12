"""The project the recorders' jobs run in, and a finished job."""

from __future__ import annotations

import time
from collections.abc import Callable
from dataclasses import dataclass

from scripts.bigquery_receipts.models import EngineMessage
from scripts.bigquery_receipts.types import Transport


@dataclass(frozen=True)
class Engine:
    """Where the jobs run: the transport, the project, and a default dataset, if any."""

    transport: Transport
    project: str
    dataset: str | None = None
    sleep: Callable[[float], None] = time.sleep


@dataclass(frozen=True)
class Job:
    """A finished query job: its server-side ID, errors, statistics and the tables it read."""

    job_id: str
    errors: tuple[EngineMessage, ...]
    bytes_billed: int
    statement_type: str
    affected_rows: int | None
