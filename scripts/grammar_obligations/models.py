"""Syntax obligation models: the grammar tree, obligation records and case rendering."""

from __future__ import annotations

import re
from collections.abc import Callable, Mapping
from dataclasses import dataclass, field
from typing import Any

from scripts.grammar_obligations.types import RendererClass, WalkClass


@dataclass(frozen=True)
class Node:
    """A grammar token, or an optional `[ ... ]` or choice `{ a | b }` holding branches."""

    kind: str
    text: str
    branches: tuple[tuple[Node, ...], ...] = ()
    token_kind: str = ""


@dataclass(frozen=True)
class Spec:
    """A case recipe: an action on `node` (an `id()`) reached via `path` options and `chosen`."""

    action: str
    production: int = 0
    node: int = 0
    path: frozenset[int] = frozenset()
    payload: str = ""
    chosen: tuple[tuple[int, int], ...] = ()
    expect: str = "accept"
    stage: str = ""


@dataclass(frozen=True)
class Draft:
    """An obligation before its id is assigned; pair holds two option or alternative targets."""

    form: str
    kind: str
    target: str
    note: str
    anchor: str = ""
    depths: tuple[int, ...] = ()
    pair: tuple[str, str] | tuple[()] = ()
    required: bool = True
    spec: Spec | None = field(default=None, compare=False)
    arity: bool = False


@dataclass(frozen=True)
class FormStyle:
    """How a family wraps, fills, declares and opens what one form names to make a submission."""

    prefix: str
    suffix: str
    fills: dict[str, str] = field(default_factory=dict)
    clauses: dict[str, str] = field(default_factory=dict)
    uses: dict[str, str] = field(default_factory=dict)
    opens: str = ""
    elisions: dict[str, str] = field(default_factory=dict)
    literal_fills: dict[str, str] = field(default_factory=dict)
    default_label: str = "l0"
    terminate: bool = True
    embedded: bool = False
    observe_empty_properties: bool = False
    qualify: dict[str, str] = field(default_factory=dict)
    qualify_references: bool = False
    references: dict[str, frozenset[str]] = field(default_factory=dict)
    """Per clause word, the placeholders that inside its parentheses name something declared before.

    Such a placeholder writes the first value it wrote, in a later list item or another branch too,
    as `METRICS ( v1 . m1 AS 1 , v1 . m2 AS 2 )` names the one table `TABLES ( v1 )` declares."""
    distinct_list_items: bool = False
    """A `[ , ... ]` continues its list with the next branch, even one that holds placeholders.

    The list's item is matched to the choice rendered last, also when that choice's text only ends
    with the item. Where an earlier choice ends with the same fill as the item, the list continues
    with that choice's other branch instead: forced on for Postgres, `GRANT ... ON SEQUENCE v1 TO
    v1 [ , ... ]` continued the role list with `ALL SEQUENCES IN SCHEMA v1`. Measure a dialect's
    cases with the flag on before setting it there."""


@dataclass(frozen=True)
class Rendered:
    """A submission: accept (no syntax error), reject (a syntax error) or observe, and a stage."""

    sql: str
    expect: str
    stage: str = ""
    documented: bool = False
    intent: str = ""
    """The expect an observed rendering replaced, which says whether the case is a positive."""
    repeats: str = ""
    """A list item naming an identifier that the rendering writes twice, under distinct items."""


@dataclass(frozen=True)
class ReceiptView:
    """Receipt phases by (case_id, sql_sha256) and settlements by case, sql, setup, session."""

    phases: dict[tuple[str, str], str]
    settlements: dict[tuple[str, str, str, str], tuple[str, str]]


@dataclass(frozen=True)
class Choices:
    """The rendering choices for one case."""

    full: bool = False
    path: frozenset[int] = frozenset()
    branch: dict[int, int] = field(default_factory=dict)
    replace: dict[int, str] = field(default_factory=dict)
    expand: dict[int, str] = field(default_factory=dict)
    drop: frozenset[int] = frozenset()
    quote: str = ""
    absent: int = 0


@dataclass(frozen=True)
class DialectConfig:
    """How one dialect reads its grammar, classes its operands, writes cases and reads its root."""

    token: re.Pattern[str]
    class_rules: tuple[tuple[re.Pattern[str], str], ...]
    cased_keyword: re.Pattern[str] | None
    template_operands: bool
    repeated_items: bool
    fill_classes: bool
    bare_value_class: str
    clause_callees: frozenset[str]
    quote_mixed_case: bool
    one_of_options: bool
    repeat_fills: Mapping[tuple[str, str], str]
    reserved_word: str
    position_clauses: frozenset[tuple[str, ...]]
    position_words: frozenset[str]
    lexical_wrong: Mapping[str, str]
    lexically_distinct_wrong_fill: Mapping[str, str]
    family_styles: Mapping[str, Mapping[str, FormStyle]]
    walk: WalkClass
    renderer: RendererClass
    class_note: Callable[..., str]
    derive_trees: Callable[..., Any]
    grammar_read: Callable[..., list[str]]
    definitions: Callable[..., dict[str, str]]
    suppressions: Callable[..., list[dict[str, Any]]]
    suppressed: Callable[..., bool]
    limit_drafts: Callable[..., list[Draft]]
    existing_ids: Callable[..., dict[tuple[str, str, str, str, str], str]]
    style_of: Callable[..., FormStyle]
