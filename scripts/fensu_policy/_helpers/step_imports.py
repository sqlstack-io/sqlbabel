"""Which sqlbabel-blocks modules expand a building block, and where writer code imports them."""

from __future__ import annotations

import re

from scripts.fensu_policy._helpers.dialect_features import strip_comments_and_strings
from scripts.fensu_policy.constants import (
    BLOCKS_CRATE,
    BLOCKS_CRATE_PATH,
    BLOCKS_MAIN_FOLDER,
    BUILDING_BLOCK_CALL,
    MAIN_MODULE_PARTS,
    RUST_SUFFIX,
    USE_STATEMENT,
)
from scripts.fensu_policy.models import SourceLine


def expansion_modules(*, sources: dict[str, str]) -> frozenset[str]:
    """Return each sqlbabel-blocks main module, as `family::main::name`, recording a block."""
    modules: set[str] = set()
    for path, source in sources.items():
        parts: tuple[str, ...] = tuple(path.removeprefix(BLOCKS_CRATE_PATH).strip("/").split("/"))
        if (
            len(parts) < MAIN_MODULE_PARTS
            or parts[-2] != BLOCKS_MAIN_FOLDER
            or not parts[-1].endswith(RUST_SUFFIX)
        ):
            continue
        if BUILDING_BLOCK_CALL in strip_comments_and_strings(source=source):
            modules.add("::".join((*parts[:-1], parts[-1].removesuffix(RUST_SUFFIX))))
    return frozenset(modules)


def expansion_import_lines(*, source: str, modules: frozenset[str]) -> tuple[SourceLine, ...]:
    """Return each line where `source` imports or names one of `modules` of sqlbabel-blocks."""
    code: str = strip_comments_and_strings(source=source)
    lines: list[str] = source.split("\n")
    found: dict[int, SourceLine] = {}
    for statement in USE_STATEMENT.finditer(code):
        text: str = re.sub(r"\s+", "", statement.group(1))
        if not text.lstrip(":").startswith(BLOCKS_CRATE):
            continue
        if any(_names(text=text, module=module) for module in modules):
            number: int = code.count("\n", 0, statement.start()) + 1
            found[number] = SourceLine(line=number, text=lines[number - 1].strip())
    return tuple(found[number] for number in sorted(found))


def _names(*, text: str, module: str) -> bool:
    """Whether a `use` path with whitespace removed reaches `module`, directly or inside a group."""
    family, *rest = module.split("::")
    tail: str = "::".join(rest)
    return bool(
        re.search(rf"(?:^|[:{{,]){re.escape(family)}::(?:\{{[^}}]*)?{re.escape(tail)}\b", text)
    )
