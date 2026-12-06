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
from scripts.grammar_obligations.models import DialectConfig, Node
from scripts.grammar_obligations.types import NodePath as Path


def definition_branches(
    *, name: str, definitions: dict[str, str], config: DialectConfig
) -> list[tuple[tuple[str, str], str, str]]:
    """(definition and branch, label, operand taking it) per keyword branch `name` reaches."""
    body: tuple[Node, ...] = parse(production=definitions[name], config=config)
    expanded: dict[int, tuple[Node, ...]] = _expansions(
        nodes=body, definitions=definitions, stack=(name,), config=config
    )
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
                config=config,
            )
            found.append(((owner, render(branch)), label, text))
    return found


def _expansions(
    *,
    nodes: tuple[Node, ...],
    definitions: dict[str, str],
    stack: tuple[str, ...],
    config: DialectConfig,
) -> dict[int, tuple[Node, ...]]:
    """The parsed definition of each placeholder under `nodes` that names one not on `stack`."""
    found: dict[int, tuple[Node, ...]] = {}
    for node in nodes:
        for branch in node.branches:
            found.update(
                _expansions(nodes=branch, definitions=definitions, stack=stack, config=config)
            )
        name: str = placeholder_name(node)
        if node.kind == NODE_TOKEN and name in definitions and name not in stack:
            found[id(node)] = parse(production=definitions[name], config=config)
            found.update(
                _expansions(
                    nodes=found[id(node)],
                    definitions=definitions,
                    stack=(*stack, name),
                    config=config,
                )
            )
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
        if id(node) in expanded:
            yield from _keyword_choices(
                nodes=expanded[id(node)],
                definitions=definitions,
                stack=(*stack, placeholder_name(node)),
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
    config: DialectConfig,
) -> str:
    """`nodes` as grammar text: `choice` as branch `index`, `path` opened, definitions inlined."""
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
                    config=config,
                )
            )
        elif path and node is path[0]:
            target: Node = path[1] if len(path) > 1 else choice
            inner: tuple[Node, ...] = (
                expanded[id(node)]
                if node.kind == NODE_TOKEN
                else next(
                    branch for branch in node.branches if _holds(branch=branch, target=target)
                )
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
                    config=config,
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
                    config=config,
                )
                for branch in node.branches
            ]
            opener: str = OPEN_OPTIONAL if node.kind == NODE_OPTIONAL else OPEN_CHOICE
            pieces.append(f"{opener} {' | '.join(branches)} {CLOSERS[opener]}")
        elif name in definitions and name not in stack:
            pieces.append(
                _written(
                    nodes=parse(production=definitions[name], config=config),
                    path=(),
                    choice=choice,
                    index=index,
                    expanded=expanded,
                    definitions=definitions,
                    stack=(*stack, name),
                    config=config,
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


def _holds(*, branch: tuple[Node, ...], target: Node) -> bool:
    """Whether `target` itself, not an equal node, is one of `branch`'s nodes."""
    return any(node is target for node in branch)
