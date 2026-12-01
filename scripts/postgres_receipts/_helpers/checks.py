"""Which parse-only check a case's text takes, and the statement that runs that check."""

from __future__ import annotations

import re

from scripts.postgres_receipts.constants import (
    BACKSLASH,
    BLOCK_CLOSER,
    BLOCK_COMMENT_CLOSE,
    BLOCK_COMMENT_OPEN,
    BLOCK_OPENERS,
    CLOSE_PAREN,
    CREATE_WORD,
    DO_BLOCK,
    DO_BLOCK_TEXT,
    DOLLAR_OPEN,
    DOLLAR_TAG,
    DOUBLE_QUOTE,
    ESCAPE_PREFIXES,
    INTO_NOT_TARGET_AFTER,
    INTO_NOT_TARGET_FIRST,
    INTO_WORD,
    LINE_COMMENT,
    NEWLINE,
    NUMBER,
    NUMBER_TOKEN,
    OPEN_PAREN,
    PLPGSQL_STATEMENT_WORDS,
    QUOTE,
    QUOTED_TOKEN,
    ROUTINE_PREFIXES,
    ROUTINE_WORDS,
    SQL_FUNCTION,
    SQL_FUNCTION_TEXT,
    STATEMENT_END,
    STRING_PREFIX,
    STRING_TOKEN,
    WHITESPACE,
    WHOLE_TEXT,
    WORD,
)


def _comment_end(*, sql: str, start: int) -> int:
    """The offset after the nested /* */ comment opening at `start`, or the end of the text."""
    depth: int = 0
    index: int = start
    while index < len(sql):
        if sql.startswith(BLOCK_COMMENT_OPEN, index):
            depth += 1
            index += len(BLOCK_COMMENT_OPEN)
        elif sql.startswith(BLOCK_COMMENT_CLOSE, index):
            depth -= 1
            index += len(BLOCK_COMMENT_CLOSE)
            if depth == 0:
                return index
        else:
            index += 1
    return len(sql)


def _quoted_end(*, sql: str, start: int, quote: str, escapes: bool) -> int:
    """The offset after the quoted text opening at `start`, a doubled quote staying inside it."""
    index: int = start + 1
    while index < len(sql):
        if escapes and sql[index] == BACKSLASH:
            index += 2
        elif sql[index] == quote and sql.startswith(quote * 2, index):
            index += 2
        elif sql[index] == quote:
            return index + 1
        else:
            index += 1
    return len(sql)


def _token_at(*, sql: str, index: int) -> tuple[str | None, int]:
    """The significant token at `index`, None for space or a comment, and the offset after it."""
    if sql[index] in WHITESPACE:
        return None, index + 1
    if sql.startswith(LINE_COMMENT, index):
        found: int = sql.find(NEWLINE, index)
        return None, len(sql) if found < 0 else found
    if sql.startswith(BLOCK_COMMENT_OPEN, index):
        return None, _comment_end(sql=sql, start=index)
    prefixed: re.Match[str] | None = STRING_PREFIX.match(sql, index)
    if prefixed is not None or sql[index] == QUOTE:
        opening: int = index if prefixed is None else prefixed.end() - 1
        escapes: bool = sql[index] in ESCAPE_PREFIXES and prefixed is not None
        return STRING_TOKEN, _quoted_end(sql=sql, start=opening, quote=QUOTE, escapes=escapes)
    if sql[index] == DOUBLE_QUOTE:
        return QUOTED_TOKEN, _quoted_end(sql=sql, start=index, quote=DOUBLE_QUOTE, escapes=False)
    dollar: re.Match[str] | None = DOLLAR_OPEN.match(sql, index)
    if dollar is not None:
        closing: int = sql.find(dollar.group(0), dollar.end())
        return STRING_TOKEN, len(sql) if closing < 0 else closing + len(dollar.group(0))
    word: re.Match[str] | None = WORD.match(sql, index)
    if word is not None:
        return word.group(0).upper(), word.end()
    number: re.Match[str] | None = NUMBER.match(sql, index)
    if number is not None:
        return NUMBER_TOKEN, number.end()
    return sql[index], index + 1


def spans(sql: str) -> list[tuple[str, int]]:
    """The text's tokens as PostgreSQL scans them, each with its offset in the text."""
    found: list[tuple[str, int]] = []
    index: int = 0
    while index < len(sql):
        start: int = index
        token, index = _token_at(sql=sql, index=index)
        if token is not None:
            found.append((token, start))
    return found


def tokens(sql: str) -> list[str]:
    """The text's tokens as PostgreSQL scans them: words upper-cased, literals as marks."""
    return [token for token, _ in spans(sql)]


def _routine_definition(words: list[str]) -> bool:
    """Whether the text opens CREATE [OR] [REPLACE] FUNCTION or PROCEDURE."""
    if words[:1] != [CREATE_WORD]:
        return False
    rest: list[str] = words[1:]
    while rest and rest[0] in ROUTINE_PREFIXES:
        rest = rest[1:]
    return bool(rest) and rest[0] in ROUTINE_WORDS


def statement_ends(words: list[str]) -> list[int]:
    """The positions of each `;` outside parentheses and outside a routine's BEGIN … END."""
    routine: bool = _routine_definition(words)
    parens: int = 0
    blocks: int = 0
    ends: list[int] = []
    for position, word in enumerate(words):
        if word == OPEN_PAREN:
            parens += 1
        elif word == CLOSE_PAREN and parens > 0:
            parens -= 1
        if routine and parens == 0:
            if word in BLOCK_OPENERS:
                blocks += 1
            elif word == BLOCK_CLOSER and blocks > 0:
                blocks -= 1
        if word == STATEMENT_END and parens == 0 and blocks == 0:
            ends.append(position)
    return ends


def splits(words: list[str]) -> bool:
    """Whether a statement-ending `;` has more text after it."""
    return any(position < len(words) - 1 for position in statement_ends(words))


def statement(sql: str) -> str:
    """The text without the `;` that ends its last statement, when nothing follows that `;`."""
    found: list[tuple[str, int]] = spans(sql)
    words: list[str] = [token for token, _ in found]
    if words and statement_ends(words)[-1:] == [len(words) - 1]:
        return sql[: found[-1][1]]
    return sql


def claimed_by_plpgsql(words: list[str]) -> bool:
    """Whether PL/pgSQL reads the statement as its own: a statement word, or an INTO target."""
    if not words:
        return False
    if words[0] in PLPGSQL_STATEMENT_WORDS:
        return True
    if words[0] == INTO_NOT_TARGET_FIRST:
        return False
    previous: list[str] = ["", *words[:-1]]
    return any(
        word == INTO_WORD and before not in INTO_NOT_TARGET_AFTER
        for before, word in zip(previous, words, strict=True)
    )


def parser_check(sql: str) -> str:
    """The parse-only check for the text: whole_text, sql_function or do_block."""
    words: list[str] = tokens(sql)
    if splits(words):
        return WHOLE_TEXT
    if claimed_by_plpgsql(words):
        return SQL_FUNCTION
    return DO_BLOCK


def dollar_tag(sql: str) -> str:
    """A dollar-quote tag the text does not hold."""
    tag: str = f"${DOLLAR_TAG}$"
    serial: int = 0
    while tag in sql:
        serial += 1
        tag = f"${DOLLAR_TAG}{serial}$"
    return tag


def check_text(*, check: str, sql: str) -> str:
    """The statement that parses the text, its final `;` dropped, without running it."""
    template: str = DO_BLOCK_TEXT if check == DO_BLOCK else SQL_FUNCTION_TEXT
    return template.format(tag=dollar_tag(sql), sql=statement(sql))
