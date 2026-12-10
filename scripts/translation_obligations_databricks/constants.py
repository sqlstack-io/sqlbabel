"""Paths, kinds and texts of the Databricks translation obligation builder."""

from __future__ import annotations

from pathlib import Path

DEFAULT_CATALOGUE: Path = Path("coverage/syntax-databricks/catalogue")
DEFAULT_OUT: Path = Path("coverage/translation-databricks/obligations")
DEFAULT_GRAMMAR: Path = Path("coverage/translation-databricks/grammar-obligations.toml")
DEFAULT_REVIEW: Path = Path("coverage/translation-databricks/reviews/results.toml")
DEFAULT_DECLARED: Path = Path("coverage/translation-databricks/declared-refusals.toml")
DEFAULT_POLICY: Path = Path("crates/sqlbabel-policy/policy-databricks.toml")
DEFAULT_RETIRED: Path = Path("coverage/translation-databricks/retired-obligations.toml")
DEFAULT_UNFITTED: Path = Path("coverage/translation-databricks/unfitted-cases.toml")
DECLARED_SUBJECT: str = "declared-refusal:"
LOUD: str = "loud"
TYPE_COMBINATION: str = "type_combination"
LOUD_NOTE: str = (
    "Its own case is set aside by a declared loud divergence; the form's cases running the same"
    " query over the same types that no declared group sets aside stand in."
)
SILENT_REASON: str = (
    "Unmet: the case probes a declared silent divergence; its type combination is met by {ids}."
)
GRAMMAR_SUBJECT: str = "grammar-obligations"
GRAMMAR_TAG: str = "grammar:"
GRAMMAR_IDENTITY: str = "grammar-alternative:"
GRAMMAR_FIELDS: tuple[str, ...] = ("form", "kind", "target", "note", "catches", "reading")
UNTAGGED_HELD: str = "no recorded case is tagged for it yet"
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
        "a NULL argument returning a value, or raising where Databricks returns NULL",
    ),
    "error-parity": (
        "error_parity",
        "a value returned where Databricks rejects the arguments, or another error kind",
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
# A hand-written rows case's file, recorded so a type combination whose own case raises returns rows.
ROWS_FILE: str = r"\.rows(?:-[a-z])?\.[a-z]+\.hand\.toml#"
ACCEPTED: tuple[str, str] = (
    "type_combination",
    "an error where Databricks accepts the value, or the result typed otherwise",
)
READINGS: dict[str, str] = {
    "effect": "the statements and probes written by hand from the statement's page",
}
NO_INPUT: str = "no input"
HEADER: str = (
    "# Translation obligations of family {family}: per form, the generated cases' type\n"
    "# combinations, NULL arguments and error parity, and the effect cases, each met by its\n"
    "# one case, or a set-aside type combination with a loud divergence by the form's other\n"
    "# cases of its types. Written by scripts/build_translation_obligations_databricks.py from\n"
    "# the published cases' tags; boundary cases are uncited. See README.md.\n"
)
