"""Paths, kinds and texts of the BigQuery translation obligation builder."""

from __future__ import annotations

from pathlib import Path

DEFAULT_CATALOGUE: Path = Path("coverage/syntax-bigquery/catalogue")
DEFAULT_OUT: Path = Path("coverage/translation-bigquery/obligations")
DEFAULT_RETIRED: Path = Path("coverage/translation-bigquery/retired-obligations.toml")
TRANSLATION_DIR: str = "translation"
CASES_PREFIX: str = "cases"
LIVE_STATUS: str = "catalogued"
RETAINED_CATEGORY: str = "retained"
KINDS: dict[str, tuple[str, str]] = {
    "type-combination": (
        "type_combination",
        "the arguments' types coerced another way, or the result of another type",
    ),
    "null": (
        "null_argument",
        "a NULL argument returning a value, or raising where BigQuery returns NULL",
    ),
    "effect": (
        "effect",
        "a statement dropped or run otherwise: another outcome, affected-row count, "
        "error kind or state",
    ),
}
READING: str = "the types the generator gave the arguments the page names"
READINGS: dict[str, str] = {
    "effect": "the statements and probes written by hand from the statement's page",
}
NO_INPUT: str = "no input"
HEADER: str = (
    "# Translation obligations of family {family}: per form, the generated cases' type\n"
    "# combinations and NULL arguments, and the effect cases, each met by its one case. "
    "Written by\n"
    "# scripts/build_translation_obligations_bigquery.py from the published cases' tags;\n"
    "# boundary cases are uncited. See README.md.\n"
)
