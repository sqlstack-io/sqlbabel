"""Number a family's derived and hand-written obligations and lay them out as TOML rows."""

from __future__ import annotations

import hashlib
import json
import tomllib
from collections import Counter
from dataclasses import replace
from pathlib import Path

from scripts.grammar_obligations._helpers.ids import assign
from scripts.grammar_obligations._helpers.render import submissions
from scripts.grammar_obligations.constants import (
    ACTION_HAND,
    ARGUMENT_CLASS_REASON,
    ARITY_CLASS,
    ARITY_REASON,
    DANGLING_CALL,
    DEFINITION_HEAD,
    DOLLAR_BODY,
    DOLLAR_BODY_KEY,
    ELISION,
    EXPECT_ACCEPT,
    EXPECT_OBSERVE,
    EXPECT_REJECT,
    HAND_CASE_KEYS,
    KIND_ALTERNATIVE,
    KIND_EXTREME,
    KIND_NEGATIVE,
    KIND_OPTION_PRESENT,
    KIND_PROSE,
    LATER_ERROR_STAGES,
    OBSERVED_NEIGHBOUR_REASON,
    PAIR_SIZE,
    REJECTING,
    STATUS_CATALOGUED,
)
from scripts.grammar_obligations.exceptions import ObligationError
from scripts.grammar_obligations.models import DialectConfig, Draft, Node, Rendered, Spec
from scripts.grammar_obligations.types import Row


def limit_drafts(*, path: Path, family: str, forms: set[str]) -> list[Draft]:
    """The hand-written documented limits of one family, in file order."""
    if not path.exists():
        return []
    drafts: list[Draft] = []
    for row in tomllib.loads(path.read_text()).get("limit", []):
        form: str = str(row["form"])
        if not form.startswith(f"sf.{family}."):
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
                    expect=_limit_expect(row),
                ),
            )
        )
    return drafts


def _limit_expect(row: Row) -> str:
    """A limit's `expect`, else reject for a negative and accept otherwise; boundaries must say."""
    kind: str = str(row["kind"])
    expect: str = str(row.get("expect", ""))
    if kind == KIND_EXTREME:
        if expect:
            raise ObligationError(
                f"limit {row['form']}: an extreme takes its outcome from a receipt"
            )
        return EXPECT_OBSERVE
    if not expect and kind.startswith("boundary_"):
        raise ObligationError(f"limit {row['form']} {kind}: a boundary needs an explicit expect")
    for key in ("stage", "also_stage"):
        if str(row.get(key, "")) not in LATER_ERROR_STAGES:
            raise ObligationError(f"limit {row['form']}: unknown {key} {row[key]!r}")
    return expect or (EXPECT_REJECT if kind == KIND_NEGATIVE else EXPECT_ACCEPT)


def suppressions(*, path: Path) -> list[Row]:
    """Derived obligations limits.toml withdraws with a reason, by form, kind, target and note."""
    return _reasoned(path=path, table="suppress")


def _suppressed(*, draft: Draft, rows: list[Row]) -> bool:
    return any(
        (draft.form, draft.kind, draft.target) == (row["form"], row["kind"], row.get("target", ""))
        and row.get("note", draft.note) == draft.note
        for row in rows
    )


def obligation_rows(numbered: list[tuple[str, Draft]]) -> list[Row]:
    """TOML rows; an interaction's pair names the obligations of two options or alternatives."""
    by_target: dict[tuple[str, str], str] = {}
    for kind in (KIND_ALTERNATIVE, KIND_OPTION_PRESENT):
        named: dict[tuple[str, str], str] = {
            (draft.form, draft.target): identifier
            for identifier, draft in numbered
            if draft.kind == kind
        }
        by_target.update(named)
    rows: list[Row] = []
    seen: set[str] = set()
    for identifier, draft in numbered:
        if identifier in seen:
            raise ObligationError(f"{identifier} is derived twice")
        seen.add(identifier)
        row: Row = {"id": identifier, "kind": draft.kind, "required": draft.required}
        if draft.target:
            row["target"] = draft.target
        if draft.depths:
            row["depths"] = list(draft.depths)
        if draft.pair:
            members: list[str] = [by_target.get((draft.form, member), "") for member in draft.pair]
            if not all(members):
                raise ObligationError(
                    f"{identifier}: pair {draft.pair} is not two options or alternatives of "
                    f"{draft.form}"
                )
            row["pair"] = members
        if draft.anchor:
            row["anchor"] = draft.anchor
        if draft.note:
            row["note"] = draft.note
        rows.append(row)
    return rows


def family_obligations(
    *, config: DialectConfig, root: Path, family: str, unpacked: frozenset[str] = frozenset()
) -> tuple[
    list[tuple[str, Draft]], dict[str, list[tuple[Node, ...]]], list[Row], list[Row], list[Row]
]:
    """Numbered obligations, parsed productions, withdrawals, withdrawn classes, arity cases."""
    document: Row = tomllib.loads((root / "catalogue" / f"{family}.toml").read_text())
    catalogue: list[Row] = document["form"]
    readings: dict[str, Row] = _readings(path=root / "limits.toml")
    rereadings: dict[tuple[str, str], Row] = _definition_readings(path=root / "limits.toml")
    forms: list[Row] = [
        form
        for form in catalogue
        if form["status"] == STATUS_CATALOGUED
        and (form["kind"] != KIND_PROSE or form["id"] in readings)
    ]
    drafts: list[Draft] = []
    trees: dict[str, list[tuple[Node, ...]]] = {}
    argument_classes: Counter[str] = Counter()
    for form in forms:
        found, trees[str(form["id"])], skipped = config.derive_trees(
            config=config,
            form=str(form["id"]),
            grammar=config.grammar_read(form=form, readings=readings),
            unpacked=form["id"] in unpacked,
            definitions=config.definitions(
                rows=document.get("definition", []), form=form, readings=rereadings
            ),
        )
        drafts += found
        argument_classes.update(skipped)
    suppressed: list[Row] = config.suppressions(path=root / "limits.toml")
    limits: list[Draft] = config.limit_drafts(
        path=root / "limits.toml", family=family, forms={str(form["id"]) for form in forms}
    )
    written: set[tuple[str, str, str, str]] = {(d.form, d.kind, d.target, d.note) for d in limits}
    drafts = [
        d
        for d in drafts
        if not config.suppressed(draft=d, rows=suppressed)
        and (d.form, d.kind, d.target, d.note) not in written
    ]
    drafts += limits
    drafts.sort(key=lambda draft: draft.form)
    drafts, withdrawn = _without_coincident_negatives(
        config=config, drafts=drafts, trees=trees, family=family
    )
    drafts, arity = _without_arity(config=config, drafts=drafts, trees=trees, family=family)
    path: Path = root / "obligations" / f"{family}.toml"
    classes: list[Row] = [
        {
            "class": label,
            "derived_negative": (
                f"{config.lexical_wrong[label]} in place of an operand of class {label}"
            ),
            "count": count,
            "reason": ARGUMENT_CLASS_REASON,
        }
        for label, count in sorted(argument_classes.items())
    ]
    if arity:
        classes.append(
            {
                "class": ARITY_CLASS,
                "derived_negative": "an omitted argument that leaves a well-formed ordinary call",
                "count": len(arity),
                "reason": ARITY_REASON,
            }
        )
    numbered: list[tuple[str, Draft]] = assign(drafts=drafts, kept=config.existing_ids(path))
    return numbered, trees, withdrawn, classes, arity


def _without_arity(
    *,
    config: DialectConfig,
    drafts: list[Draft],
    trees: dict[str, list[tuple[Node, ...]]],
    family: str,
) -> tuple[list[Draft], list[Row]]:
    """Drafts minus omissions whose SQL is still a well-formed call, with each such case."""
    kept: list[Draft] = []
    arity: list[Row] = []
    for draft in drafts:
        found: list[Rendered] = _draft_submissions(
            config=config, draft=draft, trees=trees, family=family
        )
        if not draft.arity or any(DANGLING_CALL.search(case.sql) for case in found):
            kept.append(draft)
            continue
        arity += [
            {
                "form": draft.form,
                "kind": draft.kind,
                "target": draft.target,
                "note": draft.note,
                "sql": case.sql,
            }
            for case in found
        ]
    return kept, arity


def _without_coincident_negatives(
    *,
    config: DialectConfig,
    drafts: list[Draft],
    trees: dict[str, list[tuple[Node, ...]]],
    family: str,
) -> tuple[list[Draft], list[Row]]:
    """Drafts minus rejections whose SQL a form also renders as valid, with each withdrawal."""
    accepted: dict[str, Draft] = {}
    observed: dict[str, Draft] = {}
    rendered: list[tuple[Draft, list[Rendered]]] = _refused_positives_observed(
        [
            (d, _draft_submissions(config=config, draft=d, trees=trees, family=family))
            for d in drafts
        ]
    )
    for draft, found in rendered:
        for case in found:
            if case.expect == EXPECT_ACCEPT:
                accepted.setdefault(case.sql, draft)
                accepted.setdefault(_syntax_key(case.sql), draft)
            elif (
                case.expect == EXPECT_OBSERVE
                and not case.documented
                and draft.spec
                and draft.spec.action == ACTION_HAND
            ):
                observed.setdefault(case.sql, draft)
    kept: list[Draft] = []
    withdrawn: list[Row] = []
    for draft, found in rendered:
        clash: Rendered | None = next(
            (
                c
                for c in found
                if c.expect in REJECTING and _clash_key(sql=c.sql, draft=draft) in accepted
            ),
            None,
        )
        seen: Rendered | None = next(
            (c for c in found if c.expect == EXPECT_REJECT and c.sql in observed), None
        )
        if clash is None and seen is not None and observed[seen.sql] is not draft:
            settled: Draft = observed[seen.sql]
            withdrawn.append(
                {
                    "form": draft.form,
                    "kind": draft.kind,
                    "target": draft.target,
                    "note": draft.note,
                    "sql": seen.sql,
                    "valid_as": " ".join(
                        [settled.form, settled.kind, settled.target or settled.note]
                    ).strip(),
                    "reason": OBSERVED_NEIGHBOUR_REASON,
                }
            )
            continue
        if clash is None:
            kept.append(draft)
            continue
        valid: Draft = accepted[_clash_key(sql=clash.sql, draft=draft)]
        withdrawn.append(
            {
                "form": draft.form,
                "kind": draft.kind,
                "target": draft.target,
                "note": draft.note,
                "sql": clash.sql,
                "valid_as": f"{valid.form} {valid.kind} {valid.target or valid.note}".strip(),
                "reason": "the rejection renders SQL the documented grammar also accepts",
            }
        )
    return kept, withdrawn


def _refused_positives_observed(
    rendered: list[tuple[Draft, list[Rendered]]],
) -> list[tuple[Draft, list[Rendered]]]:
    """Positives whose SQL is documented SQL Snowflake refuses are observed, like that SQL."""
    refused: set[str] = set()
    for _, found in rendered:
        refused |= {c.sql for c in found if c.expect == EXPECT_OBSERVE and c.documented}
    return [_observed_if_refused(draft=d, found=f, refused=refused) for d, f in rendered]


def _observed_if_refused(
    *, draft: Draft, found: list[Rendered], refused: set[str]
) -> tuple[Draft, list[Rendered]]:
    if not draft.spec or not found:
        return draft, found
    if any(case.expect != EXPECT_ACCEPT or case.sql not in refused for case in found):
        return draft, found
    observed: Spec = replace(draft.spec, expect=EXPECT_OBSERVE)
    return replace(draft, spec=observed), [replace(c, expect=EXPECT_OBSERVE) for c in found]


def _clash_key(*, sql: str, draft: Draft) -> str:
    """A neighbour's SQL compared without its dollar bodies; other kinds compare it exactly."""
    return _syntax_key(sql) if draft.kind == KIND_NEGATIVE else sql


def _syntax_key(sql: str) -> str:
    """The SQL with each non-empty dollar-quoted body replaced, since its text is not syntax."""
    return DOLLAR_BODY.sub(DOLLAR_BODY_KEY, sql)


def _draft_submissions(
    *,
    config: DialectConfig,
    draft: Draft,
    trees: dict[str, list[tuple[Node, ...]]],
    family: str,
) -> list[Rendered]:
    if draft.spec is None or draft.form not in trees:
        return []
    return submissions(
        config=config,
        trees=trees[draft.form],
        style=config.style_of(config=config, family=family, form=draft.form),
        spec=draft.spec,
        depths=draft.depths,
    )


def _readings(*, path: Path) -> dict[str, Row]:
    """The [[reading]] entries of limits.toml by form."""
    return {str(row["form"]): row for row in _reasoned(path=path, table="reading")}


def _reasoned(*, path: Path, table: str) -> list[Row]:
    """The entries of one limits.toml table; each needs a reason."""
    if not path.exists():
        return []
    rows: list[Row] = tomllib.loads(path.read_text()).get(table, [])
    if any(not str(row.get("reason", "")).strip() for row in rows):
        raise ObligationError(f"every [[{table}]] entry in limits.toml needs a reason")
    return rows


def _grammar_read(*, form: Row, readings: dict[str, Row]) -> list[str]:
    """The form's grammar, or its reading when the reading binds the current catalogue grammar."""
    reading: Row | None = readings.get(str(form["id"]))
    if reading is None:
        return list(form["grammar"])
    if reading["grammar_sha256"] != form["grammar_sha256"]:
        raise ObligationError(
            f"reading of {form['id']} binds a grammar the catalogue no longer has"
        )
    return [str(line) for line in reading["grammar"]]


def _definition_readings(*, path: Path) -> dict[tuple[str, str], Row]:
    """The [[definition_reading]] entries by form ("" for the whole page) and definition id."""
    return {
        (str(row.get("form", "")), str(row["definition"])): row
        for row in _reasoned(path=path, table="definition_reading")
    }


def _definitions(
    *, rows: list[Row], form: Row, readings: dict[tuple[str, str], Row]
) -> dict[str, str]:
    """The form's page definitions as it reads them, by name, leaving out elided fragments."""
    found: dict[str, str] = {}
    for row in rows:
        if row["source"] != form.get("source"):
            continue
        reading: Row | None = readings.get((str(form["id"]), str(row["id"]))) or readings.get(
            ("", str(row["id"]))
        )
        body: str = DEFINITION_HEAD.sub("", _definition_read(row=row, reading=reading))
        if not body.startswith(ELISION):
            found[str(row["name"])] = body
    return found


def _definition_read(*, row: Row, reading: Row | None) -> str:
    """A named definition's grammar, or its reading when that binds the current grammar."""
    grammar: str = str(row["grammar"])
    if reading is None:
        return grammar
    if reading["grammar_sha256"] != hashlib.sha256(grammar.encode()).hexdigest():
        raise ObligationError(f"reading of {row['id']} binds a grammar the catalogue no longer has")
    return str(reading["grammar"])
