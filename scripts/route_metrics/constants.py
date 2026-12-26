"""Which route reports and Fensu lists the translation efficiency metrics read."""

from __future__ import annotations

WRITERS: tuple[str, ...] = ("databricks", "bigquery", "clickhouse")
MODES: tuple[str, ...] = ("default", "allowed")
FENSU_FILE: str = "fensu.toml"
RULE_OPTIONS: tuple[str, ...] = ("targets", "rust", "rule_options")
FROZEN_LISTS: tuple[tuple[str, str, bool], ...] = (
    ("XSQ010", "step_shims", True),
    ("XSQ011", "formula_matchers", True),
    ("XSQ012", "unregistered_blocks", False),
    ("XSQ012", "helper_macro_versions", False),
)
STEPPED: str = "stepped"
NATIVE: str = "native"
