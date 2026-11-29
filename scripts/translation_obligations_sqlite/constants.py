"""Paths, kinds and texts of the SQLite translation obligation builder."""

from __future__ import annotations

from pathlib import Path

DEFAULT_CATALOGUE: Path = Path("coverage/syntax-sqlite/catalogue")
DEFAULT_OUT: Path = Path("coverage/translation-sqlite/obligations")
TRANSLATION_DIR: str = "translation"
CASES_PREFIX: str = "cases"
LIVE_STATUS: str = "catalogued"
KINDS: dict[str, tuple[str, str]] = {
    "type-combination": (
        "type_combination",
        "the arguments' storage classes read another way, or the result stored in another class",
    ),
    "null": (
        "null_argument",
        "a NULL argument returning a value, or raising where SQLite returns NULL",
    ),
}
READING: str = "the storage classes the generator gave the arguments the page names"
NO_INPUT: str = "no input"
HEADER: str = (
    "# Translation obligations of family {family}: per form, the generated cases' storage-class\n"
    "# combinations and NULL arguments, each met by its one case. Written by\n"
    "# scripts/build_translation_obligations_sqlite.py from the published cases' tags;\n"
    "# boundary cases are uncited. See README.md.\n"
)
