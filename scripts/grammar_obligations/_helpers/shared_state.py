"""The shared modules a dialect's install() sets, restored when the dialect is done with them."""

from __future__ import annotations

from collections.abc import Generator
from contextlib import contextmanager
from types import ModuleType
from typing import Any

from scripts.grammar_obligations import constants as shared
from scripts.grammar_obligations._helpers import grammar, obligations


@contextmanager
def restored_shared_state() -> Generator[None]:
    """Each shared module's names and FAMILY_STYLES' styles, put back as they were on exit."""
    names: dict[ModuleType, dict[str, Any]] = {
        module: dict(vars(module)) for module in (shared, grammar, obligations)
    }
    styles: dict[str, dict[str, Any]] = {
        family: dict(forms) for family, forms in shared.FAMILY_STYLES.items()
    }
    try:
        yield
    finally:
        for module, saved in names.items():
            for name in set(vars(module)) - set(saved):
                delattr(module, name)
            for name, value in saved.items():
                setattr(module, name, value)
        shared.FAMILY_STYLES.clear()
        shared.FAMILY_STYLES.update(styles)
