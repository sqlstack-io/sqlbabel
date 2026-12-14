"""Paths, kinds and texts of the BigQuery translation obligation builder."""

from __future__ import annotations

from pathlib import Path

DEFAULT_CATALOGUE: Path = Path("coverage/syntax-bigquery/catalogue")
DEFAULT_OUT: Path = Path("coverage/translation-bigquery/obligations")
DEFAULT_RETIRED: Path = Path("coverage/translation-bigquery/retired-obligations.toml")
DEFAULT_DECLARED: Path = Path("coverage/translation-bigquery/declared-refusals.toml")
DEFAULT_REVIEW: Path = Path("coverage/translation-bigquery/reviews/results.toml")
DECLARED_SUBJECT: str = "declared-refusal:"
TRANSLATION_DIR: str = "translation"
CASES_PREFIX: str = "cases"
LIVE_STATUS: str = "catalogued"
TYPE_COMBINATION: str = "type_combination"
ERROR: str = "error"
ROWS: str = "rows"
KINDS: dict[str, tuple[str, str]] = {
    "type-combination": (
        TYPE_COMBINATION,
        "the argument types read another way, or the result typed otherwise",
    ),
    "null": (
        "null_argument",
        "a NULL argument returning a value, or raising where BigQuery returns NULL",
    ),
    "error-parity": (
        "error_parity",
        "a value returned where BigQuery rejects the arguments, or another error kind",
    ),
    "effect": (
        "effect",
        "a statement dropped or run otherwise: another outcome, affected-row count or state",
    ),
}
READING: str = "the argument types the generator read from the function's page"
READINGS: dict[str, str] = {
    "effect": "the statements and probes written by hand from the statement's page",
}
NO_INPUT: str = "no input"
HEADER: str = (
    "# Translation obligations of family {family}: per form, the generated cases' type\n"
    "# combinations, NULL arguments and error parity, and the effect cases. A type case that\n"
    "# raises also cites any recorded type cases returning rows for the same query and columns.\n"
    "# Written by scripts/build_translation_obligations_bigquery.py from the\n"
    "# published cases' tags; boundary cases and the statements a signed declared-refusal group\n"
    "# sets aside are uncited. See README.md.\n"
)
