"""Read SQL text by its quotes, brackets and CASE branches, without parsing it."""

import re

from scripts.compatibility.constants import (
    CASE_CLOSE,
    CASE_ELSE,
    CASE_OPEN,
    CASE_RESULTS,
    SQL_CLOSERS,
    SQL_COMMA,
    SQL_NULL,
    SQL_OPENERS,
    SQL_QUOTES,
)


def masked(text: str) -> str:
    """Blank everything nested in quotes, parentheses or brackets, keeping the delimiters."""
    out: list[str] = []
    depth: int = 0
    quote: str = ""
    for char in text:
        if quote:
            out.append(" ")
            if char == quote:
                quote = ""
            continue
        if char in SQL_QUOTES:
            quote = char
            out.append(" " if depth else char)
            continue
        if char in SQL_OPENERS:
            depth += 1
            out.append(char if depth == 1 else " ")
            continue
        if char in SQL_CLOSERS:
            depth -= 1
            out.append(char if not depth else " ")
            continue
        out.append(" " if depth else char)
    return "".join(out) if not depth and not quote else ""


def call(*, expr: str, name: str) -> list[str] | None:
    """The top-level arguments of `name(...)` when the call spans all of `expr`."""
    if not expr.startswith(name + "(") or closing(text=expr, start=len(name)) != len(expr) - 1:
        return None
    inner: str = expr[len(name) + 1 : -1]
    cuts: list[int] = [i for i, c in enumerate(masked(inner)) if c == SQL_COMMA]
    return [inner[a + 1 : b].strip() for a, b in zip([-1, *cuts], [*cuts, len(inner)], strict=True)]


def closing(*, text: str, start: int) -> int:
    """The index closing the parenthesis or bracket opened at `start`, or -1."""
    depth: int = 0
    quote: str = ""
    for index in range(start, len(text)):
        char: str = text[index]
        if quote:
            quote = "" if char == quote else quote
        elif char in SQL_QUOTES:
            quote = char
        elif char in SQL_OPENERS:
            depth += 1
        elif char in SQL_CLOSERS:
            depth -= 1
            if not depth:
                return index
    return -1


def branches(expr: str) -> list[str] | None:
    """The result branches of a CASE spanning all of `expr`, with NULL for a missing ELSE."""
    blanked: str = masked(expr)
    words: list[re.Match[str]] = list(re.finditer(r"\b(CASE|WHEN|THEN|ELSE|END)\b", blanked))
    if not words or words[0][0] != CASE_OPEN or words[0].start() or words[-1].end() != len(expr):
        return None
    depth: int = 0
    top: list[re.Match[str]] = []
    for word in words:
        depth += word[1] == CASE_OPEN
        if depth == 1:
            top.append(word)
        depth -= word[1] == CASE_CLOSE
        if not depth and word is not words[-1]:
            return None
    values: list[str] = [
        expr[word.end() : after.start()].strip()
        for word, after in zip(top, top[1:], strict=False)
        if word[1] in CASE_RESULTS
    ]
    return values if CASE_ELSE in (w[1] for w in top) else [*values, SQL_NULL]
