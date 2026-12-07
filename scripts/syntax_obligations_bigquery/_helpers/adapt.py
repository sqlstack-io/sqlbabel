"""Point the shared obligation builder at the BigQuery root (see the root README)."""

from __future__ import annotations

import dataclasses
import json
import re
import tomllib
from collections import Counter
from collections.abc import Callable
from pathlib import Path

from scripts.grammar_obligations import constants as shared
from scripts.grammar_obligations._helpers import derive, ids, obligations
from scripts.grammar_obligations._helpers import grammar as shared_grammar
from scripts.grammar_obligations._helpers.dialect import shared_config, with_styles
from scripts.grammar_obligations._helpers.render import names_form, stem_length
from scripts.grammar_obligations.constants import (
    ACTION_HAND,
    HAND_CASE_KEYS,
    PAIR_SIZE,
    SIBLING_MARKER,
)
from scripts.grammar_obligations.exceptions import ObligationError
from scripts.grammar_obligations.models import DialectConfig, Draft, FormStyle, Node, Spec
from scripts.grammar_obligations.types import Key, Row
from scripts.syntax_obligations_bigquery.classes.withdrawals import Withdrawals
from scripts.syntax_obligations_bigquery.constants import (
    BQ_CASED_KEYWORD,
    BQ_CLASS_RULES,
    BQ_TOKEN,
    CATALOGUE_DIR,
    COERCIONS,
    DISPOSITION_DOCUMENTED,
    DISPOSITION_KEY,
    DISTINCT_LIST_FORMS,
    FAMILIES,
    FAMILY_CONTEXTS,
    FILL_TYPES,
    FILLS,
    FORM_CLASS_RULES,
    FORM_CLAUSES,
    FORM_CONTEXTS,
    FORM_FILLS,
    FORM_LITERAL_FILLS,
    FORM_PREFIX,
    LIMITS_FILE,
    NO_OVER_NOTE,
    NO_OVER_PREFIX,
    OPTION_NAME,
    OVER_PART,
    PATTERN_FILLS,
    PLACEHOLDER,
    RETIRED_FILE,
    RETIRED_KIND,
    SETTING_LIST_PREFIX,
    SIGNATURES_FILE,
    SUPPRESS_DISPOSITIONS,
    TEMPLATE,
    TEMPLATE_TYPE,
    TEMPLATE_TYPES,
    TYPE_FILLS,
    UNKNOWN_FILL_TYPE,
)

_shared_existing_ids: Callable[[Path], dict[Key, str]] = ids.existing_ids
_shared_suppressions: Callable[..., list[Row]] = obligations.suppressions
_shared_suppressed: Callable[..., bool] = obligations._suppressed  # noqa: SLF001
_shared_definitions: Callable[..., dict[str, str]] = obligations._definitions  # noqa: SLF001


def suppress_rows(*, path: Path, disposition: str) -> list[Row]:
    """The [[suppress]] rows of one disposition; every row must name a known one."""
    rows: list[Row] = _shared_suppressions(path=path)
    unknown: list[str] = [
        f"{row['form']} {row['kind']}"
        for row in rows
        if row.get(DISPOSITION_KEY) not in SUPPRESS_DISPOSITIONS
    ]
    if unknown:
        raise ObligationError(f"[[suppress]] rows with no known disposition: {unknown[:10]}")
    return [row for row in rows if row[DISPOSITION_KEY] == disposition]


def is_suppressed(*, draft: Draft, rows: list[Row]) -> bool:
    """Whether one of the rows names the draft (form, kind, target and note)."""
    return _shared_suppressed(draft=draft, rows=rows)


def catalogue_forms(root: Path) -> set[str]:
    """The id of every catalogued form."""
    forms: set[str] = set()
    for path in sorted((root / CATALOGUE_DIR).glob("*.toml")):
        forms.update(str(form["id"]) for form in tomllib.loads(path.read_text()).get("form", []))
    return forms


def catalogue_fills(root: Path) -> dict[str, str]:
    """FILLS, plus a PATTERN_FILLS value for each catalogued placeholder a pattern names."""
    names: set[str] = set()
    for path in sorted((root / CATALOGUE_DIR).glob("*.toml")):
        for form in tomllib.loads(path.read_text()).get("form", []):
            for line in form["grammar"]:
                names |= {name.strip().lower() for name in PLACEHOLDER.findall(str(line))}
    fills: dict[str, str] = {}
    for name in sorted(names - set(FILLS)):
        found: str = next((fill for p, fill in PATTERN_FILLS if p.search(name)), "")
        if found:
            fills[name] = found
    return {**fills, **FILLS}


def unknown_fills(*, root: Path, config: DialectConfig) -> list[str]:
    """Unsigned operands left to the default fill, and lower-case option names."""
    signed: set[str] = {
        str(form["id"]) for form in _toml_rows(path=root / SIGNATURES_FILE, table="form")
    }
    readings: dict[str, Row] = {
        str(row["form"]): row for row in _toml_rows(path=root / LIMITS_FILE, table="reading")
    }
    fills: dict[str, str] = catalogue_fills(root)
    found: list[str] = []
    for path in sorted((root / CATALOGUE_DIR).glob("*.toml")):
        for form in tomllib.loads(path.read_text()).get("form", []):
            form_id: str = str(form["id"])
            own: dict[str, str] = {**fills, **_merged(form=form_id, table=FORM_FILLS)}
            reading: Row | None = readings.get(form_id)
            defined: set[str] = {str(name).lower() for name in form.get("uses", [])}
            for line in map(str, reading["grammar"] if reading else form["grammar"]):
                if form_id not in signed:
                    names: set[str] = {name.strip().lower() for name in PLACEHOLDER.findall(line)}
                    found += [
                        f"{form_id} <{name}>"
                        for name in sorted(names - set(own) - defined)
                        if shared_grammar.operand_class(name=name, config=config)
                        == shared.DEFAULT_CLASS
                    ]
                found += [
                    f"{form_id} {name} ="
                    for name in OPTION_NAME.findall(line)
                    if not BQ_CASED_KEYWORD.fullmatch(name)
                ]
    return found


def _toml_rows(*, path: Path, table: str) -> list[Row]:
    """The rows of one array table in a TOML file; none when the root has no such file."""
    return tomllib.loads(path.read_text()).get(table, []) if path.exists() else []


def refuse_unknown_fills(*, root: Path, config: DialectConfig) -> None:
    """Stop the build when an operand would take the default fill, not its documented type."""
    found: list[str] = unknown_fills(root=root, config=config)
    if found:
        raise ObligationError(UNKNOWN_FILL_TYPE + "\n".join(found))


def fill_type(fill: str) -> str:
    """The GoogleSQL type of a fill's value by its writing; empty when the writing does not say."""
    if fill.startswith("[") and fill.endswith("]"):
        element: str = fill_type(fill[1:-1].split(",")[0].strip())
        return f"ARRAY<{element}>" if element else ""
    for pattern, kind in FILL_TYPES:
        found: re.Match[str] | None = pattern.match(fill)
        if found:
            return kind or found.group(1)
    return ""


def signature_fills(*, root: Path, fills: dict[str, str]) -> dict[str, dict[str, str]]:
    """Per function form, a value of its first documented type for each operand its fill misses."""
    path: Path = root / SIGNATURES_FILE
    if not path.exists():
        return {}
    typed: dict[str, dict[str, str]] = {}
    for form in tomllib.loads(path.read_text()).get("form", []):
        bound: str = next(
            (kind for key, kind in TEMPLATE_TYPES.items() if names_form(key=key, form=form["id"])),
            TEMPLATE_TYPE,
        )
        for operand in form.get("operands", []):
            name, _, written = str(operand).partition(": ")
            kinds: list[str] = [TEMPLATE.sub(bound, kind.strip()) for kind in written.split("|")]
            fill: str = fills.get(name.lower(), "")
            current: str = fill_type(fill) or (
                TEMPLATE_TYPE if TEMPLATE.search(written) and not fill else ""
            )
            fits: set[str] = {current, *COERCIONS.get(current, ())}
            if fits & set(kinds) or (fill and not current):
                continue
            value: str = TYPE_FILLS.get(kinds[0], "")
            if value:
                typed.setdefault(form["id"], {})[name.lower()] = value
    return typed


def _merged(*, form: str, table: dict[str, dict[str, str]]) -> dict[str, str]:
    """The values every key of `table` that prefixes `form` gives, a longer key overriding."""
    merged: dict[str, str] = {}
    for key in sorted((key for key in table if names_form(key=key, form=form)), key=stem_length):
        merged.update(table[key])
    return merged


def style(*, form: str, family: str, fills: dict[str, str]) -> FormStyle:
    """The submission style of a family prefix or of one form, by its longest context prefix."""
    owners: list[str] = [key for key in FORM_CONTEXTS if names_form(key=key, form=form)]
    context: tuple[str, str] = (
        FORM_CONTEXTS[max(owners, key=stem_length)] if owners else FAMILY_CONTEXTS[family]
    )
    prefix, suffix = context
    return FormStyle(
        prefix=prefix,
        suffix=suffix,
        fills={**fills, **_merged(form=form, table=FORM_FILLS)},
        literal_fills=_merged(form=form, table=FORM_LITERAL_FILLS),
        clauses=_merged(form=form, table=FORM_CLAUSES),
        terminate=False,
        distinct_list_items=form.startswith(SETTING_LIST_PREFIX) or form in DISTINCT_LIST_FORMS,
    )


def bq_limit_drafts(*, path: Path, family: str, forms: set[str]) -> list[Draft]:
    """The hand-written limits of one family's `bq.` forms, as the shared reader builds them."""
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


def bq_existing_ids(path: Path) -> dict[Key, str]:
    """The kept ids of one obligations file, plus the root's retired ids under keys no draft has."""
    kept: dict[Key, str] = _shared_existing_ids(path)
    for identifier in retired_ids(path.parent.parent):
        kept[(identifier.rsplit(".", 1)[0], RETIRED_KIND, identifier, "", "")] = identifier
    return kept


def _scoped_class_rules(*, form: str) -> tuple[tuple[re.Pattern[str], str], ...]:
    """The FORM_CLASS_RULES entries whose prefix `form` starts with, in their order."""
    scoped: list[tuple[re.Pattern[str], str]] = []
    for prefix, rules in FORM_CLASS_RULES.items():
        if names_form(key=prefix, form=form):
            scoped.extend(rules)
    return tuple(scoped)


def bq_derive_trees(
    *,
    config: DialectConfig,
    form: str,
    grammar: list[str],
    unpacked: bool = False,
    definitions: dict[str, str] | None = None,
) -> tuple[list[Draft], list[tuple[Node, ...]], Counter[str]]:
    """The shared derivation, with the class rules of the form's FORM_CLASS_RULES entries first."""
    scoped: tuple[tuple[re.Pattern[str], str], ...] = _scoped_class_rules(form=form)
    drafts, trees, skipped = derive.derive_trees(
        config=dataclasses.replace(config, class_rules=(*scoped, *config.class_rules)),
        form=form,
        grammar=grammar,
        unpacked=unpacked,
        definitions=definitions,
    )
    drafts, trees = _with_no_over_draft(
        config=config, form=form, grammar=grammar, drafts=drafts, trees=trees
    )
    return drafts, trees, skipped


def _with_no_over_draft(
    *,
    config: DialectConfig,
    form: str,
    grammar: list[str],
    drafts: list[Draft],
    trees: list[tuple[Node, ...]],
) -> tuple[list[Draft], list[tuple[Node, ...]]]:
    """A function form's every option together without its OVER clause, as one more production."""
    if not form.startswith(NO_OVER_PREFIX) or not any(
        draft.kind == shared.KIND_INTERACTION_ALL for draft in drafts
    ):
        return drafts, trees
    production: str = max(
        (OVER_PART.sub("", line) for line in grammar if OVER_PART.search(line)),
        key=lambda line: line.count("["),
        default="",
    )
    if production.count("[") < shared.MIN_INTERACTION_OPTIONS:
        return drafts, trees
    spec: Spec = Spec(shared.ACTION_ALL_OPTIONS, len(trees))
    draft: Draft = Draft(
        form=form, kind=shared.KIND_INTERACTION_ALL, target="", note=NO_OVER_NOTE, spec=spec
    )
    return [*drafts, draft], [*trees, shared_grammar.parse(production=production, config=config)]


def bq_definitions(
    *, rows: list[Row], form: Row, readings: dict[tuple[str, str], Row]
) -> dict[str, str]:
    """The page's definitions by name, a numbered variant the form `uses` replacing its name."""
    found: dict[str, str] = _shared_definitions(rows=rows, form=form, readings=readings)
    for used in form.get("uses", []):
        name, dash, number = str(used).rpartition("-")
        if dash and number.isdigit() and str(used) in found:
            found[name] = found[str(used)]
    return found


def documented_rows(*, path: Path) -> list[Row]:
    """The [[suppress]] rows that withdraw a draft: those whose text is a documented form."""
    return suppress_rows(path=path, disposition=DISPOSITION_DOCUMENTED)


def bigquery_config(root: Path) -> tuple[DialectConfig, Withdrawals]:
    """The shared config with the BigQuery styles, classes and readers, and what it withdraws."""
    base: DialectConfig = shared_config()
    withdrawn: Withdrawals = Withdrawals()
    fills: dict[str, str] = catalogue_fills(root)
    typed: dict[str, dict[str, str]] = signature_fills(root=root, fills=fills)
    forms: set[str] = catalogue_forms(root)
    shadowed: set[str] = set()
    for key in typed:
        shadowed.update(form for form in forms if form != key and form.startswith(key))
    styles: dict[str, dict[str, FormStyle]] = {}
    for family in FAMILIES:
        styles[family] = {
            f"{FORM_PREFIX}.{family}.": style(form="", family=family, fills=fills),
            **{
                form: style(
                    form=form.removesuffix(SIBLING_MARKER),
                    family=family,
                    fills={**fills, **typed.get(form.removesuffix(SIBLING_MARKER), {})},
                )
                for form in {
                    *FORM_CONTEXTS,
                    *FORM_FILLS,
                    *FORM_LITERAL_FILLS,
                    *FORM_CLAUSES,
                    *DISTINCT_LIST_FORMS,
                    *typed,
                    *shadowed,
                }
                if form.startswith(f"{FORM_PREFIX}.{family}.")
            },
        }
    config: DialectConfig = dataclasses.replace(
        base,
        token=BQ_TOKEN,
        cased_keyword=BQ_CASED_KEYWORD,
        class_rules=(*BQ_CLASS_RULES, *base.class_rules),
        family_styles=with_styles(config=base, styles=styles),
        derive_trees=bq_derive_trees,
        definitions=bq_definitions,
        limit_drafts=bq_limit_drafts,
        existing_ids=bq_existing_ids,
        suppressions=documented_rows,
        suppressed=withdrawn.suppressed,
    )
    return config, withdrawn
