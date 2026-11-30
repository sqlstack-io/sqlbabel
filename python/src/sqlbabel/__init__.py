"""Check Snowflake SQL and convert it into DuckDB SQL, as the sqlbabel command line does, and run its Python functions."""

from __future__ import annotations

from sqlbabel._native import __version__
from sqlbabel.api.exceptions import SqlBabelError
from sqlbabel.api.main.check import check
from sqlbabel.api.main.convert import convert
from sqlbabel.api.main.udf import udf
from sqlbabel.api.models import CheckResult, Conversion, ConvertOptions, Diagnostic, Span
from sqlbabel.python_runtime.exceptions import CrossingError, RegistrationError
from sqlbabel.python_runtime.main.register_functions import register_functions

__all__ = [
    "CheckResult",
    "Conversion",
    "ConvertOptions",
    "CrossingError",
    "Diagnostic",
    "RegistrationError",
    "Span",
    "SqlBabelError",
    "__version__",
    "check",
    "convert",
    "register_functions",
    "udf",
]
