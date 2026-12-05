"""The documented argument types of catalogued function forms, from GoogleSQL's signature table."""

from __future__ import annotations

import re
import tomllib
from pathlib import Path
from typing import cast

from scripts.grammar_catalogue._helpers.toml_out import tables_text
from scripts.grammar_catalogue.types import Row
from scripts.syntax_catalogue_bigquery.constants import (
    GOOGLESQL_COMMIT,
    GOOGLESQL_REPOSITORY,
    GOOGLESQL_TAG,
)
from scripts.syntax_obligations_bigquery._helpers.googlesql import (
    file_sha256,
    read_functions,
    source_files,
)
from scripts.syntax_obligations_bigquery.constants import (
    CALL_KIND,
    CATALOGUE_DIR,
    FORM_PREFIX,
    GOOGLESQL_COMMON_DIR,
    MODIFIER_SKIP,
    MODIFIER_TYPES,
    NOT_BIGQUERY_TYPES,
    OPERAND_SEPARATOR,
    SIGNATURE_FAMILY,
    SIGNATURES_HEADER,
    UNMATCHED_REASONS,
    UNREAD_PREFIX,
)
from scripts.syntax_obligations_bigquery.models import (
    BuiltinArgument,
    BuiltinFunction,
    BuiltinSignature,
    CallOperand,
)

_CALL: re.Pattern[str] = re.compile(r"^\s*((?:[A-Za-z_]\w*\s*\.\s*)*[A-Za-z_]\w*)\s*\(")
_SAFE: str = "safe."
_REPEAT: str = "..."
_NAMED: str = "=>"
_OPEN: str = "("
_CLOSE: str = ")"
_COMMA: str = ","
_ALTERNATIVE: str = "|"
_KEYWORD_DISTANCE: int = 2


def signatures_text(*, googlesql: Path, root: Path) -> str:
    """signatures.toml as the pinned GoogleSQL checkout and the catalogue give it."""
    files: list[Path] = source_files(googlesql / GOOGLESQL_COMMON_DIR)
    builtins: dict[str, list[BuiltinFunction]] = {}
    for path in files:
        for function in read_functions(path=path, relative=str(path.relative_to(googlesql))):
            for name in (function.name, *function.aliases):
                builtins.setdefault(name, []).append(function)
    forms: list[Row] = []
    unmatched: list[Row] = []
    for form in _call_forms(root):
        grammar: list[str] = [str(line) for line in cast("list[object]", form["grammar"])]
        call: str = _call_name(grammar[0])
        found: list[BuiltinFunction] = builtins.get(call, [])
        row, reason = _typed_form(form=form, call=call, found=found)
        if row:
            forms.append(row)
        if reason:
            unmatched.append({"id": form["id"], "function": call, "reason": reason})
    source: Row = {
        "repository": GOOGLESQL_REPOSITORY,
        "tag": GOOGLESQL_TAG,
        "commit": GOOGLESQL_COMMIT,
    }
    file_rows: list[Row] = [
        {"path": str(path.relative_to(googlesql)), "sha256": file_sha256(path)} for path in files
    ]
    return tables_text(
        header=SIGNATURES_HEADER,
        tables=[
            ("source", [source]),
            ("file", file_rows),
            ("form", forms),
            ("unmatched", unmatched),
        ],
    )


def _call_forms(root: Path) -> list[dict[str, object]]:
    path: Path = root / CATALOGUE_DIR / f"{SIGNATURE_FAMILY}.toml"
    return [
        form
        for form in tomllib.loads(path.read_text())["form"]
        if form["kind"] == CALL_KIND
        and str(form["id"]).startswith(f"{FORM_PREFIX}.{SIGNATURE_FAMILY}.")
    ]


def _call_name(line: str) -> str:
    match: re.Match[str] | None = _CALL.match(line)
    name: str = re.sub(r"\s+", "", match.group(1)).lower() if match else ""
    return name.removeprefix(_SAFE)


def _typed_form(
    *, form: dict[str, object], call: str, found: list[BuiltinFunction]
) -> tuple[Row, str]:
    """The form's row of typed operands, and the reason any part of it stays by hand."""
    if not found:
        return {}, UNMATCHED_REASONS["no_builtin"]
    signatures: list[BuiltinSignature] = []
    for function in found:
        for signature in function.signatures:
            if not any(_not_bigquery(argument.kind) for argument in signature.arguments):
                signatures.append(signature)
    if not signatures:
        return {}, UNMATCHED_REASONS["no_signature"]
    operands: dict[str, list[str]] = {}
    grammar: list[str] = [str(line) for line in cast("list[object]", form["grammar"])]
    for line in grammar:
        for operand in call_operands(line):
            kinds: list[str] = (
                [MODIFIER_TYPES[operand.modifier]]
                if operand.modifier
                else _operand_types(operand=operand, signatures=signatures)
            )
            for kind in kinds:
                if kind not in operands.setdefault(operand.name, []):
                    operands[operand.name].append(kind)
    typed: dict[str, list[str]] = {}
    for name, kinds in operands.items():
        typed[name] = [kind for kind in kinds if not kind.startswith(UNREAD_PREFIX)]
    unread: list[str] = sorted(name for name, kinds in typed.items() if not kinds)
    row: Row = {
        "id": form["id"],
        "function": call,
        "path": found[0].path,
        "line": found[0].line,
        "signatures": [_signature_text(signature) for signature in signatures],
        "operands": [
            f"{name}{OPERAND_SEPARATOR}{' | '.join(kinds)}"
            for name, kinds in typed.items()
            if kinds
        ],
    }
    reason: str = f"{UNMATCHED_REASONS['unread']}: {', '.join(unread)}" if unread else ""
    return row, reason


def _not_bigquery(kind: str) -> bool:
    return any(re.search(rf"\b{name}\b", kind) for name in NOT_BIGQUERY_TYPES)


def call_operands(line: str) -> list[CallOperand]:
    """The placeholders written as call arguments of a grammar line, by position or by name."""
    tokens: list[str] = line.split()
    depth: int = 0
    slot: int = 0
    within: int = 0
    widest: int = 0
    found: list[CallOperand] = []
    for index, token in enumerate(tokens):
        if token == _OPEN:
            depth += 1
        elif token == _CLOSE:
            depth -= 1
        elif depth == 1 and token == _COMMA:
            slot += max(widest, 1)
            within = widest = 0
        elif depth == 1 and token == _ALTERNATIVE:
            within = 0
        elif depth == 1 and token.startswith("<") and token.endswith(">"):
            named: bool = index >= _KEYWORD_DISTANCE and tokens[index - 1] == _NAMED
            modifier: str = _modifier(tokens=tokens, index=index)
            found.append(
                CallOperand(
                    name=token.strip("<>").strip().lower(),
                    position=slot + within,
                    keyword=tokens[index - _KEYWORD_DISTANCE].lower() if named else "",
                    repeated=_REPEAT in tokens[index + 1 : index + 3],
                    modifier=modifier,
                )
            )
            if not named and not modifier:
                within += 1
                widest = max(widest, within)
    return found


def _modifier(*, tokens: list[str], index: int) -> str:
    """The aggregate modifier (WHERE, HAVING, ORDER BY, LIMIT) a placeholder follows, or empty."""
    start: int = index - 1
    while start >= 0 and tokens[start].lower() in MODIFIER_SKIP:
        start -= 1
    spans: list[str] = [
        " ".join(tokens[start - size + 1 : start + 1]).lower()
        for size in (2, 1)
        if start - size + 1 >= 0
    ]
    return next((words for words in spans if words in MODIFIER_TYPES), "")


def _operand_types(*, operand: CallOperand, signatures: list[BuiltinSignature]) -> list[str]:
    kinds: list[str] = []
    for signature in signatures:
        argument: BuiltinArgument | None = _argument_at(operand=operand, signature=signature)
        if argument and argument.kind not in kinds:
            kinds.append(argument.kind)
    return kinds


def _argument_at(*, operand: CallOperand, signature: BuiltinSignature) -> BuiltinArgument | None:
    if operand.keyword:
        return next((a for a in signature.arguments if a.name == operand.keyword), None)
    positional: list[BuiltinArgument] = [a for a in signature.arguments if not a.named_only]
    if operand.position < len(positional):
        return positional[operand.position]
    repeated: list[BuiltinArgument] = [a for a in positional if a.repeated]
    if repeated:
        return repeated[(operand.position - positional.index(repeated[0])) % len(repeated)]
    return None


def _signature_text(signature: BuiltinSignature) -> str:
    return f"{signature.function_id}({', '.join(_argument_text(a) for a in signature.arguments)})"


def _argument_text(argument: BuiltinArgument) -> str:
    text: str = f"{argument.name} => {argument.kind}" if argument.named_only else argument.kind
    if argument.repeated:
        return f"[{text}, ...]"
    return f"[{text}]" if argument.optional else text
