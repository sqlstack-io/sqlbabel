"""Undo what BigQuery's install() sets on the shared grammar-obligations modules after each test."""

from __future__ import annotations

from collections.abc import Iterator
from types import ModuleType
from typing import Any

import pytest

from scripts.grammar_obligations import constants as shared
from scripts.grammar_obligations._helpers import grammar as shared_grammar
from scripts.grammar_obligations._helpers import obligations

SHARED_MODULES: tuple[ModuleType, ...] = (shared, shared_grammar, obligations)


@pytest.fixture(autouse=True)
def shared_state() -> Iterator[None]:
    """Each shared module's names and FAMILY_STYLES' styles as they were before the test."""
    names: dict[ModuleType, dict[str, Any]] = {
        module: dict(vars(module)) for module in SHARED_MODULES
    }
    styles: dict[str, dict[str, Any]] = {
        family: dict(forms) for family, forms in shared.FAMILY_STYLES.items()
    }
    yield
    for module, saved in names.items():
        for name in set(vars(module)) - set(saved):
            delattr(module, name)
        for name, value in saved.items():
            setattr(module, name, value)
    shared.FAMILY_STYLES.clear()
    shared.FAMILY_STYLES.update(styles)
