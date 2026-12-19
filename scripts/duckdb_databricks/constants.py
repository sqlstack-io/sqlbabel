"""Databricks target recording and refusal review constants."""

import re

SYNTAX_CASE: str = "syntax_case"
ALIAS: str = "node:alias"
ARROW_STREAM: str = "ARROW_STREAM"
TEMPORAL: re.Pattern[str] = re.compile(r"\b(?:TIME|TIMESTAMP(?:_NTZ|_LTZ)?)\b", re.I)
