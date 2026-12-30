"""Where results are recorded, and the source a result depends on."""

from __future__ import annotations

HIDDEN_DIRECTORY: str = "coverage/forms/hidden"
RANDOM_ROWS: int = 60
NULL_IN: int = 12
ZERO_IN: int = 12

ATTEMPT: str = "attempt"
RESULT: str = "result"
PASSED: str = "passed"
FAILED: str = "failed"

NONE: str = "none recorded"
PENDING: str = "sealed, not judged"
STALE: str = "passed, but on other code"

SHARED_SOURCES: tuple[str, ...] = (
    "Cargo.lock",
    "coverage/forms/features",
    "crates/sqlbabel-parse/src",
    "crates/sqlbabel-syntax/src",
    "crates/sqlbabel-tree/src",
    "crates/sqlbabel-write/src",
    "scripts/form_progress",
    "scripts/form_requirements",
    "scripts/hidden_cases",
    "tools/sqlbabel-form-check/src",
)
WAREHOUSE_SOURCES: tuple[str, ...] = (
    "crates/sqlbabel-read-{}/src",
    "crates/sqlbabel-syntax-{}/src",
    "crates/sqlbabel-write-{}/src",
)

SEAL: str = "seal"
ASK: str = "ask"
JUDGE: str = "judge"
