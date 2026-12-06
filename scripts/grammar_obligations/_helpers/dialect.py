"""The shared dialect config, and the writes to shared names a dialect must not make."""

from __future__ import annotations

import ast
from pathlib import Path

from scripts.grammar_obligations._helpers import derive, ids, obligations, render
from scripts.grammar_obligations.classes.renderer import Renderer
from scripts.grammar_obligations.classes.walk import Walk
from scripts.grammar_obligations.constants import (
    BARE_VALUE_CLASS,
    CASED_KEYWORD,
    CLASS_RULES,
    CLAUSE_CALLEES,
    FAMILY_STYLES,
    FILL_CLASSES,
    LEXICAL_WRONG,
    LEXICALLY_DISTINCT_WRONG_FILL,
    MUTATORS,
    ONE_OF_OPTIONS,
    POSITION_CLAUSES,
    POSITION_WORDS,
    QUOTE_MIXED_CASE,
    REPEAT_FILLS,
    REPEATED_ITEMS,
    RESERVED_WORD,
    SETATTR,
    SHARED_PACKAGE,
    TEMPLATE_OPERANDS,
    TOKEN,
)
from scripts.grammar_obligations.models import DialectConfig, FormStyle


def shared_config() -> DialectConfig:
    """The shared tokens, classes, fills, styles and root readers, before any dialect's own."""
    return DialectConfig(
        token=TOKEN,
        class_rules=CLASS_RULES,
        cased_keyword=CASED_KEYWORD,
        template_operands=TEMPLATE_OPERANDS,
        repeated_items=REPEATED_ITEMS,
        fill_classes=FILL_CLASSES,
        bare_value_class=BARE_VALUE_CLASS,
        clause_callees=CLAUSE_CALLEES,
        quote_mixed_case=QUOTE_MIXED_CASE,
        one_of_options=ONE_OF_OPTIONS,
        repeat_fills=dict(REPEAT_FILLS),
        reserved_word=RESERVED_WORD,
        position_clauses=POSITION_CLAUSES,
        position_words=POSITION_WORDS,
        lexical_wrong=dict(LEXICAL_WRONG),
        lexically_distinct_wrong_fill=dict(LEXICALLY_DISTINCT_WRONG_FILL),
        family_styles={family: dict(styles) for family, styles in FAMILY_STYLES.items()},
        walk=Walk,
        renderer=Renderer,
        class_note=derive.class_note,
        derive_trees=derive.derive_trees,
        grammar_read=obligations._grammar_read,  # noqa: SLF001
        definitions=obligations._definitions,  # noqa: SLF001
        suppressions=obligations.suppressions,
        suppressed=obligations._suppressed,  # noqa: SLF001
        limit_drafts=obligations.limit_drafts,
        existing_ids=ids.existing_ids,
        style_of=render.style_of,
    )


def with_styles(
    *, config: DialectConfig, styles: dict[str, dict[str, FormStyle]]
) -> dict[str, dict[str, FormStyle]]:
    """The config's family styles with a dialect's own prefix styles added to each family."""
    merged: dict[str, dict[str, FormStyle]] = {
        family: dict(found) for family, found in config.family_styles.items()
    }
    for family, own in styles.items():
        merged.setdefault(family, {}).update(own)
    return merged


def shared_writes(source: str) -> list[str]:
    """Each global statement, and each set, delete or in-place change of a shared package name."""
    tree: ast.Module = ast.parse(source)
    shared: set[str] = set()
    for node in ast.walk(tree):
        if isinstance(node, ast.ImportFrom) and (node.module or "").startswith(SHARED_PACKAGE):
            shared.update(alias.asname or alias.name for alias in node.names)
        elif isinstance(node, ast.Import):
            shared.update(
                (alias.asname or alias.name).split(".")[0]
                for alias in node.names
                if alias.name.startswith(SHARED_PACKAGE)
            )
    return [
        f"{node.lineno}: {ast.unparse(node)}"
        for node in ast.walk(tree)
        if isinstance(node, ast.stmt | ast.expr)
        and (isinstance(node, ast.Global) or not shared.isdisjoint(_written_roots(node)))
    ]


def _written_roots(node: ast.AST) -> set[str]:
    """The name each chain a statement or call writes in place starts from."""
    return {_root(target) for target in _written(node)}


def _written(node: ast.AST) -> list[ast.expr]:
    """Attribute, item and in-place targets, setattr's object, or what a mutating call changes."""
    if isinstance(node, ast.Assign | ast.Delete):
        return [target for target in _unpacked(node.targets) if not isinstance(target, ast.Name)]
    if isinstance(node, ast.AnnAssign | ast.For):
        return [target for target in _unpacked([node.target]) if not isinstance(target, ast.Name)]
    if isinstance(node, ast.AugAssign):
        return [node.target]
    if isinstance(node, ast.Call) and isinstance(node.func, ast.Name):
        return node.args[:1] if node.func.id == SETATTR else []
    if isinstance(node, ast.Call) and isinstance(node.func, ast.Attribute):
        return [node.func.value] if node.func.attr in MUTATORS else []
    return []


def _unpacked(targets: list[ast.expr]) -> list[ast.expr]:
    """Each target inside tuple, list and starred targets."""
    found: list[ast.expr] = []
    for target in targets:
        if isinstance(target, ast.Tuple | ast.List):
            found += _unpacked(target.elts)
        elif isinstance(target, ast.Starred):
            found += _unpacked([target.value])
        else:
            found.append(target)
    return found


def _root(node: ast.expr) -> str:
    """The name an attribute, item or call chain starts from."""
    while isinstance(node, ast.Attribute | ast.Subscript | ast.Call):
        node = node.func if isinstance(node, ast.Call) else node.value
    return node.id if isinstance(node, ast.Name) else ""


def tree_writes(*, root: Path, directory: str) -> dict[str, list[str]]:
    """Each module under the directory that writes a shared name, with what it writes."""
    writes: dict[str, list[str]] = {}
    for path in sorted((root / directory).rglob("*.py")):
        found: list[str] = shared_writes(path.read_text())
        if found:
            writes[str(path.relative_to(root))] = found
    return writes
