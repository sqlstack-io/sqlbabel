"""Turn the reference's syntax blocks into the catalogue grammar notation."""

from __future__ import annotations

import re

from scripts.grammar_catalogue._helpers.grammar import normalize
from scripts.syntax_catalogue_clickhouse.constants import (
    ANGLE_PLACEHOLDER,
    CALL_LINE,
    CALL_OPEN,
    CHOICE_BAR,
    CLOSING,
    DEFINITION_HEAD,
    DOC_TOKEN,
    ELISION,
    KEYWORD_TYPOS,
    KEYWORD_WORD,
    LINE_COMMENT,
    LINE_STARTERS,
    NAME_WORD,
    NUMBERED_LETTER,
    OPENING,
    PAIRS,
    QUALIFIER_DOT,
    QUALIFIER_READ,
    QUALIFIER_SLIP,
    STATEMENT_WORD,
    TIGHT_CHOICE_OWNERS,
    UNICODE_ELLIPSIS,
    WORD,
)
from scripts.syntax_catalogue_clickhouse.models import RawProduction, Token


def snake(word: str) -> str:
    """`partitionExpr` as `partition_expr`, `N` as `n`."""
    return re.sub(r"(?<=[a-z0-9])(?=[A-Z])", "_", word).lower()


def strip_comment(line: str) -> str:
    """A line without its `--` comment, outside string literals."""
    bare: str = re.sub(r"'(?:[^'\\]|\\.)*'", lambda m: "x" * len(m.group(0)), line)
    match: re.Match[str] | None = LINE_COMMENT.search(bare)
    return line[: match.start()].rstrip() if match else line.rstrip()


def depth_change(line: str) -> int:
    """Opening minus closing brackets of a line, outside quotes."""
    bare: str = re.sub(r"'(?:[^'\\]|\\.)*'|\"[^\"]*\"|`[^`]*`|<[A-Za-z_][^<>]*>", "", line)
    return sum(bare.count(ch) for ch in OPENING) - sum(bare.count(ch) for ch in CLOSING)


def _lead(line: str) -> str | None:
    """A line's leading statement keyword, or its call name, or None."""
    match: re.Match[str] | None = STATEMENT_WORD.match(line)
    if match:
        return match.group(1)
    call: re.Match[str] | None = CALL_LINE.match(line)
    return call.group(0) if call else None


def _production(*, name: str, lines: list[str]) -> list[RawProduction]:
    """The statement the gathered lines make, joined, or nothing when no line was gathered."""
    return [RawProduction(name=name, text=normalize(" ".join(lines)))] if lines else []


def raw_productions(*, text: str, calls: bool) -> list[RawProduction]:
    """The block cut into statements at blank lines and repeated leads; lines joined."""
    found: list[RawProduction] = []
    lines: list[str] = []
    depth: int = 0
    name: str = ""
    for raw in text.replace(UNICODE_ELLIPSIS, ELISION).splitlines():
        line: str = strip_comment(raw)
        if not line.strip():
            if depth <= 0:
                found += _production(name=name, lines=lines)
                lines, depth, name = [], 0, ""
            continue
        head: re.Match[str] | None = DEFINITION_HEAD.match(line)
        lead: str | None = _lead(line)
        repeats: bool = (
            bool(lines)
            and depth <= 0
            and lead is not None
            and ((calls and CALL_LINE.match(line) is not None) or lead == _lead(lines[0]))
        )
        if (head and depth <= 0) or repeats:
            found += _production(name=name, lines=lines)
            lines, depth, name = [], 0, ""
        if head and depth <= 0:
            name = head.group(1)
            line = head.group(2)
        lines.append(line)
        depth += depth_change(line)
    return found + _production(name=name, lines=lines)


def lex(text: str) -> list[Token]:
    """The tokens of a line, each marked by whether a blank precedes it."""
    found: list[Token] = []
    for match in DOC_TOKEN.finditer(text):
        start: int = match.start()
        found.append(Token(match.group(0), start == 0 or text[start - 1].isspace()))
    return found


def _item_end(*, tokens: list[Token], start: int) -> int:
    """The index just past one item: a token, or a bracket group with what it holds."""
    if tokens[start].text not in PAIRS:
        return start + 1
    depth: int = 0
    for index in range(start, len(tokens)):
        if tokens[index].text in OPENING:
            depth += 1
        elif tokens[index].text in CLOSING:
            depth -= 1
            if depth == 0:
                return index + 1
    return len(tokens)


def _bar_owner(*, tokens: list[Token], index: int) -> str:
    """The bracket that directly holds the token at `index`, or the empty string at top level."""
    stack: list[str] = []
    for position in range(index):
        text: str = tokens[position].text
        if text in OPENING:
            stack.append(text)
        elif text in CLOSING and stack:
            stack.pop()
    return stack[-1] if stack else ""


def tight_choices(tokens: list[Token]) -> list[Token]:
    """`a|b|c` with no blanks, outside `[ ]` and `{ }`, as the choice `{ a | b | c }`."""
    out: list[Token] = []
    index: int = 0
    while index < len(tokens):
        end: int = _item_end(tokens=tokens, start=index)
        items: list[list[Token]] = [tokens[index:end]]
        cursor: int = end
        while (
            cursor + 1 < len(tokens)
            and tokens[cursor].text == CHOICE_BAR
            and not tokens[cursor].spaced
            and not tokens[cursor + 1].spaced
            and _bar_owner(tokens=tokens, index=cursor) in TIGHT_CHOICE_OWNERS
        ):
            following: int = _item_end(tokens=tokens, start=cursor + 1)
            items.append(tokens[cursor + 1 : following])
            cursor = following
        if len(items) == 1:
            out += items[0]
            index = end
            continue
        out.append(Token("{", items[0][0].spaced))
        for number, item in enumerate(items):
            if number:
                out.append(Token(CHOICE_BAR, True))
            out += item
        out.append(Token("}", True))
        index = cursor
    return out


def word_text(*, tokens: list[Token], index: int, calls: frozenset[str], statement: bool) -> str:
    """One word: a keyword, a ClickHouse name (a call on a functions page), or a `<placeholder>`."""
    text: str = tokens[index].text
    following: Token | None = tokens[index + 1] if index + 1 < len(tokens) else None
    glued_call: bool = (
        following is not None and following.text == CALL_OPEN and not following.spaced
    )
    previous: str = tokens[index - 1].text if index else ""
    called: bool = following is not None and following.text == CALL_OPEN and not statement
    if KEYWORD_WORD.fullmatch(text) and not NUMBERED_LETTER.fullmatch(text):
        return text
    if NAME_WORD.fullmatch(text) or called or (glued_call and text in calls):
        return text
    if statement and text in KEYWORD_TYPOS and previous != QUALIFIER_DOT:
        return text.upper()
    return f"<{snake(text)}>"


def balanced(text: str) -> bool:
    """Whether every bracket of a production closes in order, outside quotes and placeholders."""
    stack: list[str] = []
    for token in lex(text):
        if token.text in PAIRS:
            stack.append(PAIRS[token.text])
        elif token.text in CLOSING:
            if not stack or stack.pop() != token.text:
                return False
    return not stack


def convert(*, text: str, calls: frozenset[str] = frozenset(), statement: bool = False) -> str:
    """One production in catalogue notation; `calls` are the known function names."""
    text = re.sub(r"\[\s*,\s*\.\.\.\s*\]", " [ , ... ] ", text)
    text = re.sub(r"\[\s*\.\.\.\s*\]", " [ ... ] ", text)
    tokens: list[Token] = tight_choices(lex(text))
    out: list[str] = []
    for index, token in enumerate(tokens):
        angle: re.Match[str] | None = ANGLE_PLACEHOLDER.fullmatch(token.text)
        if angle is not None:
            out.append(f"<{snake(angle.group(1).strip()).replace(' ', '_')}>")
        elif WORD.fullmatch(token.text):
            out.append(word_text(tokens=tokens, index=index, calls=calls, statement=statement))
        else:
            out.append(token.text)
    return QUALIFIER_SLIP.sub(QUALIFIER_READ, normalize(" ".join(out))).removesuffix(" ;")


def _joined(tokens: list[Token]) -> str:
    """The tokens' texts joined by blanks."""
    return " ".join(token.text for token in tokens)


def split_top(text: str) -> tuple[list[str], bool]:
    """A production's top-level `a | b` alternatives, and whether they need a reviewed reading."""
    tokens: list[Token] = lex(text)
    parts: list[list[Token]] = [[]]
    depth: int = 0
    for token in tokens:
        if token.text in OPENING:
            depth += 1
        elif token.text in CLOSING:
            depth -= 1
        if token.text == CHOICE_BAR and depth == 0 and token.spaced:
            parts.append([])
            continue
        parts[-1].append(token)
    if len(parts) == 1:
        return [text], False
    texts: list[str] = [_joined(part) for part in parts if part]
    leads: set[str] = {part[0].text for part in parts if part}
    return texts, len(leads) != 1 or any(t.startswith(LINE_STARTERS) for t in texts)


def productions(
    *, text: str, calls: frozenset[str], call_block: bool, statement: bool
) -> list[RawProduction]:
    """The block's statements and definitions in notation; an unreadable one is marked unread."""
    found: list[RawProduction] = []
    for raw in raw_productions(text=text, calls=call_block):
        if raw.name:
            body: str = convert(text=raw.text, calls=calls, statement=statement)
            found.append(RawProduction(name=snake(raw.name), text=body))
            continue
        parts, unread = split_top(raw.text)
        if unread or not balanced(raw.text):
            converted: str = convert(text=raw.text, calls=calls, statement=statement)
            found.append(RawProduction(name="", text=converted, unread=True))
            continue
        found += [
            RawProduction(name="", text=convert(text=part, calls=calls, statement=statement))
            for part in parts
        ]
    return found
