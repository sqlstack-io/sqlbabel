"""Where the dialect rules, E240 to E289, are defined and issued, and how they are written."""

from __future__ import annotations

import re
from pathlib import Path

RULES_FILE: Path = Path("crates/sqlbabel-diagnostics/src/diagnostics/dialect_rules.toml")
REGISTRY_FILE: Path = Path("crates/sqlbabel-diagnostics/src/diagnostics/constants.rs")
LOCK_FILE: Path = Path("crates/sqlbabel-diagnostics/src/diagnostics/codes.lock")
SEMANTICS_SOURCE: Path = Path("crates/sqlbabel-semantics/src")
DIALECTS: tuple[str, ...] = ("postgres", "sqlite")
TESTS_DIRECTORY: str = "tests"
TESTS_MODULE: str = "tests.rs"
RULE_CODE: re.Pattern[str] = re.compile(r'"(E2(?:4\d|[5-8]\d))"')
GENERATED_ENTRY: re.Pattern[str] = re.compile(
    r'    CodeEntry \{\n        code: "SBL0[34]\d\d",.*?\n    \},\n', re.S
)
MAP_HEAD: str = (
    "/// Each dialect rule's finding code and its registered code, from dialect_rules.toml.\n"
    "pub const DIALECT_RULE_CODES: &[(&str, &str)] = &[\n"
)
CODES_END: str = "\n];\n"
WIDTH: int = 100
FIELD_INDENT: str = " " * 8
CONTINUATION_INDENT: str = " " * 12
RUSTFMT: tuple[str, ...] = ("rustfmt", "--edition", "2024", "--emit", "stdout")
