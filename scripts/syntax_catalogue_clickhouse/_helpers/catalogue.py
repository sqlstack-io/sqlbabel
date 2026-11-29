"""Build the ClickHouse catalogue: sources, forms, definitions and cloud-only forms."""

from __future__ import annotations

from pathlib import Path

from scripts.grammar_catalogue._helpers.existing import absent_forms, load_existing
from scripts.grammar_catalogue._helpers.forms import emit_forms, group_calls
from scripts.grammar_catalogue.models import Existing, FormGroup, PageContext, Production
from scripts.syntax_catalogue_clickhouse._helpers.families import family_of, page_slug, source_id
from scripts.syntax_catalogue_clickhouse._helpers.functions import function_rows
from scripts.syntax_catalogue_clickhouse._helpers.hand import load_hand
from scripts.syntax_catalogue_clickhouse._helpers.notation import productions
from scripts.syntax_catalogue_clickhouse._helpers.pages import block_name, read_page
from scripts.syntax_catalogue_clickhouse.constants import (
    CALL_OPEN,
    CLOUD_BASIS_PAGE,
    CLOUD_BASIS_PREVIEW,
    CLOUD_BASIS_SECTION,
    DECISION_ALIASES,
    DECISION_BLOCK,
    DECISION_CLOUD_ONLY,
    DECISION_CLOUD_PREVIEW,
    DECISION_EXPERIMENTAL,
    DECISION_GENERATED,
    DECISION_HAND,
    DECISION_NOT_IN_CLOUD,
    DECISION_READING,
    DECISION_SYNTAX,
    DEFINITION_SEPARATOR,
    FAMILIES,
    FORM_PREFIX,
    FUNCTIONS,
    HAND_FILE,
    KIND_SPECIAL,
    KIND_STATEMENT,
    READ_SYNTAX,
    STATEMENT_FAMILIES,
    STATUS_FORMS,
    STATUS_OUT_OF_SCOPE,
    SYNTAX_ANCHOR,
    TABLE_FUNCTION_PAGES,
)
from scripts.syntax_catalogue_clickhouse.models import (
    ChCatalogue,
    ChPage,
    CodeBlock,
    Hand,
    HandBlock,
    HandPage,
    HandReading,
    RawProduction,
)
from scripts.syntax_catalogue_clickhouse.types import Row


def chosen_blocks(
    *, page: ChPage, overrides: dict[str, HandBlock]
) -> tuple[list[CodeBlock], set[str]]:
    """The page's syntax blocks after the reviewed [[block]] reads, and the reads it used."""
    used: set[str] = set()
    kept: list[CodeBlock] = []
    for block in (*page.blocks, *page.others):
        name: str = block_name(path=page.path, block=block)
        override: HandBlock | None = overrides.get(name)
        if override is not None:
            used.add(name)
        syntax: bool = override.read == READ_SYNTAX if override else block in page.blocks
        if syntax:
            kept.append(block)
    return kept, used


def _read(line: str) -> RawProduction:
    """A [[reading]] line: `<name> ::= body` as a definition, anything else as a statement."""
    if line.startswith("<") and DEFINITION_SEPARATOR in line:
        head, body = line.split(DEFINITION_SEPARATOR, 1)
        return RawProduction(name=head[1:-1], text=body)
    return RawProduction(name="", text=line)


def read_productions(
    *,
    page: ChPage,
    blocks: list[CodeBlock],
    readings: dict[tuple[str, str], HandReading],
    calls: frozenset[str],
) -> tuple[list[tuple[RawProduction, CodeBlock]], set[str], set[tuple[str, str]], list[str]]:
    """The page's productions with hand readings applied, what that decided, and what is unread."""
    found: list[tuple[RawProduction, CodeBlock]] = []
    decisions: set[str] = set()
    used: set[tuple[str, str]] = set()
    unread: list[str] = []
    family: str = family_of(page.path)
    for block in blocks:
        for production in productions(
            text=block.text,
            calls=calls,
            call_block=family == FUNCTIONS,
            statement=family in STATEMENT_FAMILIES,
        ):
            written: str = (
                f"<{production.name}>{DEFINITION_SEPARATOR}{production.text}"
                if production.name
                else production.text
            )
            reading: HandReading | None = readings.get((page.path, written))
            if reading is None:
                if production.unread:
                    unread.append(f"unread notation, needs a [[reading]]: {page.path}: {written}")
                found.append((production, block))
                continue
            used.add((page.path, written))
            decisions.add(DECISION_READING)
            found += [(_read(line), block) for line in reading.read]
    return found, decisions, used, unread


def definitions_of(found: list[RawProduction]) -> list[tuple[str, str]]:
    """Each distinct `<name> ::= body`; a second body under one name is `name #2`."""
    kept: list[tuple[str, str]] = []
    for production in found:
        if not production.name:
            continue
        grammar: str = f"<{production.name}>{DEFINITION_SEPARATOR}{production.text}"
        if any(body == grammar for _, body in kept):
            continue
        key: str = production.name
        number: int = 2
        while any(name == key for name, _ in kept):
            key = f"{production.name} #{number}"
            number += 1
        kept.append((key, grammar))
    return kept


def alias_groups(
    *, page: ChPage, found: list[tuple[RawProduction, CodeBlock]], aliases: dict[str, list[str]]
) -> list[FormGroup]:
    """A generated page's documented aliases, each called as its function's syntax shows."""
    if not page.generated:
        return []
    groups: list[FormGroup] = []
    for target, names in aliases.items():
        lines: list[str] = [
            production.text
            for production, block in found
            if block.heading == target and production.text.startswith(f"{target} {CALL_OPEN}")
        ]
        for alias in names:
            grammars: tuple[str, ...] = tuple(
                dict.fromkeys(alias + line.removeprefix(target) for line in lines)
            )
            if grammars:
                groups.append(FormGroup("call", alias, grammars, (page.title, target)))
    return groups


def page_groups(
    *, page: ChPage, family: str, found: list[tuple[RawProduction, CodeBlock]]
) -> list[FormGroup]:
    """Statement forms one per production; a functions page's calls by the shared call rule."""
    statements: dict[str, CodeBlock] = {}
    for production, block in found:
        if not production.name and production.text:
            statements.setdefault(production.text, block)
    if family == FUNCTIONS:
        groups, _ = group_calls(
            [
                Production(KIND_STATEMENT, grammar, (page.title, block.heading or SYNTAX_ANCHOR))
                for grammar, block in statements.items()
            ]
        )
        return groups
    kind: str = KIND_STATEMENT if family in STATEMENT_FAMILIES else KIND_SPECIAL
    return [
        FormGroup(kind, "", (grammar,), (page.title, block.heading or SYNTAX_ANCHOR))
        for grammar, block in statements.items()
    ]


def page_decisions(page: ChPage) -> set[str]:
    """The decisions a page's own badges make."""
    found: set[str] = set()
    for flag, decision in (
        (page.cloud_only, DECISION_CLOUD_ONLY),
        (page.cloud_preview, DECISION_CLOUD_PREVIEW),
        (page.not_in_cloud, DECISION_NOT_IN_CLOUD),
        (page.experimental, DECISION_EXPERIMENTAL),
    ):
        if flag:
            found.add(decision)
    return found


def cloud_rows(
    *, page: ChPage, rows: list[Row], groups: list[FormGroup], cloud_blocks: set[str]
) -> list[Row]:
    """The page's forms scoped to ClickHouse Cloud by a page or section badge."""
    found: list[Row] = []
    for row, group in zip(rows, groups, strict=True):
        basis: str = ""
        if page.cloud_only:
            basis = CLOUD_BASIS_PAGE
        elif page.cloud_preview:
            basis = CLOUD_BASIS_PREVIEW
        elif any(line in cloud_blocks for line in group.grammars):
            basis = CLOUD_BASIS_SECTION.format(heading=group.heading[-1])
        if basis:
            found.append({"form": row["id"], "source": row["source"], "basis": basis})
    return found


def stale_inputs(
    *, hand: Hand, known: set[str], unused: set[tuple[str, str]], blocks: set[str]
) -> list[str]:
    """Hand rows that name a page outside the pin, and readings or blocks that match nothing."""
    problems: list[str] = [
        f"hand form on a page not in the pin: {f.page}" for f in hand.forms if f.page not in known
    ]
    problems += [f"[[page]] not in the pin: {p.page}" for p in hand.pages if p.page not in known]
    problems += [f"[[reading]] matches no production: {p}: {w}" for p, w in sorted(unused)]
    return problems + [f"[[block]] matches no block: {name}" for name in sorted(blocks)]


def known_calls(*, cache: Path, paths: list[str]) -> frozenset[str]:
    """The function and table-function names a statement page may call by name."""
    tables: set[str] = {
        path.rsplit("/", 1)[-1] for path in paths if path.startswith(TABLE_FUNCTION_PAGES)
    }
    return frozenset({str(row["name"]) for row in function_rows(cache)} | tables)


def _alias_map(cache: Path) -> dict[str, list[str]]:
    """Each documented function with its aliases, in system.functions order."""
    found: dict[str, list[str]] = {}
    for row in function_rows(cache):
        if row["alias_to"]:
            found.setdefault(str(row["alias_to"]), []).append(str(row["name"]))
    return found


def _hand_groups(*, hand: Hand, page: ChPage) -> tuple[list[FormGroup], set[str], list[str]]:
    """The page's hand forms, the decisions they make, and those whose page changed."""
    groups: list[FormGroup] = []
    decisions: set[str] = set()
    problems: list[str] = []
    for form in hand.forms:
        if form.page != page.path:
            continue
        if form.page_sha256 != page.page_sha256:
            problems.append(f"hand form {form.label}: {page.path} changed since its review")
        groups.append(FormGroup(form.kind, form.label, form.grammars, (page.title, form.anchor)))
        decisions.add(DECISION_HAND.format(basis=form.basis))
    return groups, decisions, problems


def _page_status(
    *, page: ChPage, groups: list[FormGroup], disposition: HandPage | None
) -> tuple[str, str, list[str]]:
    """The page's status and disposition reason; no status when it has neither forms nor one."""
    if groups:
        found: list[str] = [f"{page.path}: has forms and a [[page]] disposition"]
        return STATUS_FORMS, "", found if disposition is not None else []
    if disposition is None:
        return "", "", [f"{page.path}: no form and no reviewed [[page]] disposition"]
    changed: list[str] = (
        [f"[[page]] {page.path}: the page changed since its review"]
        if disposition.page_sha256 != page.page_sha256
        else []
    )
    return disposition.status, disposition.reason, changed


def _derived_groups(
    *,
    page: ChPage,
    family: str,
    found: list[tuple[RawProduction, CodeBlock]],
    aliases: dict[str, list[str]],
) -> tuple[list[FormGroup], set[str]]:
    """The page's forms from its syntax blocks and documented aliases, with their decisions."""
    groups: list[FormGroup] = page_groups(page=page, family=family, found=found)
    decisions: set[str] = set()
    if groups:
        decisions.add(DECISION_GENERATED if page.generated else DECISION_SYNTAX)
    named_aliases: list[FormGroup] = alias_groups(page=page, found=found, aliases=aliases)
    if named_aliases:
        decisions.add(DECISION_ALIASES)
    return groups + named_aliases, decisions


def build_catalogue(*, cache: Path, out: Path, paths: list[str], retrieved_utc: str) -> ChCatalogue:
    """Every pinned page's source row, forms and definitions, and the problems found."""
    hand: Hand = load_hand(out / HAND_FILE)
    readings: dict[tuple[str, str], HandReading] = {(r.page, r.written): r for r in hand.readings}
    overrides: dict[str, HandBlock] = {row.block: row for row in hand.blocks}
    hand_pages: dict[str, HandPage] = {row.page: row for row in hand.pages}
    aliases: dict[str, list[str]] = _alias_map(cache)
    calls: frozenset[str] = known_calls(cache=cache, paths=paths)
    existing: Existing = load_existing(out)
    sources: list[Row] = []
    forms: dict[str, list[Row]] = {family: [] for family in FAMILIES}
    definitions: dict[str, list[Row]] = {family: [] for family in FAMILIES}
    clouds: list[Row] = []
    problems: list[str] = []
    used_readings: set[tuple[str, str]] = set()
    used_blocks: set[str] = set()
    used_ids: frozenset[str] = frozenset(existing.ids)
    emitted: set[str] = set()
    for path in paths:
        page: ChPage = read_page(cache=cache, path=path)
        family: str = family_of(path)
        source: str = source_id(path)
        blocks, used = chosen_blocks(page=page, overrides=overrides)
        used_blocks |= used
        decisions: set[str]
        found, decisions, read, unread = read_productions(
            page=page, blocks=blocks, readings=readings, calls=calls
        )
        used_readings |= read
        problems += unread
        groups: list[FormGroup]
        groups, derived = _derived_groups(page=page, family=family, found=found, aliases=aliases)
        hand_groups, hand_decisions, hand_problems = _hand_groups(hand=hand, page=page)
        groups += hand_groups
        decisions |= derived | hand_decisions | ({DECISION_BLOCK} if used else set())
        problems += hand_problems
        status, reason, status_problems = _page_status(
            page=page, groups=groups, disposition=hand_pages.get(path)
        )
        problems += status_problems
        if not status:
            continue
        decisions |= {reason} if reason else set()
        named: list[tuple[str, str]] = definitions_of([p for p, _ in found])
        context: PageContext = PageContext(
            base=f"{FORM_PREFIX}.{family}.{page_slug(path)}",
            family=family,
            source=source,
            definitions=tuple(name for name, _ in named),
        )
        rows, used_ids = emit_forms(
            context=context, groups=groups, existing=existing, used_ids=used_ids
        )
        forms[family] += rows
        emitted |= {str(row["id"]) for row in rows}
        cloud_lines: set[str] = {p.text for p, block in found if block.cloud_only}
        clouds += cloud_rows(page=page, rows=rows, groups=groups, cloud_blocks=cloud_lines)
        definitions[family] += [
            {"id": f"{source}::{name}", "source": source, "name": name, "grammar": grammar}
            for name, grammar in named
            if groups
        ]
        sources.append(
            {
                "id": source,
                "url": page.url,
                "title": page.title,
                "family": "" if status == STATUS_OUT_OF_SCOPE else family,
                "retrieved_utc": retrieved_utc,
                "page_sha256": page.page_sha256,
                "syntax_sha256": page.syntax_sha256,
                "syntax_blocks": len(blocks),
                "status": status,
                "decisions": sorted(decisions | page_decisions(page)),
            }
        )
    for form in absent_forms(existing=existing, emitted=emitted):
        forms[str(form["family"])].append(form)
    clouds += [
        {"form": cloud.form, "basis": cloud.basis, "reason": cloud.reason}
        for cloud in hand.clouds
        if cloud.form in emitted
    ]
    problems += [
        f"[[cloud]] names no catalogued form: {cloud.form}"
        for cloud in hand.clouds
        if cloud.form not in emitted
    ]
    problems += stale_inputs(
        hand=hand,
        known=set(paths),
        unused=set(readings) - used_readings,
        blocks=set(overrides) - used_blocks,
    )
    return ChCatalogue(
        sources=sources, forms=forms, definitions=definitions, clouds=clouds, problems=problems
    )
