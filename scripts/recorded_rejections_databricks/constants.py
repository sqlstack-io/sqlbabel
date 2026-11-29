"""Paths, patterns and texts of the Databricks recorded-rejection table builder."""

from __future__ import annotations

import re
from pathlib import Path

DEFAULT_TABLE: Path = Path(
    "crates/sqlbabel-convert/src/databricks/conversion/recorded_rejections.txt"
)
HEADER: str = (
    "# Calls Databricks rejects when it compiles the query, one per line as the converter\n"
    "# spells them. Each is a recorded compile-class error on a case that declares\n"
    "# compile_error. Rebuilt from a verify run by\n"
    "# `python -m scripts.build_recorded_rejections_databricks`.\n"
)
REFUSED_VERDICT: str = "refused"
REWRITE_MISS: re.Pattern[str] = re.compile(
    r"no rule converts (\S+) of \((.*)\): the arguments are outside its rewrite$"
)
UNIT_MISS: re.Pattern[str] = re.compile(r"no rule converts (\S+)\((.*)\)$")
