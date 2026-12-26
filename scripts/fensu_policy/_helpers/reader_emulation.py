"""Which building blocks and helper-macro versions the reader records, and which are steps."""

from __future__ import annotations

from scripts.fensu_policy._helpers.layout_names import strip_comments_and_strings
from scripts.fensu_policy.constants import (
    BLOCK_RECORD,
    HELPER_MACRO_NAME,
    HELPER_MACRO_REGISTRY,
    STEP_BLOCK,
    STEP_DEFINITIONS,
)


def recorded_blocks(*, sources: dict[str, str]) -> frozenset[str]:
    """Return the constant each `building_block(...)` call in `sources` records."""
    names: set[str] = set()
    for source in sources.values():
        names.update(BLOCK_RECORD.findall(strip_comments_and_strings(source=source)))
    return frozenset(names)


def step_blocks(*, sources: dict[str, str]) -> frozenset[str]:
    """Return the block constant each registered step names in its `block:` field."""
    names: set[str] = set()
    for path, source in sources.items():
        if path.startswith(STEP_DEFINITIONS):
            names.update(STEP_BLOCK.findall(strip_comments_and_strings(source=source)))
    return frozenset(names)


def helper_macro_versions(*, sources: dict[str, str]) -> frozenset[str]:
    """Return the version constant each registered helper macro names in its `name:` field."""
    source: str = sources.get(HELPER_MACRO_REGISTRY, "")
    return frozenset(HELPER_MACRO_NAME.findall(strip_comments_and_strings(source=source)))
