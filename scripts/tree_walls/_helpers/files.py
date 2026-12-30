"""Which files a walled crate holds, and what its source names."""

from __future__ import annotations

import re
from pathlib import Path

from scripts.tree_walls.constants import (
    CRATES_DIRECTORY,
    FORBIDDEN_SOURCE,
    LIBRARY_ROOT,
    MANIFEST,
    NAMED_PART,
    PROGRAM_FOLDER,
    PROGRAM_PATHS,
    READER_PREFIX,
    SOURCE_DIRECTORY,
    SOURCE_SUFFIX,
    TREE_CRATE,
    WRITER_PREFIX,
)
from scripts.tree_walls.models import WalledCrate


def file_problems(*, root: Path, crate: WalledCrate) -> list[str]:
    """Every file under the crate that is not plain source, and every forbidden name in the rest."""
    directory: Path = root / CRATES_DIRECTORY / crate.name
    if directory.is_symlink() or not (directory / LIBRARY_ROOT).is_file():
        return [f"{crate.name} is missing: {CRATES_DIRECTORY}/{crate.name}/{LIBRARY_ROOT}"]
    problems: list[str] = []
    for path in sorted(directory.rglob("*")):
        inside: str = path.relative_to(directory).as_posix()
        shown: str = path.relative_to(root).as_posix()
        if path.is_symlink():
            problems.append(f"{shown} is a link; a walled crate holds its own files")
        elif inside in PROGRAM_PATHS or inside.startswith(PROGRAM_FOLDER):
            problems.append(f"{shown} would build as its own program")
        elif path.is_dir() or inside == MANIFEST:
            continue
        elif not inside.startswith(f"{SOURCE_DIRECTORY}/") or path.suffix != SOURCE_SUFFIX:
            problems.append(f"{shown} is not Rust source under {SOURCE_DIRECTORY}/")
        else:
            source: str = path.read_text(encoding="utf-8")
            problems += [
                f"{shown}:{line}: {reason}"
                for line, reason in source_problems(source=source, crate=crate)
            ]
    return problems


def source_problems(*, source: str, crate: WalledCrate) -> list[tuple[int, str]]:
    """The lines of `source` that name something outside the crate's walls."""
    found: list[tuple[int, str]] = []
    for pattern, reason in FORBIDDEN_SOURCE:
        found += [
            (_line(source=source, position=match.start()), reason)
            for match in pattern.finditer(source)
        ]
    for name, parts in crate.parts.items():
        allowed: str = "|".join(
            r"\s*::\s*".join(part.split("::")) for part in sorted(parts, reverse=True)
        )
        outside: re.Pattern[str] = re.compile(NAMED_PART.format(crate=name, parts=allowed))
        found += [
            (
                _line(source=source, position=match.start()),
                f"write `{name}::` and one of {', '.join(sorted(parts))}; nothing else is open",
            )
            for match in outside.finditer(source)
        ]
    return sorted(found)


def unlisted_crates(*, root: Path, crates: tuple[WalledCrate, ...]) -> list[str]:
    """Folders named like a tree, reader or writer crate that no wall covers."""
    names: set[str] = {crate.name for crate in crates}
    return [
        f"{path.relative_to(root).as_posix()} is named like a walled crate but is not one"
        for path in sorted((root / CRATES_DIRECTORY).iterdir())
        if path.name.startswith((TREE_CRATE, READER_PREFIX, WRITER_PREFIX))
        and path.name not in names
    ]


def _line(*, source: str, position: int) -> int:
    return source.count("\n", 0, position) + 1
