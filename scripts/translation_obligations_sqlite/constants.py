"""Paths, kinds and texts of the SQLite translation obligation builder."""

from __future__ import annotations

from pathlib import Path

DEFAULT_CATALOGUE: Path = Path("coverage/syntax-sqlite/catalogue")
DEFAULT_OUT: Path = Path("coverage/translation-sqlite/obligations")
DEFAULT_RETIRED: Path = Path("coverage/translation-sqlite/retired-obligations.toml")
TRANSLATION_DIR: str = "translation"
CASES_PREFIX: str = "cases"
LIVE_STATUS: str = "catalogued"
# The category of case files kept because evidence is append-only, which cite no obligation.
RETAINED_CATEGORY: str = "retained"
KINDS: dict[str, tuple[str, str]] = {
    "type-combination": (
        "type_combination",
        "the arguments' storage classes read another way, or the result stored in another class",
    ),
    "null": (
        "null_argument",
        "a NULL argument returning a value, or raising where SQLite returns NULL",
    ),
    "effect": (
        "effect",
        "a statement dropped or run otherwise: another outcome, affected-row count, "
        "error kind or state",
    ),
}
READING: str = "the storage classes the generator gave the arguments the page names"
READINGS: dict[str, str] = {
    "effect": "the statements and probes written by hand from the statement's page",
}
NO_INPUT: str = "no input"
HEADER: str = (
    "# Translation obligations of family {family}: per form, the generated cases' storage-class\n"
    "# combinations and NULL arguments, and the effect cases, each met by its one case. "
    "Written by\n"
    "# scripts/build_translation_obligations_sqlite.py from the published cases' tags;\n"
    "# boundary cases are uncited. See README.md.\n"
)
