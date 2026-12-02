"""Where the dialect and shared rules are defined and issued, and how their codes are written."""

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
# The rules every dialect's profile can issue, from crates/sqlbabel-semantics/src/lineage/.
SHARED_DIRECTORY: str = "lineage"
SHARED_CODE: re.Pattern[str] = re.compile(r'"(E2[0-3]\d)"')
GENERATED_ENTRY: re.Pattern[str] = re.compile(
    r'    CodeEntry \{\n        code: "SBL0[34]\d\d",.*?\n    \},\n', re.S
)
MAP_HEAD: str = (
    "/// Each dialect, the finding code of a rule it registers and the registered code, from\n"
    "/// dialect_rules.toml.\n"
    "pub const DIALECT_RULE_CODES: &[(&str, &str, &str)] = &[\n"
)
CODES_END: str = "\n];\n"
WIDTH: int = 100
FIELD_INDENT: str = " " * 8
CONTINUATION_INDENT: str = " " * 12
RUSTFMT: tuple[str, ...] = ("rustfmt", "--edition", "2024", "--emit", "stdout")
