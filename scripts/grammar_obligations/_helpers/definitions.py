"""The keyword choices inside a named definition, and the operand written taking each branch."""

from __future__ import annotations

from collections.abc import Iterator

from scripts.grammar_obligations._helpers.grammar import parse, placeholder_name, render
from scripts.grammar_obligations.constants import (
    CLOSE_PAREN,
    CLOSERS,
    MIN_KEYWORD_BRANCHES,
    NODE_CHOICE,
    NODE_OPTIONAL,
    NODE_TOKEN,
    OPEN_CHOICE,
    OPEN_OPTIONAL,
    OPEN_PAREN,
    TOKEN_KEYWORD,
)
from scripts.grammar_obligations.models import Node
from scripts.grammar_obligations.types import NodePath as Path


def definition_branches(
    *, name: str, definitions: dict[str, str]
) -> list[tuple[tuple[str, str], str, str]]:
    """(key, label, operand) for each keyword-led branch of a choice `name`'s definition reaches.

    The label is the branch's leading keywords, after the nested definition's name when the
    choice is in one; the key is the definition and branch, the same wherever the definition
    is reached; the operand is the definition's grammar taking that branch, with every
    option and nested definition on the way to it written out.
    """
    body: tuple[Node, ...] = parse(definitions[name])
    expanded: dict[int, tuple[Node, ...]] = {}
    found: list[tuple[tuple[str, str], str, str]] = []
    for path, owner, choice in _keyword_choices(
        nodes=body, definitions=definitions, stack=(name,), path=(), expanded=expanded
    ):
        for index, branch in enumerate(choice.branches):
            if not _keyword_led(branch) or not _balanced(branch):
                continue
            lead: str = " ".join(_leading_keywords(branch))
            label: str = lead if owner == name else f"<{owner}> {lead}"
            text: str = _written(
                nodes=body,
                path=path,
                choice=choice,
                index=index,
                expanded=expanded,
                definitions=definitions,
                stack=(name,),
            )
            found.append(((owner, render(branch)), label, text))
    return found


def _keyword_choices(
    *,
    nodes: tuple[Node, ...],
    definitions: dict[str, str],
    stack: tuple[str, ...],
    path: Path,
    expanded: dict[int, tuple[Node, ...]],
) -> Iterator[tuple[Path, str, Node]]:
    """Each choice with keyword-led branches, in grammar order, with its path and definition."""
    for node in nodes:
        if node.kind in (NODE_CHOICE, NODE_OPTIONAL):
            if sum(map(_keyword_led, node.branches)) >= MIN_KEYWORD_BRANCHES:
                yield path, stack[-1], node
            for branch in node.branches:
                yield from _keyword_choices(
                    nodes=branch,
                    definitions=definitions,
                    stack=stack,
                    path=(*path, node),
                    expanded=expanded,
                )
            continue
        name: str = placeholder_name(node)
        if name in definitions and name not in stack:
            expanded[id(node)] = parse(definitions[name])
            yield from _keyword_choices(
                nodes=expanded[id(node)],
                definitions=definitions,
                stack=(*stack, name),
                path=(*path, node),
                expanded=expanded,
            )


def _written(  # noqa: PLR0913
    *,
    nodes: tuple[Node, ...],
    path: Path,
    choice: Node,
    index: int,
    expanded: dict[int, tuple[Node, ...]],
    definitions: dict[str, str],
    stack: tuple[str, ...],
) -> str:
    """`nodes` as grammar text: `choice` as its branch `index`, each node on `path` opened.

    A named definition off the path is written as its own grammar, so the renderer fills its
    parts rather than the whole operand.
    """
    pieces: list[str] = []
    for node in nodes:
        name: str = placeholder_name(node)
        if node is choice:
            pieces.append(
                _written(
                    nodes=node.branches[index],
                    path=(),
                    choice=choice,
                    index=index,
                    expanded=expanded,
                    definitions=definitions,
                    stack=stack,
                )
            )
        elif path and node is path[0]:
            target: Node = path[1] if len(path) > 1 else choice
            inner: tuple[Node, ...] = (
                expanded[id(node)]
                if node.kind == NODE_TOKEN
                else next(b for b in node.branches if any(n is target for n in b))
            )
            pieces.append(
                _written(
                    nodes=inner,
                    path=path[1:],
                    choice=choice,
                    index=index,
                    expanded=expanded,
                    definitions=definitions,
                    stack=(*stack, name) if name else stack,
                )
            )
        elif node.kind in (NODE_CHOICE, NODE_OPTIONAL):
            branches: list[str] = [
                _written(
                    nodes=branch,
                    path=(),
                    choice=choice,
                    index=index,
                    expanded=expanded,
                    definitions=definitions,
                    stack=stack,
                )
                for branch in node.branches
            ]
            opener: str = OPEN_OPTIONAL if node.kind == NODE_OPTIONAL else OPEN_CHOICE
            pieces.append(f"{opener} {' | '.join(branches)} {CLOSERS[opener]}")
        elif name in definitions and name not in stack:
            pieces.append(
                _written(
                    nodes=parse(definitions[name]),
                    path=(),
                    choice=choice,
                    index=index,
                    expanded=expanded,
                    definitions=definitions,
                    stack=(*stack, name),
                )
            )
        else:
            pieces.append(render((node,)))
    return " ".join(piece for piece in pieces if piece)


def _balanced(branch: tuple[Node, ...]) -> bool:
    """Whether the branch's parentheses pair up; a page's stray bar can split a group."""
    words: list[str] = render(branch).split()
    return words.count(OPEN_PAREN) == words.count(CLOSE_PAREN)


def _keyword_led(branch: tuple[Node, ...]) -> bool:
    return bool(branch) and branch[0].kind == NODE_TOKEN and branch[0].token_kind == TOKEN_KEYWORD


def _leading_keywords(branch: tuple[Node, ...]) -> list[str]:
    words: list[str] = []
    for node in branch:
        if node.kind != NODE_TOKEN or node.token_kind != TOKEN_KEYWORD:
            break
        words.append(node.text)
    return words
