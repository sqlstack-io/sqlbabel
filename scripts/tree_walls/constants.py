"""The walled crates, and the only crates, files, manifest entries and paths each may use."""

from __future__ import annotations

import re

WAREHOUSES: tuple[str, ...] = (
    "snowflake",
    "databricks",
    "bigquery",
    "postgres",
    "clickhouse",
    "duckdb",
)
CRATES_DIRECTORY: str = "crates"
TREE_CRATE: str = "sqlbabel-tree"
READER_PREFIX: str = "sqlbabel-read-"
WRITER_PREFIX: str = "sqlbabel-write-"
READER_DEPENDENCIES: frozenset[str] = frozenset({TREE_CRATE, "sqlbabel-syntax", "sqlbabel-parse"})
FRONT_CRATE: str = "sqlbabel-write"
FRONT_DEPENDENCIES: frozenset[str] = frozenset(
    {TREE_CRATE, *(f"{WRITER_PREFIX}{warehouse}" for warehouse in WAREHOUSES)}
)
CHECK_CRATE: str = "sqlbabel-form-check"
CHECK_DIRECTORY: str = f"tools/{CHECK_CRATE}"
WALLED_NAMES: tuple[str, ...] = (TREE_CRATE, "sqlbabel-read", FRONT_CRATE)
PATTERN_CHARACTERS: frozenset[str] = frozenset("*?[")
WRITER_DEPENDENCIES: frozenset[str] = frozenset({TREE_CRATE})

PRODUCT_PREFIX: str = "sqlbabel"
PARSER_CRATES: frozenset[str] = frozenset(
    {"sqlbabel-syntax", "sqlbabel-parse", "sqlbabel-tokenize", "sqlbabel-derive"}
)
PARSER_PREFIX: str = "sqlbabel-syntax-"

MANIFEST: str = "Cargo.toml"
LOCK_FILE: str = "Cargo.lock"
SOURCE_KEY: str = "source"
SOURCE_DIRECTORY: str = "src"
LIBRARY_ROOT: str = "src/lib.rs"
SOURCE_SUFFIX: str = ".rs"
PROGRAM_PATHS: frozenset[str] = frozenset({"src/main.rs", "src/bin"})
PROGRAM_FOLDER: str = "src/bin/"
MANIFEST_TABLES: frozenset[str] = frozenset({"package", "dependencies", "lints"})
PACKAGE_KEYS: frozenset[str] = frozenset(
    {
        "name",
        "version",
        "description",
        "edition",
        "license",
        "repository",
        "homepage",
        "publish",
        "rust-version",
    }
)
DEPENDENCY_KEYS: frozenset[str] = frozenset({"workspace", "features"})
WORKSPACE_DEPENDENCY_KEYS: frozenset[str] = frozenset({"version", "path"})
REPLACING_TABLES: tuple[str, ...] = ("patch", "replace", "paths", "source")
CARGO_SETTINGS: tuple[str, ...] = (".cargo/config.toml", ".cargo/config")
CARGO_SETTINGS_KEYS: frozenset[str] = frozenset({"env"})
CARGO_ENVIRONMENT_KEYS: frozenset[str] = frozenset({"PYO3_PYTHON"})

_GAP: str = r"(?:\s|//[^\n]*\n|/\*.*?\*/)*"
FORBIDDEN_SOURCE: tuple[tuple[re.Pattern[str], str], ...] = (
    (re.compile(r"\binclude(?:_str|_bytes)?\b"), "`include` reads another file"),
    (re.compile(r"\b(?:option_)?env\b"), "`env` reads the build's environment"),
    (
        re.compile(rf"\bpath\b{_GAP}=(?![=>])(?!\s*\"[a-z_]+/[a-z_]+\.rs\")", re.DOTALL),
        "`path =` can load a file from another crate",
    ),
    (re.compile(r"\bmacro_rules\b"), "a macro can hide what the code does"),
    (re.compile(r"\bextern\b"), "`extern` links other code"),
    (re.compile(r"\bleak\b"), "`leak` turns SQL built at run time into fixed recipe text"),
)
_STANDARD: frozenset[str] = frozenset(
    {"borrow", "cmp", "collections", "error", "fmt", "iter", "mem", "num", "str"}
)
STANDARD_PARTS: dict[str, frozenset[str]] = dict.fromkeys(("std", "core", "alloc"), _STANDARD)
READER_PARTS: dict[str, frozenset[str]] = STANDARD_PARTS | {
    "sqlbabel_tree": frozenset({"operations", "tree"})
}
WRITER_PARTS: dict[str, frozenset[str]] = STANDARD_PARTS | {
    "sqlbabel_tree": frozenset({"operations", "writing::models"})
}
FRONT_PARTS: dict[str, frozenset[str]] = STANDARD_PARTS | {
    "sqlbabel_tree": frozenset({"operations", "tree", "writing"})
}
NAMED_PART: str = r"\b{crate}\b(?!\s*::\s*(?:{parts})\b)"
