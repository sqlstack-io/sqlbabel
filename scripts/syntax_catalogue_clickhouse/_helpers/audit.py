"""The omission audit: parser keywords, SYSTEM types, operators, privileges, types, blocks."""

from __future__ import annotations

import re
import tomllib
from pathlib import Path

from scripts.syntax_catalogue_clickhouse._helpers.catalogue import chosen_blocks
from scripts.syntax_catalogue_clickhouse._helpers.fetch import clickhouse_files, page_paths
from scripts.syntax_catalogue_clickhouse._helpers.hand import load_hand
from scripts.syntax_catalogue_clickhouse._helpers.pages import (
    block_name,
    has_notation,
    is_example,
    read_page,
    rendered,
)
from scripts.syntax_catalogue_clickhouse.constants import (
    ACCESS_FILE,
    ACCESS_TYPE,
    BAR,
    CATALOGUE_DIR,
    CLICKHOUSE_DIR,
    CLOSE_GROUPS,
    DATA_TYPE_NAME,
    DATA_TYPES_DIR,
    GRANT_PAGE,
    HAND_FILE,
    KEYWORD_LIST,
    KEYWORDS_FILE,
    OPEN_GROUPS,
    OPERATOR_SYNONYMS,
    OPERATOR_TABLE,
    OPERATORS_FILE,
    OPTIONAL_OPEN,
    SPACE,
    SYNTAX_FENCE_LANGS,
    SYSTEM_ALIAS,
    SYSTEM_FILE,
    SYSTEM_PARSER_FILE,
    SYSTEM_SKIPPED,
    SYSTEM_TYPES,
    SYSTEM_WORD,
    UNDERSCORE,
    WORD,
)
from scripts.syntax_catalogue_clickhouse.models import (
    AuditResult,
    ChPage,
    Hand,
    HandBlock,
    LinePaths,
    SourceFacts,
)
from scripts.syntax_catalogue_clickhouse.types import Row


def _text(*, cache: Path, name: str) -> str:
    """One pinned ClickHouse source file."""
    return (cache / CLICKHOUSE_DIR / name).read_text(errors="replace")


def _spelled(name: str) -> str:
    """An enum name as the parser spells it: `CLEAR_DNS_CACHE` as `CLEAR DNS CACHE`."""
    return name.replace(UNDERSCORE, SPACE)


def read_sources(*, cache: Path, record: Row) -> SourceFacts:
    """The lists the pinned parser, access and data type sources spell out."""
    files: list[str] = sorted(clickhouse_files(record))
    keywords: dict[str, str] = dict(KEYWORD_LIST.findall(_text(cache=cache, name=KEYWORDS_FILE)))
    body: re.Match[str] | None = SYSTEM_TYPES.search(_text(cache=cache, name=SYSTEM_FILE))
    types: list[str] = [
        _spelled(word)
        for word in WORD.findall(body.group(1) if body else "")
        if word not in SYSTEM_SKIPPED
    ]
    aliases: list[str] = SYSTEM_ALIAS.findall(_text(cache=cache, name=SYSTEM_PARSER_FILE))
    operators: dict[str, str] = {}
    for symbol, keyword, function, cast in OPERATOR_TABLE.findall(
        _text(cache=cache, name=OPERATORS_FILE)
    ):
        token: str = symbol or keywords.get(keyword, keyword)
        operators.setdefault(OPERATOR_SYNONYMS.get(token, token), function or cast)
    privileges: list[str] = [
        f"{_spelled(name)}|{spelled}"
        for name, spelled, _ in ACCESS_TYPE.findall(_text(cache=cache, name=ACCESS_FILE))
    ]
    type_names: set[str] = set()
    for name in files:
        if name.startswith(DATA_TYPES_DIR + "/"):
            type_names |= set(DATA_TYPE_NAME.findall(_text(cache=cache, name=name)))
    return SourceFacts(
        keywords=keywords,
        system_sequences=tuple(dict.fromkeys(f"{SYSTEM_WORD} {name}" for name in types + aliases)),
        operators=operators,
        privileges=tuple(privileges),
        type_names=tuple(sorted(type_names)),
    )


def catalogue_lines(root: Path) -> list[str]:
    """Every grammar line of the catalogue's forms and definitions."""
    lines: list[str] = []
    for path in sorted((root / CATALOGUE_DIR).glob("*.toml")):
        data: dict[str, list[Row]] = tomllib.loads(path.read_text())
        for form in data.get("form", []):
            grammar: object = form.get("grammar", [])
            if isinstance(grammar, list):
                lines += [str(line) for line in grammar]
        lines += [str(row["grammar"]) for row in data.get("definition", [])]
    return lines


def line_words(line: str) -> list[str]:
    """A grammar line's bare words, upper-cased: no placeholders, literals or punctuation."""
    return [token.upper() for token in line.split() if WORD.fullmatch(token)]


def contains(*, words: list[str], sequence: list[str]) -> bool:
    """True when the words hold the sequence contiguously."""
    width: int = len(sequence)
    return any(words[i : i + width] == sequence for i in range(len(words) - width + 1))


def line_paths(line: str) -> LinePaths:
    """A grammar line as word positions with the moves its brackets and bars allow."""
    tokens: list[str] = line.split()
    closer: dict[int, int] = {}
    owner: dict[int, int] = {}
    starts: dict[int, list[int]] = {}
    stack: list[int] = []
    for index, token in enumerate(tokens):
        if token in OPEN_GROUPS:
            stack.append(index)
            starts[index] = [index + 1]
        elif token in CLOSE_GROUPS and stack:
            closer[stack.pop()] = index
        elif token == BAR and stack:
            owner[index] = stack[-1]
            starts[stack[-1]].append(index + 1)
    moves: dict[int, list[int]] = {}
    words: dict[int, str] = {}
    for index, token in enumerate(tokens):
        if WORD.fullmatch(token):
            words[index] = token.upper()
        elif token in OPEN_GROUPS:
            skip: tuple[int, ...] = (closer.get(index, index) + 1,) * (token == OPTIONAL_OPEN)
            moves[index] = [*starts[index], *skip]
        elif index in owner:
            moves[index] = [closer.get(owner[index], index) + 1]
        else:
            moves[index] = [index + 1]
    return LinePaths(words=words, moves=moves, size=len(tokens))


def _settled(*, states: set[int], paths: LinePaths) -> set[int]:
    """The states reachable without reading a word."""
    todo: list[int] = list(states)
    seen: set[int] = set(states)
    while todo:
        for target in paths.moves.get(todo.pop(), []):
            if target not in seen:
                seen.add(target)
                todo.append(target)
    return {state for state in seen if state in paths.words or state >= paths.size}


def reads(*, paths: LinePaths, sequence: list[str]) -> bool:
    """True when some path through the line reads the sequence's words one after another."""
    for start in paths.words:
        states: set[int] = {start}
        for word in sequence:
            states = {s + 1 for s in states if paths.words.get(s) == word}
            if not states:
                break
            states = _settled(states=states, paths=paths)
        else:
            return True
    return False


def written(*, lines: list[LinePaths], text: str) -> bool:
    """True when some catalogue line reads the text's words in order."""
    sequence: list[str] = [word.upper() for word in WORD.findall(text)]
    needed: set[str] = set(sequence)
    return bool(sequence) and any(
        needed <= set(paths.words.values()) and reads(paths=paths, sequence=sequence)
        for paths in lines
    )


def _upper_words(text: str) -> list[str]:
    """The words of a text in upper case."""
    return [word.upper() for word in WORD.findall(text)]


def _privilege_missing(*, spelling: str, page: list[str]) -> bool:
    """True when neither a privilege's name nor any alias is written on the GRANT page."""
    name, _, aliases = spelling.partition("|")
    candidates: list[str] = [name, *filter(None, map(str.strip, aliases.split(",")))]
    return not any(contains(words=page, sequence=_upper_words(text)) for text in candidates)


def _operator_missing(*, token: str, lines: list[LinePaths], tokens: set[str]) -> bool:
    """True when the catalogue writes the operator neither as a token nor as its words."""
    if WORD.search(token):
        return not written(lines=lines, text=token)
    return token not in tokens


def notation_blocks(*, cache: Path, paths: list[str], hand: Hand) -> tuple[list[str], int]:
    """Blocks the build read as no syntax that still carry syntax notation, and blocks checked."""
    overrides: dict[str, HandBlock] = {row.block: row for row in hand.blocks}
    found: list[str] = []
    checked: int = 0
    for path in paths:
        page: ChPage = read_page(cache=cache, path=path)
        kept, _ = chosen_blocks(page=page, overrides=overrides)
        for block in page.others:
            if block in kept or block.lang not in SYNTAX_FENCE_LANGS:
                continue
            checked += 1
            name: str = block_name(path=path, block=block)
            if name in overrides or is_example(block) or not has_notation(block.text):
                continue
            found.append(name)
    return sorted(set(found)), checked


def audit(*, cache: Path, root: Path, record: Row) -> AuditResult:
    """Every listed source spelling the catalogue does not write, and how much was checked."""
    facts: SourceFacts = read_sources(cache=cache, record=record)
    raw: list[str] = catalogue_lines(root)
    lines: list[LinePaths] = [line_paths(line) for line in raw]
    tokens: set[str] = set(SPACE.join(raw).split())
    missing_keywords: list[str] = sorted(
        text for text in set(facts.keywords.values()) if not written(lines=lines, text=text)
    )
    page: list[str] = line_words(" ".join(WORD.findall(rendered(cache=cache, path=GRANT_PAGE))))
    paths: list[str] = page_paths(record)
    blocks, checked = notation_blocks(cache=cache, paths=paths, hand=load_hand(root / HAND_FILE))
    return AuditResult(
        missing_keywords=missing_keywords,
        missing_sequences=[s for s in facts.system_sequences if not written(lines=lines, text=s)],
        missing_operators=sorted(
            token
            for token in facts.operators
            if _operator_missing(token=token, lines=lines, tokens=tokens)
        ),
        missing_privileges=[
            spelling.partition("|")[0]
            for spelling in facts.privileges
            if _privilege_missing(spelling=spelling, page=page)
        ],
        missing_types=[name for name in facts.type_names if not written(lines=lines, text=name)],
        notation_blocks=blocks,
        keywords_checked=len(set(facts.keywords.values())),
        sequences_checked=len(facts.system_sequences),
        operators_checked=len(facts.operators),
        privileges_checked=len(facts.privileges),
        types_checked=len(facts.type_names),
        lines_checked=len(raw),
        blocks_checked=checked,
    )
