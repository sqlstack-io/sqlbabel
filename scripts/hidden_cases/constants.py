"""Where results are recorded, and the source a result depends on."""

from __future__ import annotations

HIDDEN_DIRECTORY: str = "coverage/forms/hidden"
RANDOM_ROWS: int = 60
NULL_IN: int = 12
ZERO_IN: int = 12
LIST_LENGTHS: tuple[int, ...] = (0, 1, 2, 3, 5, 12, 60)
LARGEST_EXPONENT: dict[int, tuple[int, ...]] = {32: (10, 60, 128), 64: (10, 60, 500, 1024)}

ATTEMPT: str = "attempt"
RESULT: str = "result"
PASSED: str = "passed"
FAILED: str = "failed"

NONE: str = "none recorded"
PENDING: str = "sealed, not judged"
STALE: str = "passed, but on other code"
UNAVAILABLE: str = "unknown without this repository's Git history"

FORM_CHECK: str = "sqlbabel-form-check"
SHOW_FORMS: str = "show-forms"
SHARED_SOURCES: tuple[str, ...] = (
    ".cargo",
    "Cargo.lock",
    "Cargo.toml",
    "rust-toolchain.toml",
    "coverage/forms/features",
    "scripts/form_progress",
    "scripts/form_requirements",
    "scripts/hidden_cases",
)

SEAL: str = "seal"
ASK: str = "ask"
JUDGE: str = "judge"
