"""The documented argument types of catalogued function forms, from GoogleSQL's signature table.

Each catalogued `call` form of the functions family is matched by its call name (without a
`SAFE.` prefix) to the GoogleSQL built-in of that name or alias. Each placeholder written as a
call argument of the form's grammar is then given the types the matched signatures take at its
position (or under its name, for `name => <x>`). Signatures that use a type BigQuery does not
have are left out. A form with no matching built-in, or whose operands get no readable type, is
listed as unmatched with its reason, and its fills stay by hand.
"""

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
    signatures: list[BuiltinSignature] = [
        signature
        for function in found
        for signature in function.signatures
        if not any(_not_bigquery(argument.kind) for argument in signature.arguments)
    ]
    if not signatures:
        return {}, UNMATCHED_REASONS["no_signature"]
    operands: dict[str, list[str]] = {}
    grammar: list[str] = [str(line) for line in cast("list[object]", form["grammar"])]
    for line in grammar:
        for operand in call_operands(line):
            for kind in _operand_types(operand=operand, signatures=signatures):
                if kind not in operands.setdefault(operand.name, []):
                    operands[operand.name].append(kind)
    typed: dict[str, list[str]] = {
        name: [kind for kind in kinds if not kind.startswith(UNREAD_PREFIX)]
        for name, kinds in operands.items()
    }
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
    """The placeholders written as call arguments of a grammar line, by position or by name.

    Positions count GoogleSQL's arguments: a comma starts the next one, and a second placeholder
    between two commas (`INTERVAL <n> <part>`) is the argument after the first; an alternative
    (`|`) starts the slot's count again.
    """
    tokens: list[str] = line.split()
    depth: int = 0
    slot: int = 0
    within: int = 0
    widest: int = 0
    found: list[CallOperand] = []
    for index, token in enumerate(tokens):
        if token == "(":
            depth += 1
        elif token == ")":
            depth -= 1
        elif depth == 1 and token == ",":
            slot += max(widest, 1)
            within = widest = 0
        elif depth == 1 and token == "|":
            within = 0
        elif depth == 1 and token.startswith("<") and token.endswith(">"):
            named: bool = index >= 2 and tokens[index - 1] == _NAMED  # noqa: PLR2004
            found.append(
                CallOperand(
                    name=token.strip("<>").strip().lower(),
                    position=slot + within,
                    keyword=tokens[index - 2].lower() if named else "",
                    repeated=_REPEAT in tokens[index + 1 : index + 3],
                )
            )
            if not named:
                within += 1
                widest = max(widest, within)
    return found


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
