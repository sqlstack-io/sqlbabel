"""The scratch datasets of one effect case, made for it and dropped when it ends."""

from __future__ import annotations

import fcntl
import time
from typing import IO

from scripts.bigquery_receipts.exceptions import StopRun
from scripts.bigquery_results._helpers.datasets import create, created_at, drop
from scripts.bigquery_results.constants import SCRATCH_DEFAULT, SCRATCH_LOCK
from scripts.bigquery_results.models import Engine


class Scratch:
    """`with Scratch(...)`: an effect case's datasets, absent before it and dropped after it."""

    def __init__(self, *, engine: Engine, schemas: list[str]) -> None:
        self.engine: Engine = engine
        self.schemas: list[str] = schemas
        self.created: list[str] = []
        self.looked: int = 0
        self.lock: IO[str] | None = None

    def __enter__(self) -> Scratch:
        self.lock = SCRATCH_LOCK.open("w")
        try:
            fcntl.flock(self.lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError:
            self._release()
            raise StopRun("another case holds the scratch lock") from None
        try:
            self.looked = int(time.time() * 1000)
            taken: list[str] = [
                name for name in self._names() if created_at(engine=self.engine, name=name)
            ]
            if taken:
                raise StopRun(f"datasets already exist: {', '.join(taken)}")
            create(engine=self.engine, name=SCRATCH_DEFAULT)
            self.created.append(SCRATCH_DEFAULT)
        except BaseException:
            self._release()
            raise
        return self

    def __exit__(self, *_: object) -> None:
        try:
            for name in self._names()[1:]:
                made: int | None = created_at(engine=self.engine, name=name)
                if made is not None and made >= self.looked:
                    self.created.append(name)
        finally:
            for name in reversed(self.created):
                drop(engine=self.engine, name=name)
            self._release()

    def _names(self) -> list[str]:
        own: set[str] = {name for name in self.schemas if name.lower() != SCRATCH_DEFAULT}
        return [SCRATCH_DEFAULT, *sorted(own)]

    def _release(self) -> None:
        if self.lock is not None:
            fcntl.flock(self.lock, fcntl.LOCK_UN)
            self.lock.close()
            self.lock = None
