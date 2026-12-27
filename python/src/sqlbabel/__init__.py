"""Check and convert Snowflake SQL into DuckDB SQL as the command line does; run its functions."""

from __future__ import annotations

from sqlbabel._native import __version__
from sqlbabel.api.exceptions import SqlBabelError
from sqlbabel.api.main.check import check
from sqlbabel.api.main.convert import convert
from sqlbabel.api.main.convert_function import convert_function
from sqlbabel.api.main.udf import udf
from sqlbabel.api.models import (
    CheckResult,
    Conversion,
    ConvertOptions,
    Diagnostic,
    FunctionConversion,
    Span,
)
from sqlbabel.python_runtime.exceptions import (
    CrossingError,
    RegistrationError,
    TableColumnsError,
    TableHandlerError,
)
from sqlbabel.python_runtime.main.register_functions import register_functions
from sqlbabel.python_runtime.main.register_table_functions import register_table_functions

__all__ = [
    "CheckResult",
    "Conversion",
    "ConvertOptions",
    "CrossingError",
    "Diagnostic",
    "FunctionConversion",
    "RegistrationError",
    "Span",
    "SqlBabelError",
    "TableColumnsError",
    "TableHandlerError",
    "__version__",
    "check",
    "convert",
    "convert_function",
    "register_functions",
    "register_table_functions",
    "udf",
]
