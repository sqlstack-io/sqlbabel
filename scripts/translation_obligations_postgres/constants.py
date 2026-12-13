"""Paths, kinds and texts of the PostgreSQL translation obligation builder."""

from __future__ import annotations

from pathlib import Path

DEFAULT_CATALOGUE: Path = Path("coverage/syntax-postgres/catalogue")
DEFAULT_OUT: Path = Path("coverage/translation-postgres/obligations")
DEFAULT_RETIRED: Path = Path("coverage/translation-postgres/retired-obligations.toml")
DEFAULT_DECLARED: Path = Path("coverage/translation-postgres/declared-refusals.toml")
DEFAULT_REVIEW: Path = Path("coverage/translation-postgres/reviews/results.toml")
DECLARED_SUBJECT: str = "declared-refusal:"
TRANSLATION_DIR: str = "translation"
CASES_PREFIX: str = "cases"
LIVE_STATUS: str = "catalogued"
KINDS: dict[str, tuple[str, str]] = {
    "type-combination": (
        "type_combination",
        "the argument types read another way, or the result typed otherwise",
    ),
    "null": (
        "null_argument",
        "a NULL argument returning a value, or raising where PostgreSQL returns NULL",
    ),
    "error-parity": (
        "error_parity",
        "a value returned where PostgreSQL rejects the arguments, or another error kind",
    ),
    "effect": (
        "effect",
        "a statement dropped or run otherwise: another outcome, affected-row count or state",
    ),
}
READING: str = "the argument types the generator read from the function's page"
ERROR_PARITY_TAG: str = "error-parity"
HAND_WRITTEN_TAG: str = "hand-written"
ROWS: str = "rows"
ROWS_FILE: str = r"\.rows(?:-[a-z])?\.hand\.toml#"
TYPE_COMBINATION: str = "type_combination"
QUOTED_TOKEN: str = r"('(?:[^']|'')*'|\"(?:[^\"]|\"\")*\")"
ACCEPTED: tuple[str, str] = (
    "type_combination",
    "an error where PostgreSQL accepts the value, or the result typed otherwise",
)
READINGS: dict[str, str] = {
    "effect": "the statements and probes written by hand from the statement's page",
}
NO_INPUT: str = "no input"
HEADER: str = (
    "# Translation obligations of family {family}: per form, the generated cases' type\n"
    "# combinations, NULL arguments and error parity, and the effect cases, each met by its\n"
    "# one case, or a type combination whose case returned no rows also by the form's rows cases\n"
    "# of its types that run its own query, spacing compared only outside quotes. Written by\n"
    "# scripts/build_translation_obligations_postgres.py from the\n"
    "# published cases' tags; boundary cases and the statements a signed declared-refusal group\n"
    "# sets aside are uncited. See README.md.\n"
)
