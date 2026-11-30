"""Point the shared obligation builder at the ClickHouse root (see the root README)."""

from __future__ import annotations

import dataclasses
import json
import re
import tomllib
from collections.abc import Callable
from pathlib import Path

from scripts.grammar_obligations import constants as shared
from scripts.grammar_obligations._helpers import derive, grammar, ids, obligations
from scripts.grammar_obligations.classes import renderer, walk
from scripts.grammar_obligations.classes.renderer import Renderer
from scripts.grammar_obligations.classes.walk import Walk
from scripts.grammar_obligations.constants import (
    ACTION_HAND,
    ACTION_RESERVED_WORD,
    EXPECT_ACCEPT,
    HAND_CASE_KEYS,
    IDENTIFIER_CLASS,
    IDENTIFIER_RESERVED,
    PAIR_SIZE,
)
from scripts.grammar_obligations.exceptions import ObligationError
from scripts.grammar_obligations.models import Draft, FormStyle, Node, Rendered, Spec
from scripts.grammar_obligations.types import Key, Row
from scripts.syntax_obligations_clickhouse.constants import (
    CH_CASED_KEYWORD,
    CH_CLASS_RULES,
    CH_REPEAT_FILLS,
    CH_TOKEN,
    ELISIONS,
    FAMILIES,
    FAMILY_CONTEXTS,
    FILLS,
    FORM_CLASSES,
    FORM_CONTEXTS,
    FORM_ELISIONS,
    FORM_FILLS,
    FORM_PREFIX,
    KEYWORD_NOTE,
    NAME_WRONG,
    NAME_WRONG_FILL,
    RETIRED_FILE,
    RETIRED_KIND,
)

_shared_existing_ids: Callable[[Path], dict[Key, str]] = ids.existing_ids
_shared_class_rules: tuple[tuple[re.Pattern[str], str], ...] = grammar.CLASS_RULES
_shared_submissions: Callable[..., list[Rendered]] = Renderer.submissions
_shared_walk_token: Callable[..., None] = Walk.token
_shared_class_note: Callable[..., str] = derive._class_note  # noqa: SLF001


def _longest(*, form: str, keys: set[str]) -> str:
    """The longest key that is a prefix of the form, or the empty string."""
    owners: list[str] = [key for key in keys if form.startswith(key)]
    return max(owners, key=len) if owners else ""


def style(*, form: str, family: str) -> FormStyle:
    """The submission style of a family prefix or of one form, by its longest matching keys."""
    context_key: str = _longest(form=form, keys=set(FORM_CONTEXTS))
    context: tuple[str, str] = (
        FORM_CONTEXTS[context_key] if context_key else FAMILY_CONTEXTS[family]
    )
    prefix, suffix = context
    fills_key: str = _longest(form=form, keys=set(FORM_FILLS))
    return FormStyle(
        prefix=prefix,
        suffix=suffix,
        fills={**FILLS, **FORM_FILLS.get(fills_key, {})},
        elisions={**ELISIONS, **FORM_ELISIONS.get(form, {})},
        terminate=False,
    )


def ch_limit_drafts(*, path: Path, family: str, forms: set[str]) -> list[Draft]:
    """The hand-written limits of one family's `ch.` forms, as the shared reader builds them."""
    if not path.exists():
        return []
    drafts: list[Draft] = []
    for row in tomllib.loads(path.read_text()).get("limit", []):
        form: str = str(row["form"])
        if not form.startswith(f"{FORM_PREFIX}.{family}."):
            continue
        if form not in forms:
            raise ObligationError(f"limit on {form}, which is not a catalogued form")
        pair: list[str] = [str(member) for member in row.get("pair", [])]
        drafts.append(
            Draft(
                form=form,
                kind=str(row["kind"]),
                target=str(row.get("target", "")),
                note=str(row["note"]),
                anchor=str(row.get("anchor", "")),
                depths=tuple(int(depth) for depth in row.get("depths", [])),
                pair=(pair[0], pair[1]) if len(pair) == PAIR_SIZE else (),
                required=bool(row.get("required", True)),
                spec=Spec(
                    ACTION_HAND,
                    payload=json.dumps(
                        {key: row[key] for key in HAND_CASE_KEYS if key in row}, sort_keys=True
                    ),
                    expect=obligations._limit_expect(row),  # noqa: SLF001
                ),
            )
        )
    return drafts


def retired_ids(root: Path) -> set[str]:
    """The obligation ids the root has retired; they are never issued again."""
    path: Path = root / RETIRED_FILE
    if not path.exists():
        return set()
    groups: list[Row] = tomllib.loads(path.read_text()).get("retired", [])
    retired: set[str] = set()
    for group in groups:
        retired.update(str(identifier) for identifier in group["ids"])
    return retired


def ch_existing_ids(path: Path) -> dict[Key, str]:
    """The kept ids of one obligations file, plus the root's retired ids under keys no draft has."""
    kept: dict[Key, str] = _shared_existing_ids(path)
    for identifier in retired_ids(path.parent.parent):
        kept[(identifier.rsplit(".", 1)[0], RETIRED_KIND, identifier, "", "")] = identifier
    return kept


def ch_class_note(*, label: str, description: str, placeholder: str) -> str:
    """The shared identifier class note; ClickHouse reserves no keyword (see the README)."""
    if label != IDENTIFIER_RESERVED:
        return _shared_class_note(label=label, description=description, placeholder=placeholder)
    return KEYWORD_NOTE


def ch_submissions(self: object, *, spec: Spec, depths: tuple[int, ...] = ()) -> list[Rendered]:
    """The shared submissions; a keyword in place of a name is accepted unquoted and quoted."""
    found: list[Rendered] = _shared_submissions(self, spec=spec, depths=depths)
    if spec.action != ACTION_RESERVED_WORD:
        return found
    return [dataclasses.replace(item, expect=EXPECT_ACCEPT) for item in found]


def ch_walk_token(self: Walk, *, node: Node, where: str, omission_is_absence: bool) -> None:
    """The shared operand drafts, with the form's operand classes and a number for a wrong name.

    ClickHouse's parser reads a string literal as a name in many places (a cluster, an access
    entity, a table in FROM), so the lexically wrong name is a numeric literal (see the README).
    """
    overrides: dict[str, str] = FORM_CLASSES.get(
        _longest(form=self.form, keys=set(FORM_CLASSES)), {}
    )
    shared_class: Callable[[str], str] = walk.operand_class
    wrong: dict[str, str] = walk.LEXICAL_WRONG
    fill: dict[str, str] = walk.LEXICALLY_DISTINCT_WRONG_FILL
    setattr(walk, "operand_class", lambda name: overrides.get(name) or shared_class(name))  # noqa: B010
    setattr(walk, "LEXICAL_WRONG", {**wrong, IDENTIFIER_CLASS: NAME_WRONG})  # noqa: B010
    setattr(  # noqa: B010
        walk, "LEXICALLY_DISTINCT_WRONG_FILL", {**fill, IDENTIFIER_CLASS: NAME_WRONG_FILL}
    )
    try:
        _shared_walk_token(self, node=node, where=where, omission_is_absence=omission_is_absence)
    finally:
        setattr(walk, "operand_class", shared_class)  # noqa: B010
        setattr(walk, "LEXICAL_WRONG", wrong)  # noqa: B010
        setattr(walk, "LEXICALLY_DISTINCT_WRONG_FILL", fill)  # noqa: B010


def install() -> None:
    """Register the ClickHouse styles, tokens, operand classes, cased names and limit reader."""
    grammar.CLASS_RULES = (*CH_CLASS_RULES, *_shared_class_rules)
    grammar.CASED_KEYWORD = CH_CASED_KEYWORD
    renderer.REPEAT_FILLS.update(CH_REPEAT_FILLS)
    setattr(grammar, "TOKEN", CH_TOKEN)  # noqa: B010
    for family in FAMILIES:
        styles: dict[str, FormStyle] = shared.FAMILY_STYLES.setdefault(family, {})
        styles[f"{FORM_PREFIX}.{family}."] = style(form="", family=family)
        styles.update(
            {
                form: style(form=form, family=family)
                for form in {*FORM_CONTEXTS, *FORM_FILLS, *FORM_ELISIONS}
                if form.startswith(f"{FORM_PREFIX}.{family}.")
            }
        )
    setattr(obligations, "limit_drafts", ch_limit_drafts)  # noqa: B010
    setattr(obligations, "existing_ids", ch_existing_ids)  # noqa: B010
    setattr(Renderer, "submissions", ch_submissions)  # noqa: B010
    setattr(Walk, "token", ch_walk_token)  # noqa: B010
    setattr(derive, "_class_note", ch_class_note)  # noqa: B010
