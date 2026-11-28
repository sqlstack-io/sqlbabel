"""Check Snowflake SQL and convert it into DuckDB SQL, as the sqlbabel command line does."""

from __future__ import annotations

from sqlbabel._native import __version__
from sqlbabel.api.exceptions import SqlBabelError
from sqlbabel.api.main.check import check
from sqlbabel.api.main.convert import convert
from sqlbabel.api.main.udf import udf
from sqlbabel.api.models import CheckResult, Conversion, ConvertOptions, Diagnostic, Span

__all__ = [
    "CheckResult",
    "Conversion",
    "ConvertOptions",
    "Diagnostic",
    "Span",
    "SqlBabelError",
    "__version__",
    "check",
    "convert",
    "udf",
]
