"""Read GoogleSQL's built-in function signatures from its pinned C++ sources."""

from __future__ import annotations

import hashlib
import re
from pathlib import Path

from scripts.syntax_obligations_bigquery.constants import (
    GOOGLESQL_ARG_KINDS,
    GOOGLESQL_FACTORY_TYPES,
    GOOGLESQL_FIELD_ARGUMENTS,
    GOOGLESQL_INSERT,
    GOOGLESQL_NAME_HELPERS,
    GOOGLESQL_NAMED_ONLY,
    GOOGLESQL_OPTIONAL,
    GOOGLESQL_REPEATED,
    GOOGLESQL_SOURCE_GLOB,
    GOOGLESQL_TEST_SUFFIX,
    GOOGLESQL_TYPES,
    UNREAD_PREFIX,
)
from scripts.syntax_obligations_bigquery.models import (
    BuiltinArgument,
    BuiltinFunction,
    BuiltinSignature,
)

_RAW_STRING: re.Pattern[str] = re.compile(r'R"(\w*)\(')
_TYPE_VAR: re.Pattern[str] = re.compile(
    r"\b(?:const\s+)?(?:Type|ArrayType|StructType|RangeType)\s*\*\s*(?:const\s+)?(\w+)\s*=\s*([^;]+);"
)
_ARG_VAR: re.Pattern[str] = re.compile(r"\bFunctionArgumentType\s+(\w+)\s*([({])")
_LIST_VAR: re.Pattern[str] = re.compile(r"\bFunctionArgumentTypeList\s+(\w+)\s*=\s*\{")
_OPTIONS_VAR: re.Pattern[str] = re.compile(
    r"\bFunctionArgumentTypeOptions\s+(\w+)\s*(?:=\s*)?([({]|FunctionArgumentTypeOptions)"
)
_SIGNATURES_VAR: re.Pattern[str] = re.compile(
    r"\bstd::vector<FunctionSignatureOnHeap>\s+(\w+)\s*(?:=\s*)?(\{|;)"
)
_PUSH: re.Pattern[str] = re.compile(r"\b(\w+)\s*\.\s*(?:push_back|emplace_back)\s*\(")
_FIELD: re.Pattern[str] = re.compile(r"\b\w+\.(\w+)$")
_STRING: re.Pattern[str] = re.compile(r'"([\w$]+)"')
_FN_ID: re.Pattern[str] = re.compile(r"^FN_\w+$")
_ALIAS: re.Pattern[str] = re.compile(r'set_alias_name\(\s*"(\w+)"\s*\)')
_ALIAS_VAR: re.Pattern[str] = re.compile(r'\b(\w+)\s*\.\s*set_alias_name\(\s*"(\w+)"\s*\)')
_OPTION_CALL: re.Pattern[str] = re.compile(r"\b(\w+)\s*\.\s*(set_\w+\([^;]*\))\s*;")
_QUOTE: str = '"'
_ESCAPE: str = "\\"
_OPENERS: str = "({["
_CLOSERS: str = ")}]"
_SEPARATOR: str = ","
_BRACED_INITIALIZER: str = "{"
_SIGNATURE_FIELDS: int = 3


def source_files(directory: Path) -> list[Path]:
    """The built-in function sources of a GoogleSQL checkout's `googlesql/common`, sorted."""
    return sorted(
        path
        for path in directory.glob(GOOGLESQL_SOURCE_GLOB)
        if not path.name.endswith(GOOGLESQL_TEST_SUFFIX)
    )


def file_sha256(path: Path) -> str:
    """The hex sha256 of a file's bytes."""
    return hashlib.sha256(path.read_bytes()).hexdigest()


def read_functions(*, path: Path, relative: str) -> list[BuiltinFunction]:
    """Every function one source file inserts, with the signatures the reader could read."""
    text: str = _code_only(path.read_text())
    for pattern, replacement in GOOGLESQL_NAME_HELPERS:
        text = pattern.sub(replacement, text)
    scope: _Scope = _Scope(text)
    found: list[BuiltinFunction] = []
    for match in GOOGLESQL_INSERT.finditer(text):
        body, _ = _balanced(text=text, start=match.end() - 1)
        parts: list[str] = _split(body)
        names: list[str] = [part[1:-1] for part in parts if _STRING.fullmatch(part)]
        if not names:
            continue
        name: str = ".".join(names[:2]) if match.group(1) else names[0]
        listed: str = next((part for part in parts[3:] if part.startswith("{")), "")
        named: str = next((part for part in parts[3:] if part in scope.signature_vars), "")
        at: int = match.start()
        signatures: list[BuiltinSignature] = (
            scope.signatures(text=listed, at=at)
            if listed
            else scope.signature_var(name=named, at=at)
        )
        found.append(
            BuiltinFunction(
                name=name.lower(),
                aliases=tuple(alias.lower() for alias in scope.aliases(body=body, at=at)),
                path=relative,
                line=text.count("\n", 0, at) + 1,
                signatures=tuple(signatures),
            )
        )
    return found


class _Scope:
    """The definitions of one file, each resolved to the last one written before its use."""

    def __init__(self, text: str) -> None:
        self.text: str = text
        self.types: dict[str, list[tuple[int, str]]] = {}
        self.arguments: dict[str, list[tuple[int, str]]] = {}
        self.lists: dict[str, list[tuple[int, str]]] = {}
        self.options: dict[str, list[tuple[int, str]]] = {}
        self.signature_vars: dict[str, list[tuple[int, str]]] = {}
        for match in _TYPE_VAR.finditer(text):
            self.types.setdefault(match.group(1), []).append((match.start(), match.group(2)))
        for match in _ARG_VAR.finditer(text):
            inner, _ = _balanced(text=text, start=match.end() - 1)
            self.arguments.setdefault(match.group(1), []).append((match.start(), inner))
        for match in _LIST_VAR.finditer(text):
            inner, _ = _balanced(text=text, start=match.end() - 1)
            self.lists.setdefault(match.group(1), []).append((match.start(), inner))
        for match in _OPTIONS_VAR.finditer(text):
            end: int = text.find(";", match.end())
            self.options.setdefault(match.group(1), []).append(
                (match.start(), text[match.end() : end])
            )
        for match in _OPTION_CALL.finditer(text):
            if match.group(1) in self.options:
                self.options[match.group(1)].append((match.start(), match.group(2)))
        self.alias_vars: dict[str, list[tuple[int, str]]] = {}
        for match in _ALIAS_VAR.finditer(text):
            self.alias_vars.setdefault(match.group(1), []).append((match.start(), match.group(2)))
        for match in _SIGNATURES_VAR.finditer(text):
            inner: str = (
                _balanced(text=text, start=match.end() - 1)[0]
                if match.group(2) == _BRACED_INITIALIZER
                else ""
            )
            self.signature_vars.setdefault(match.group(1), []).append((match.start(), inner))
        for match in _PUSH.finditer(text):
            if match.group(1) in self.signature_vars:
                inner, _ = _balanced(text=text, start=match.end() - 1)
                self.signature_vars[match.group(1)].append((match.start(), inner))

    def aliases(self, *, body: str, at: int) -> list[str]:
        """The alias names an insert sets, inline or on an options variable it passes."""
        found: list[str] = _ALIAS.findall(body)
        for word in set(re.findall(r"\b\w+\b", body)) & set(self.alias_vars):
            found += [alias for start, alias in self.alias_vars[word] if start < at]
        return sorted(set(found))

    @staticmethod
    def _last(*, table: dict[str, list[tuple[int, str]]], name: str, at: int) -> str | None:
        before: list[str] = [text for start, text in table.get(name, []) if start < at]
        return before[-1] if before else None

    def signature_var(self, *, name: str, at: int) -> list[BuiltinSignature]:
        """The signatures of a vector: its initializer and every push before `at`, in order."""
        found: list[BuiltinSignature] = []
        for start, text in self.signature_vars.get(name, []):
            if start < at and text:
                found += self.signatures(text=f"{{{text}}}", at=start)
        return found

    def signatures(self, *, text: str, at: int) -> list[BuiltinSignature]:
        """The `{return, {arguments}, FN_ID, …}` entries of a braced list."""
        inner, _ = _balanced(text=text, start=0)
        found: list[BuiltinSignature] = []
        for entry in _split(inner):
            if not entry.startswith("{"):
                continue
            fields: list[str] = _split(_balanced(text=entry, start=0)[0])
            ids: list[str] = [field for field in fields[2:3] if _FN_ID.match(field)]
            if len(fields) < _SIGNATURE_FIELDS or not ids:
                continue
            arguments: list[BuiltinArgument] = self._argument_list(text=fields[1], at=at)
            found.append(BuiltinSignature(function_id=ids[0], arguments=tuple(arguments)))
        return found

    def _argument_list(self, *, text: str, at: int) -> list[BuiltinArgument]:
        if text.startswith("{"):
            items: list[str] = _split(_balanced(text=text, start=0)[0])
        elif (listed := self._last(table=self.lists, name=text, at=at)) is not None:
            items = _split(listed)
        else:
            return [_unread(text)]
        return [self.argument(text=item, at=at) for item in items]

    def argument(self, *, text: str, at: int) -> BuiltinArgument:
        """One argument, its type resolved and its options read."""
        text = text.strip()
        if (defined := self._last(table=self.arguments, name=text, at=at)) is not None:
            return self.argument(text=f"{{{defined}}}", at=at)
        field: re.Match[str] | None = _FIELD.search(text)
        if field and field.group(1) in GOOGLESQL_FIELD_ARGUMENTS:
            kind, options = GOOGLESQL_FIELD_ARGUMENTS[field.group(1)]
            return self._with_options(kind=kind, options=options)
        if text.startswith("FunctionArgumentType("):
            text = "{" + _balanced(text=text, start=len("FunctionArgumentType"))[0] + "}"
        if not text.startswith("{"):
            return BuiltinArgument(kind=self.type_of(text=text, at=at))
        parts: list[str] = _split(_balanced(text=text, start=0)[0])
        options: str = ",".join(parts[1:])
        for name in set(re.findall(r"\b\w+\b", options)) & set(self.options):
            options += "".join(text for start, text in self.options[name] if start < at)
        return self._with_options(kind=self.type_of(text=parts[0], at=at), options=options)

    @staticmethod
    def _with_options(*, kind: str, options: str) -> BuiltinArgument:
        named: list[str] = re.findall(r'(?:set_argument_name|_name\w*)\(\s*"(\w+)"', options)
        return BuiltinArgument(
            kind=kind,
            optional=bool(GOOGLESQL_OPTIONAL.search(options)),
            repeated=bool(GOOGLESQL_REPEATED.search(options)),
            name=named[0] if named else "",
            named_only=bool(named) and bool(GOOGLESQL_NAMED_ONLY.search(options)),
        )

    def type_of(self, *, text: str, at: int) -> str:
        """The BigQuery spelling of a type expression, or `?<text>` when it cannot be read."""
        text = text.strip()
        if (defined := self._last(table=self.types, name=text, at=at)) is not None:
            return self.type_of(text=defined, at=at)
        if text in GOOGLESQL_ARG_KINDS:
            return GOOGLESQL_ARG_KINDS[text]
        made: re.Match[str] | None = re.fullmatch(
            r"(?:types::(\w+?)|type_factory->get_(\w+))\(\)", text
        )
        if made:
            word: str = (made.group(1) or made.group(2)).lower()
            if word in GOOGLESQL_FACTORY_TYPES:
                return GOOGLESQL_FACTORY_TYPES[word]
        named: re.Match[str] | None = re.fullmatch(r"(\w+?)(_array)?_type", text)
        if named and named.group(1) in GOOGLESQL_TYPES:
            base: str = GOOGLESQL_TYPES[named.group(1)]
            return f"ARRAY<{base}>" if named.group(2) else base
        return f"{UNREAD_PREFIX}{text}"


def _unread(text: str) -> BuiltinArgument:
    return BuiltinArgument(kind=f"{UNREAD_PREFIX}{text}")


def _code_only(text: str) -> str:
    """The text without comments and with raw strings emptied, so brackets balance."""
    out: list[str] = []
    index: int = 0
    while index < len(text):
        raw: re.Match[str] | None = _RAW_STRING.match(text, index)
        if raw:
            index = text.index(f'){raw.group(1)}"', raw.end()) + len(raw.group(1)) + 2
            out.append('""')
        elif text[index] == _QUOTE:
            end: int = _string_end(text=text, start=index)
            out.append(text[index:end])
            index = end
        elif text.startswith("//", index):
            newline: int = text.find("\n", index)
            index = len(text) if newline < 0 else newline
        elif text.startswith("/*", index):
            index = text.index("*/", index) + 2
        else:
            out.append(text[index])
            index += 1
    return "".join(out)


def _string_end(*, text: str, start: int) -> int:
    index: int = start + 1
    while text[index] != _QUOTE:
        index += 2 if text[index] == _ESCAPE else 1
    return index + 1


def _balanced(*, text: str, start: int) -> tuple[str, int]:
    """The text inside the bracket at `start`, and the index after its closing bracket."""
    depth: int = 0
    index: int = start
    while True:
        char: str = text[index]
        if char == _QUOTE:
            index = _string_end(text=text, start=index)
            continue
        if char in _OPENERS:
            depth += 1
        elif char in _CLOSERS:
            depth -= 1
            if depth == 0:
                return text[start + 1 : index], index + 1
        index += 1


def _split(text: str) -> list[str]:
    """The top-level comma-separated parts of a bracket's contents, stripped."""
    parts: list[str] = []
    depth: int = 0
    current: list[str] = []
    index: int = 0
    while index < len(text):
        char: str = text[index]
        if char == _QUOTE:
            end: int = _string_end(text=text, start=index)
            current.append(text[index:end])
            index = end
            continue
        if char in _OPENERS:
            depth += 1
        elif char in _CLOSERS:
            depth -= 1
        if char == _SEPARATOR and depth == 0:
            parts.append("".join(current).strip())
            current = []
        else:
            current.append(char)
        index += 1
    if "".join(current).strip():
        parts.append("".join(current).strip())
    return parts
