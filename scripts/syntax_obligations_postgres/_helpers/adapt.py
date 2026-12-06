"""Point the shared obligation builder at the PostgreSQL root (see the root README)."""

from __future__ import annotations

import dataclasses
import json
import tomllib
from collections.abc import Callable
from pathlib import Path

from scripts.grammar_obligations._helpers import ids, obligations
from scripts.grammar_obligations._helpers.dialect import shared_config, with_styles
from scripts.grammar_obligations._helpers.render import names_form, stem_length
from scripts.grammar_obligations.constants import (
    ACTION_HAND,
    HAND_CASE_KEYS,
    PAIR_SIZE,
    SIBLING_MARKER,
)
from scripts.grammar_obligations.exceptions import ObligationError
from scripts.grammar_obligations.models import DialectConfig, Draft, FormStyle, Spec
from scripts.grammar_obligations.types import Key, Row
from scripts.syntax_obligations_postgres.constants import (
    DEFAULT_ROOT,
    FAMILIES,
    FAMILY_CONTEXTS,
    FILLS,
    FORM_CONTEXTS,
    FORM_ELISIONS,
    FORM_FILLS,
    FORM_PREFIX,
    GRAMMAR_REWRITES,
    PG_CLASS_RULES,
    PG_REPEAT_FILLS,
    PG_TOKEN,
    PROTECTED_TEXT,
    RETIRED_FILE,
    RETIRED_KIND,
    TYPE_FILLS,
    TYPED_FAMILY,
    TYPED_PLACEHOLDER,
)

_shared_grammar_read: Callable[..., list[str]] = obligations._grammar_read  # noqa: SLF001
_shared_existing_ids: Callable[[Path], dict[Key, str]] = ids.existing_ids


def typed_fills(*, root: Path) -> dict[str, str]:
    """Each `<argument type>` placeholder of the function catalogue, filled by its type."""
    catalogue: Row = tomllib.loads((root / "catalogue" / f"{TYPED_FAMILY}.toml").read_text())
    fills: dict[str, str] = {}
    for form in catalogue.get("form", []):
        for line in form.get("grammar", []):
            read: str = f"{line} {_rewritten(_upper_bare_words(line))}"
            for placeholder in (found.lower() for found in TYPED_PLACEHOLDER.findall(read)):
                words: list[str] = placeholder.split()
                types: list[str] = [" ".join(words[start:]) for start in range(1, len(words))]
                fill: str | None = next((TYPE_FILLS[t] for t in types if t in TYPE_FILLS), None)
                if fill is not None:
                    fills[placeholder] = fill
    return fills


def style(*, form: str, family: str, typed: dict[str, str] | None = None) -> FormStyle:
    """The submission style of a family prefix or of one form, by its longest context prefix."""
    owners: list[str] = [key for key in FORM_CONTEXTS if names_form(key=key, form=form)]
    context: tuple[str, str] = (
        FORM_CONTEXTS[max(owners, key=stem_length)] if owners else FAMILY_CONTEXTS[family]
    )
    prefix, suffix = context
    return FormStyle(
        prefix=prefix,
        suffix=suffix,
        fills={**(typed or {}), **FILLS, **FORM_FILLS.get(form, {})},
        elisions=FORM_ELISIONS.get(form, {}),
        terminate=False,
        distinct_list_items=True,
    )


def pg_limit_drafts(*, path: Path, family: str, forms: set[str]) -> list[Draft]:
    """The hand-written limits of one family's `pg.` forms, as the shared reader builds them."""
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


def pg_grammar_read(*, form: Row, readings: dict[str, Row]) -> list[str]:
    """The shared grammar read, a form's bare words upper-cased unless it has a reading."""
    lines: list[str] = _shared_grammar_read(form=form, readings=readings)
    if str(form["id"]) in readings:
        return lines
    return [_rewritten(_upper_bare_words(line)) for line in lines]


def _rewritten(line: str) -> str:
    """The line with each documented-list spelling the renderer cannot copy written out."""
    for pattern, replacement in GRAMMAR_REWRITES:
        line = pattern.sub(replacement, line)
    return line


def _upper_bare_words(line: str) -> str:
    """The line with everything outside placeholders and quoted text in upper case."""
    parts: list[str] = PROTECTED_TEXT.split(line)
    return "".join(part if PROTECTED_TEXT.fullmatch(part) else part.upper() for part in parts)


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


def pg_existing_ids(path: Path) -> dict[Key, str]:
    """The kept ids of one obligations file, plus the root's retired ids under keys no draft has."""
    kept: dict[Key, str] = _shared_existing_ids(path)
    for identifier in retired_ids(path.parent.parent):
        kept[(identifier.rsplit(".", 1)[0], RETIRED_KIND, identifier, "", "")] = identifier
    return kept


def postgres_config(*, root: Path = DEFAULT_ROOT) -> DialectConfig:
    """The shared config with the Postgres styles, class rules, tokens, grammar read and limits."""
    shared: DialectConfig = shared_config()
    typed: dict[str, str] = typed_fills(root=root)
    styles: dict[str, dict[str, FormStyle]] = {}
    for family in FAMILIES:
        own: dict[str, str] = typed if family == TYPED_FAMILY else {}
        styles[family] = {
            f"{FORM_PREFIX}.{family}.": style(form="", family=family, typed=own),
            **{
                form: style(form=form.removesuffix(SIBLING_MARKER), family=family, typed=own)
                for form in {*FORM_CONTEXTS, *FORM_FILLS, *FORM_ELISIONS}
                if form.startswith(f"{FORM_PREFIX}.{family}.")
            },
        }
    return dataclasses.replace(
        shared,
        token=PG_TOKEN,
        class_rules=(*PG_CLASS_RULES, *shared.class_rules),
        repeat_fills={**shared.repeat_fills, **PG_REPEAT_FILLS},
        family_styles=with_styles(config=shared, styles=styles),
        grammar_read=pg_grammar_read,
        limit_drafts=pg_limit_drafts,
        existing_ids=pg_existing_ids,
    )
