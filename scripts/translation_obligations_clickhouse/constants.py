"""Paths, kinds and texts of the ClickHouse translation obligation builder."""

from __future__ import annotations

from pathlib import Path

DEFAULT_CATALOGUE: Path = Path("coverage/syntax-clickhouse/catalogue")
DEFAULT_OUT: Path = Path("coverage/translation-clickhouse/obligations")
TRANSLATION_DIR: str = "translation"
CASES_PREFIX: str = "cases"
LIVE_STATUS: str = "catalogued"
KINDS: dict[str, tuple[str, str]] = {
    "type-combination": (
        "type_combination",
        "the arguments' types read another way, or the result computed in another type",
    ),
    "null": (
        "null_argument",
        "a NULL argument returning a value, or raising where ClickHouse returns NULL",
    ),
    "effect": (
        "effect",
        "a different statement outcome, affected-row count, error kind or state",
    ),
}
READING: str = "the argument types the function's page documents, as ClickHouse accepted them"
READINGS: dict[str, str] = {"effect": "the statements and state probes of the recorded case"}
NO_INPUT: str = "no input"
HEADER: str = (
    "# Translation obligations of family {family}: per form, the generated cases' type\n"
    "# combinations and NULL arguments, each met by its one case. Written by\n"
    "# scripts/build_translation_obligations_clickhouse.py from the published cases' tags;\n"
    "# boundary cases are uncited. See README.md.\n"
)
