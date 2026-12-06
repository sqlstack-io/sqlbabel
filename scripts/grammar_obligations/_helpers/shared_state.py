"""The shared modules a dialect's install() sets, restored when the dialect is done with them."""

from __future__ import annotations

from collections.abc import Generator
from contextlib import contextmanager

from scripts.grammar_obligations.classes.shared_modules import SharedModules
from scripts.grammar_obligations.types import ModuleState

_PRISTINE: ModuleState = SharedModules.snapshot()


@contextmanager
def restored_shared_state() -> Generator[None]:
    """Whatever runs inside leaves the shared modules as it found them."""
    state: ModuleState = SharedModules.snapshot()
    try:
        yield
    finally:
        SharedModules.restore(state)


@contextmanager
def isolated_shared_state() -> Generator[None]:
    """The shared modules as they were imported, whatever ran before, and as found on exit."""
    with restored_shared_state():
        SharedModules.restore(_PRISTINE)
        yield
