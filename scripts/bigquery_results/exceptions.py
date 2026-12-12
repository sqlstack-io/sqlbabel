"""The BigQuery result recorder's errors."""

from __future__ import annotations


class SkipCase(Exception):
    """A case the recorder leaves unrecorded, and the bytes it billed before leaving it."""

    def __init__(self, reason: str, billed: int) -> None:
        super().__init__(reason)
        self.billed: int = billed
