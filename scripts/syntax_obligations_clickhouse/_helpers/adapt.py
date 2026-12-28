"""Point the shared obligation builder at the ClickHouse root (see the root README)."""

from __future__ import annotations

import dataclasses
import json
import tomllib
from collections.abc import Callable
from pathlib import Path

from scripts.grammar_obligations._helpers import derive, ids, obligations
from scripts.grammar_obligations._helpers.dialect import shared_config, with_styles
from scripts.grammar_obligations._helpers.render import names_form, stem_length
from scripts.grammar_obligations.constants import (
    ACTION_HAND,
    HAND_CASE_KEYS,
    IDENTIFIER_RESERVED,
    PAIR_SIZE,
    SIBLING_MARKER,
)
from scripts.grammar_obligations.exceptions import ObligationError
from scripts.grammar_obligations.models import DialectConfig, Draft, FormStyle, Spec
from scripts.grammar_obligations.types import Key, Row
from scripts.syntax_obligations_clickhouse.classes.renderer import ClickHouseRenderer
from scripts.syntax_obligations_clickhouse.classes.walk import ClickHouseWalk
from scripts.syntax_obligations_clickhouse.constants import (
    CH_CASED_KEYWORD,
    CH_CLASS_RULES,
    CH_REPEAT_FILLS,
    CH_TOKEN,
    ELISIONS,
    FAMILIES,
    FAMILY_CONTEXTS,
    FILLS,
    FORM_CONTEXTS,
    FORM_ELISIONS,
    FORM_FILLS,
    FORM_PREFIX,
    FORM_QUALIFIERS,
    KEYWORD_NOTE,
    RETIRED_FILE,
    RETIRED_KIND,
)

_shared_existing_ids: Callable[[Path], dict[Key, str]] = ids.existing_ids


def _longest(*, form: str, keys: set[str]) -> str:
    """The longest key that is a prefix of the form, or the empty string."""
    owners: list[str] = [key for key in keys if names_form(key=key, form=form)]
    return max(owners, key=stem_length) if owners else ""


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
        qualify=FORM_QUALIFIERS.get(form, {}),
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
        return derive.class_note(label=label, description=description, placeholder=placeholder)
    return KEYWORD_NOTE


def clickhouse_config() -> DialectConfig:
    """The shared config with the ClickHouse styles, tokens, classes, cased names and limits."""
    shared: DialectConfig = shared_config()
    styles: dict[str, dict[str, FormStyle]] = {}
    for family in FAMILIES:
        styles[family] = {
            f"{FORM_PREFIX}.{family}.": style(form="", family=family),
            **{
                form: style(form=form.removesuffix(SIBLING_MARKER), family=family)
                for form in {*FORM_CONTEXTS, *FORM_FILLS, *FORM_ELISIONS, *FORM_QUALIFIERS}
                if form.startswith(f"{FORM_PREFIX}.{family}.")
            },
        }
    return dataclasses.replace(
        shared,
        token=CH_TOKEN,
        class_rules=(*CH_CLASS_RULES, *shared.class_rules),
        cased_keyword=CH_CASED_KEYWORD,
        repeat_fills={**shared.repeat_fills, **CH_REPEAT_FILLS},
        family_styles=with_styles(config=shared, styles=styles),
        walk=ClickHouseWalk,
        renderer=ClickHouseRenderer,
        class_note=ch_class_note,
        limit_drafts=ch_limit_drafts,
        existing_ids=ch_existing_ids,
    )
