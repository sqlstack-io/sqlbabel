"""Every dialect's obligation build checked in one process, forward then in reverse."""

from __future__ import annotations

import pytest

from tests.unit.scripts.grammar_obligations.helpers import builder_dialects, checks_in_one_process


@pytest.fixture(scope="module")
def one_process_checks() -> dict[str, list[str]]:
    """Each dialect's --check outcome after building every dialect forward, then in reverse."""
    forward: tuple[str, ...] = tuple(sorted(builder_dialects()))
    return checks_in_one_process((forward, forward[::-1]))
