"""The paths that decide what a change replays and checks; README.md explains each list."""

from __future__ import annotations

FULL_REPLAY_PATHS: tuple[str, ...] = (
    "Cargo.lock",
    "rust-toolchain.toml",
    "uv.lock",
    ".cargo/config.toml",
    ".github/workflows/ci.yml",
    "crates/sqlbabel-compare/",
    "crates/sqlbabel-diagnostics/src/failures/",
    "crates/sqlbabel-diagnostics/src/provenance/",
    "crates/sqlbabel-diagnostics/src/snowflake/failures/",
    "crates/sqlbabel-evidence/",
    "crates/sqlbabel-policy/",
    "crates/sqlbabel/src/cli/_helpers/verify_command.rs",
    "python/src/sqlbabel/python_runtime/",
    "scripts/replay_scope/",
)
PIN_FILE: str = "evidence.toml"
REPLAY_INPUT_PATHS: tuple[str, ...] = (
    PIN_FILE,
    "Cargo.toml",
    "Makefile",
    "coverage/sql-size/",
    "coverage/translation/",
    "coverage/translation-bigquery/",
    "coverage/translation-clickhouse/",
    "coverage/translation-databricks/",
    "coverage/translation-duckdb/",
    "coverage/translation-postgres/",
    "coverage/translation-sqlite/",
    "scripts/check_sql_sizes.py",
    "scripts/sql_sizes/",
    "tools/sqlbabel-coverage-check/",
)
DOCUMENTATION_PATHS: tuple[str, ...] = ("website/", "docs/")
CHECKED_DOCUMENTATION_FILES: tuple[str, ...] = ("website/src/data/figures.json",)
SITE_PATHS: tuple[str, ...] = (
    "website/",
    ".github/workflows/website-build.yml",
    "rust-toolchain.toml",
)
SITE_MANIFEST: str = "website/wasm/Cargo.toml"
BINARY_PACKAGE: str = "sqlbabel"
BUILD_TABLES: tuple[str, ...] = ("dependencies", "build-dependencies")
PATH_KEY: str = "path"
DIRECTORY_SUFFIX: str = "/"
MARKDOWN_SUFFIX: str = ".md"
SCOPE_COMMAND: str = "scope"
DIGEST_COMMAND: str = "digest"
CHECK_COMMAND: str = "check"
