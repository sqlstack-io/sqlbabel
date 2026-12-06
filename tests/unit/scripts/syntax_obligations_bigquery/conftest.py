"""Undo what BigQuery's install() sets on the shared grammar-obligations modules after each test."""

from __future__ import annotations

from collections.abc import Generator

import pytest

from scripts.grammar_obligations._helpers.shared_state import restored_shared_state


@pytest.fixture(autouse=True)
def shared_state() -> Generator[None]:
    """The shared modules as they were before the test, for tests that call install() directly."""
    with restored_shared_state():
        yield
