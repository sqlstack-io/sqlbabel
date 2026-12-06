"""Syntax obligation models: the grammar tree, obligation records and case rendering."""

from __future__ import annotations

from dataclasses import dataclass, field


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
