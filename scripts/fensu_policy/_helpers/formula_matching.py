"""Where writer code matches the reader's DuckDB formulas or holds copies of them."""

from __future__ import annotations

import re

from scripts.fensu_policy._helpers.layout_names import string_literals, strip_comments_and_strings
from scripts.fensu_policy.constants import (
    BINDER_DEFINITION,
    BINDER_IMPORT,
    DUCKDB_IDIOM,
    FORMULA_CALL,
    MESSAGE_QUOTE,
    USE_STATEMENT,
)
from scripts.fensu_policy.models import SourceLine


def formula_matching_lines(*, source: str) -> tuple[SourceLine, ...]:
    """Return each line that calls a formula matcher, uses the binder, or opens DuckDB text."""
    code: str = strip_comments_and_strings(source=source)
    lines: list[str] = source.split("\n")
    numbers: set[int] = {
        number
        for number, line in enumerate(code.split("\n"), start=1)
        if FORMULA_CALL.search(line) or BINDER_DEFINITION.search(line)
    }
    for statement in USE_STATEMENT.finditer(code):
        if BINDER_IMPORT.search(re.sub(r"\s+", "", statement.group(1))):
            numbers.add(code.count("\n", 0, statement.start()) + 1)
    for literal in string_literals(source=source):
        if DUCKDB_IDIOM.search(literal.text) and MESSAGE_QUOTE not in literal.text:
            numbers.add(literal.line)
    return tuple(
        SourceLine(line=number, text=lines[number - 1].strip()) for number in sorted(numbers)
    )
