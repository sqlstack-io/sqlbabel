"""Render an obligation's case SQL from its form's grammar trees and its case spec."""

from __future__ import annotations

import tomllib
from collections.abc import Iterable, Mapping
from dataclasses import replace
from pathlib import Path
from types import ModuleType

from scripts.define_qualification.constants import (
    DEFINE_FORM_FILLS,
    DEFINE_QUALIFIED_NAMES,
    SCHEMA_QUALIFIER,
    SCHEMA_REFERENCES,
)
from scripts.grammar_obligations._helpers.qualify import qualified_references
from scripts.grammar_obligations.classes.renderer import Renderer
from scripts.grammar_obligations.constants import (
    ACTION_DROP_NODE,
    ACTION_HAND,
    CATALOGUE_GLOB,
    DECLARED_PREFIX_ENDS,
    EMPTY_CLAUSE,
    EMPTY_LIST,
    EMPTY_PROPERTY_LIST,
    EXPECT_ACCEPT,
    EXPECT_OBSERVE,
    EXPECT_REJECT,
    FORM_ID_SEPARATOR,
    SIBLING_MARKER,
)
from scripts.grammar_obligations.exceptions import ObligationError
from scripts.grammar_obligations.models import DialectConfig, FormStyle, Node, Rendered, Spec


def submissions(
    *,
    config: DialectConfig,
    trees: list[tuple[Node, ...]],
    style: FormStyle,
    spec: Spec,
    depths: tuple[int, ...],
) -> list[Rendered]:
    """A case spec's submissions; empty properties, clauses and `= ( )` lists observed if asked."""
    renderer: Renderer = config.renderer(trees=trees, style=style, config=config)
    rendered: list[Rendered] = renderer.submissions(spec=spec, depths=depths)
    repeating: list[str] = [
        f"{r.sql} repeats {r.repeats}" for r in rendered if r.expect == EXPECT_ACCEPT and r.repeats
    ]
    if repeating:
        raise ObligationError(
            "accept cases that repeat a named list item:\n" + "\n".join(repeating)
        )
    if style.qualify_references:
        rendered = [replace(r, sql=qualified_references(r.sql)) for r in rendered]
    if spec.action == ACTION_HAND:
        return rendered
    return [
        Rendered(r.sql, EXPECT_OBSERVE, r.stage, intent=r.expect, repeats=r.repeats)
        if (
            style.observe_empty_properties
            and (
                EMPTY_PROPERTY_LIST.search(r.sql)
                or (r.expect == EXPECT_ACCEPT and EMPTY_CLAUSE.search(r.sql))
            )
        )
        or (
            r.expect == EXPECT_REJECT
            and spec.action == ACTION_DROP_NODE
            and EMPTY_LIST.search(r.sql)
        )
        else r
        for r in rendered
    ]


def names_form(*, key: str, form: str) -> bool:
    """Whether a form-id key names `form`: itself, an id it heads at a `.`, or a declared prefix."""
    stem: str = key.removesuffix(SIBLING_MARKER)
    if not form.startswith(stem):
        return False
    return (
        form == stem
        or stem != key
        or stem.endswith(DECLARED_PREFIX_ENDS)
        or form[len(stem)] == FORM_ID_SEPARATOR
    )


def marker_problems(*, tables: Mapping[str, Iterable[str]], forms: set[str]) -> list[str]:
    """Each marked key heading no sibling form, and each key a table writes both bare and marked."""
    problems: list[str] = []
    for table, keys in sorted(tables.items()):
        written: set[str] = set(keys)
        for key in sorted(written):
            stem: str = key.removesuffix(SIBLING_MARKER)
            if stem == key:
                continue
            if stem in written:
                problems.append(f"{table}: {stem} is written both bare and marked")
            if not any(
                names_form(key=key, form=form) and not names_form(key=stem, form=form)
                for form in forms
            ):
                problems.append(f"{table}: {key} heads no sibling form")
    return problems


def form_key_tables(*, module: ModuleType, prefix: str) -> dict[str, list[str]]:
    """Every table of `module` keyed by form ids under `prefix`, with those keys as written."""
    tables: dict[str, list[str]] = {}
    for name, table in vars(module).items():
        if not isinstance(table, Mapping):
            continue
        keys: list[str] = [key for key in table if isinstance(key, str) and key.startswith(prefix)]
        if keys:
            tables[name] = keys
    return tables


def catalogue_ids(root: Path) -> set[str]:
    """Every form id the catalogue under `root` lists."""
    ids: set[str] = set()
    for path in sorted((root / "catalogue").glob(CATALOGUE_GLOB)):
        ids.update(row["id"] for row in tomllib.loads(path.read_text()).get("form", []))
    return ids


def stem_length(key: str) -> int:
    """How specific a form-id key is: its length without the sibling marker."""
    return len(key.removesuffix(SIBLING_MARKER))


def style_of(*, config: DialectConfig, family: str, form: str) -> FormStyle:
    """The longest matching form-id prefix style of the family."""
    styles: Mapping[str, FormStyle] = config.family_styles[family]
    best: str = max(
        (prefix for prefix in styles if names_form(key=prefix, form=form)), key=stem_length
    )
    if form not in DEFINE_QUALIFIED_NAMES:
        return styles[best]
    own, qualifier = DEFINE_QUALIFIED_NAMES[form]
    qualify: dict[str, str] = dict.fromkeys(SCHEMA_REFERENCES, SCHEMA_QUALIFIER)
    if own:
        qualify[own] = qualifier
    fills: dict[str, str] = {**styles[best].fills, **DEFINE_FORM_FILLS.get(form, {})}
    return replace(styles[best], qualify=qualify, qualify_references=True, fills=fills)
