"""The scratch datasets of one effect case, made for it and dropped when it ends."""

from __future__ import annotations

import fcntl
from typing import IO

from scripts.bigquery_receipts.exceptions import StopRun
from scripts.bigquery_results._helpers.datasets import create, created_at, drop
from scripts.bigquery_results.constants import SCRATCH_DEFAULT, SCRATCH_LOCK
from scripts.bigquery_results.models import Engine


class Scratch:
    """`with Scratch(...)`: an effect case's datasets, absent before it and all dropped after it."""

    def __init__(self, *, engine: Engine, schemas: list[str]) -> None:
        self.engine: Engine = engine
        self.schemas: list[str] = schemas
        self.lock: IO[str] | None = None

    def __enter__(self) -> Scratch:
        self.lock = SCRATCH_LOCK.open("w")
        try:
            fcntl.flock(self.lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError:
            self._release()
            raise StopRun("another case holds the scratch lock") from None
        try:
            taken: list[str] = [
                name
                for name in self._names()
                if created_at(engine=self.engine, name=name) is not None
            ]
            if taken:
                raise StopRun(f"datasets already exist: {', '.join(taken)}")
        except BaseException:
            self._release()
            raise
        try:
            create(engine=self.engine, name=SCRATCH_DEFAULT)
        except BaseException:
            self.__exit__()
            raise
        return self

    def __exit__(self, *_: object) -> None:
        left: list[str] = []
        interrupted: BaseException | None = None
        for name in reversed(self._names()):
            try:
                drop(engine=self.engine, name=name)
            except Exception as error:
                left.append(f"{name} ({error})")
            except BaseException as error:
                left.append(f"{name} (interrupted)")
                interrupted = error
        self._release()
        if interrupted is not None:
            raise interrupted
        if left:
            raise StopRun(f"datasets left behind: {', '.join(left)}")

    def _names(self) -> list[str]:
        own: set[str] = {name for name in self.schemas if name.lower() != SCRATCH_DEFAULT}
        return [SCRATCH_DEFAULT, *sorted(own)]

    def _release(self) -> None:
        if self.lock is not None:
            fcntl.flock(self.lock, fcntl.LOCK_UN)
            self.lock.close()
            self.lock = None
