"""Failures of project Python functions at the boundary between Python and SQL."""

from __future__ import annotations

from sqlbabel.python_runtime.constants import CROSSING_DIVERGENCE


class CrossingError(ValueError):
    """A value whose crossing between Python and SQL no recording shows."""

    def __init__(self, detail: str) -> None:
        super().__init__(f"'{CROSSING_DIVERGENCE}: {detail}'")


class RuntimeSetupError(ValueError):
    """A function the runtime cannot register: an unknown ABI or another duckdb release."""
