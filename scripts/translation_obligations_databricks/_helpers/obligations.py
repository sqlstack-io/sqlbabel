"""Reading the catalogue and cases, and writing one family's obligations."""

from __future__ import annotations

import hashlib
import json
import re
import tomllib
from collections import Counter, defaultdict
from pathlib import Path
from typing import Any

from scripts.obligation_ids._helpers.ids import stable_ids
from scripts.obligation_ids.types import History
from scripts.translation_obligations_databricks.constants import (
    ACCEPTED,
    CASES_PREFIX,
    DECLARED_SUBJECT,
    ERROR,
    ERROR_PARITY_TAG,
    GRAMMAR_FIELDS,
    GRAMMAR_IDENTITY,
    GRAMMAR_SUBJECT,
    GRAMMAR_TAG,
    HAND_WRITTEN_TAG,
    HEADER,
    KINDS,
    LIVE_STATUS,
    LOUD,
    LOUD_NOTE,
    NO_INPUT,
    READING,
    READINGS,
    ROWS,
    ROWS_FILE,
    SILENT_REASON,
    TRANSLATION_DIR,
    TYPE_COMBINATION,
    UNTAGGED_HELD,
)
from scripts.translation_obligations_databricks.exceptions import GrammarListError
from scripts.translation_obligations_databricks.types import Case, Entry


def live_forms(*, catalogue: Path) -> set[str]:
    """The ids of the catalogue's forms still in their source."""
    forms: set[str] = set()
    for path in sorted(catalogue.glob("*.toml")):
        for form in tomllib.loads(path.read_text()).get("form", []):
            if form.get("status") == LIVE_STATUS:
                forms.add(str(form["id"]))
    return forms


def _kind(*, case: Case, source: str | None) -> tuple[str, str] | None:
    """The first measured tag's kind; error parity the source accepted is a type combination."""
    kinds: list[tuple[str, str]] = [KINDS[tag] for tag in case["tags"] if tag in KINDS]
    kind: tuple[str, str] | None = kinds[0] if kinds else None
    if kind == KINDS[ERROR_PARITY_TAG] and HAND_WRITTEN_TAG not in case["tags"] and source == ROWS:
        return ACCEPTED
    return kind


def unfitted_cases(*, unfitted: Path) -> set[tuple[str, str]]:
    """The (form, case) pairs `unfitted-cases.toml` lists; empty without the file."""
    if not unfitted.exists():
        return set()
    rows: list[Case] = tomllib.loads(unfitted.read_text()).get("case", [])
    return {(str(row["form"]), str(row["case"])) for row in rows}


def family_entries(
    *, cases: Path, live: set[str], unfitted: set[tuple[str, str]], sources: dict[str, str]
) -> dict[str, list[Entry]]:
    """Each family's measured cases of live forms, but those whose calls fit their form nowhere."""
    families: dict[str, list[Entry]] = defaultdict(list)
    for path in sorted((cases / TRANSLATION_DIR).glob("*/*.toml")):
        document: dict[str, Any] = tomllib.loads(path.read_text())
        form: str = str(document["construct"])
        if form not in live:
            continue
        reference: str = f"{CASES_PREFIX}/{path.relative_to(cases).as_posix()}"
        for case in document["case"]:
            cited: str = f"{reference}#{case['id']}"
            kind: tuple[str, str] | None = _kind(case=case, source=sources.get(cited))
            if kind is not None and (form, cited) not in unfitted:
                families[path.parent.name].append((form, cited, case, kind))
    return families


def declared_failures(*, declared: Path, policy: Path, review: Path) -> dict[str, str]:
    """Each case a signed-off declared group sets aside, with its divergence's failure kind."""
    if not declared.exists():
        return {}
    divergences: dict[str, Any] = tomllib.loads(policy.read_text()).get("divergences", {})
    signoffs: set[tuple[str, str]] = {
        (str(row["subject"]), str(row["sha256"]))
        for row in tomllib.loads(review.read_text()).get("signoff", [])
    }
    failures: dict[str, str] = {}
    for group in tomllib.loads(declared.read_text()).get("declared", []):
        text: str = "\n".join([group["divergence"], group["reason"], *group["statements"]])
        subject: tuple[str, str] = (
            f"{DECLARED_SUBJECT}{group['id']}",
            hashlib.sha256(text.encode()).hexdigest(),
        )
        if subject not in signoffs:
            continue
        failure: str = str(divergences.get(group["divergence"], {}).get("failure", ""))
        for statement in group["statements"]:
            failures[f"{CASES_PREFIX}/{statement}"] = failure
    return failures


def _target(*, case: Case) -> str:
    """The case's argument types, in order."""
    return ", ".join(column["type"] for column in case.get("columns", [])) or NO_INPUT


def _same_calls(
    *, entry: Entry, entries: list[Entry], labels: tuple[dict[str, str], dict[str, str]]
) -> list[str]:
    """Other type combinations with the same query and types and no source error."""
    declared, sources = labels
    form, reference, case, (kind, _) = entry
    return [
        other
        for other_form, other, other_case, (other_kind, _) in entries
        if (other_form, other_kind) == (form, kind)
        and other != reference
        and other not in declared
        and sources.get(other) != ERROR
        and _target(case=other_case) == _target(case=case)
        and other_case.get("query") == case.get("query")
    ]


def _rows_case(*, reference: str) -> bool:
    """Whether `reference` is a hand-written rows case."""
    return re.search(ROWS_FILE, reference) is not None


def _rows_joins(
    *, entries: list[Entry], sources: dict[str, str], standing: set[str]
) -> dict[str, list[str]]:
    """Each type's own case returning no rows, with its form's rows cases of it but `standing`."""
    joins: dict[str, list[str]] = defaultdict(list)
    for form, reference, case, (kind, _) in entries:
        if kind != TYPE_COMBINATION or not _rows_case(reference=reference) or reference in standing:
            continue
        for other_form, other, other_case, (other_kind, _) in entries:
            if (
                (other_form, other_kind) == (form, kind)
                and not _rows_case(reference=other)
                and sources.get(other) != ROWS
                and _target(case=other_case) == _target(case=case)
            ):
                joins[other].append(reference)
    return joins


def _citation(
    *,
    entry: Entry,
    entries: list[Entry],
    labels: tuple[dict[str, str], dict[str, str]],
    numbers: dict[str, str],
    has_rows_case: bool,
) -> tuple[list[str], str]:
    """Keep the original error beside successful calls unless a signed divergence sets it aside."""
    _, reference, case, (kind, _) = entry
    note: str = str(case["description"])
    declared, sources = labels
    if kind != TYPE_COMBINATION:
        return [reference], note
    if reference not in declared:
        if has_rows_case or sources.get(reference) != ERROR or not case.get("query"):
            return [reference], note
        rows: list[str] = [
            other
            for other in _same_calls(entry=entry, entries=entries, labels=labels)
            if sources.get(other) == ROWS
        ]
        return [reference, *rows], note
    others: list[str] = _same_calls(entry=entry, entries=entries, labels=labels)
    if not others:
        return [reference], note
    if labels[0][reference] == LOUD:
        return others, f"{note} {LOUD_NOTE}"
    met_by: str = ", ".join(numbers[other] for other in others)
    return [reference], f"{note} {SILENT_REASON.format(ids=met_by)}"


def grammar_obligations(*, grammar: Path, review: Path, cases: Path) -> dict[str, list[Case]]:
    """Each family's signed grammar obligations, each citing the cases tagged `grammar:<key>`."""
    if not grammar.exists():
        return {}
    digest: str = hashlib.sha256(grammar.read_bytes()).hexdigest()
    signoffs: list[dict[str, Any]] = tomllib.loads(review.read_text()).get("signoff", [])
    if not any(row["subject"] == GRAMMAR_SUBJECT and row["sha256"] == digest for row in signoffs):
        raise GrammarListError(
            f"{grammar.as_posix()} is not signed at {digest} in {review.as_posix()}"
        )
    rows: list[dict[str, Any]] = tomllib.loads(grammar.read_text())["obligation"]
    keys: Counter[str] = Counter(str(row["key"]) for row in rows)
    if repeated := sorted(key for key, count in keys.items() if count > 1):
        raise GrammarListError(f"grammar obligation keys repeat: {', '.join(repeated)}")
    forms: dict[str, str] = {str(row["key"]): str(row["form"]) for row in rows}
    tagged: dict[str, list[str]] = defaultdict(list)
    for path in sorted((cases / TRANSLATION_DIR).glob("*/*.toml")):
        document: dict[str, Any] = tomllib.loads(path.read_text())
        for case in document["case"]:
            reference: str = f"{CASES_PREFIX}/{path.relative_to(cases).as_posix()}#{case['id']}"
            for key in (
                tag[len(GRAMMAR_TAG) :] for tag in case["tags"] if tag.startswith(GRAMMAR_TAG)
            ):
                if forms.get(key) != document["construct"]:
                    raise GrammarListError(
                        f"{reference} is tagged {GRAMMAR_TAG}{key}, no obligation of its form"
                    )
                tagged[key].append(reference)
    families: dict[str, list[Case]] = defaultdict(list)
    for row in rows:
        obligation: Case = {field: row[field] for field in GRAMMAR_FIELDS}
        obligation["cases"] = tagged.get(str(row["key"]), [])
        obligation["required"] = bool(row["required"])
        if not obligation["required"]:
            obligation["reason"] = row["reason"]
        elif not obligation["cases"]:
            obligation["held"] = row.get("held", UNTAGGED_HELD)
        families[str(row["form"]).split(".")[1]].append(obligation)
    return families


def _grammar_identity(*, obligation: Case) -> str:
    """What a grammar obligation is, whatever its id: its kind and the alternative it targets."""
    return GRAMMAR_IDENTITY + json.dumps([obligation["kind"], obligation["target"]])


def _kept_ids(
    *, committed: list[Case], entries: list[Entry], grammar: list[Case], declared: dict[str, str]
) -> dict[tuple[str, str], str]:
    """Each committed id by its form and identity: its own case, or its grammar alternative."""
    grammar_keys: set[tuple[str, str]] = {
        (str(obligation["form"]), _grammar_identity(obligation=obligation))
        for obligation in grammar
    }
    loud: dict[tuple[str, str, str, str], list[str]] = defaultdict(list)
    for form, reference, case, (kind, _) in entries:
        if declared.get(reference) == LOUD:
            note: str = f"{case['description']} {LOUD_NOTE}"
            loud[(form, kind, note, _target(case=case))].append(reference)
    kept: dict[tuple[str, str], str] = {}
    for row in committed:
        form: str = str(row["form"])
        identity: str = _grammar_identity(obligation=row)
        cited: list[str] = [
            case for case in row.get("cases", []) if not _rows_case(reference=str(case))
        ] or list(row.get("cases", []))
        if (form, identity) in grammar_keys:
            pass
        elif str(row["note"]).endswith(LOUD_NOTE):
            key: tuple[str, str, str, str] = (
                form,
                str(row["kind"]),
                str(row["note"]),
                str(row["target"]),
            )
            matching: list[str] = loud.get(key, [])
            if not matching:
                continue
            identity = matching.pop(0)
        elif cited:
            identity = cited[0]
        else:
            continue
        kept.setdefault((form, identity), str(row["id"]))
    return kept


def family_text(
    *,
    family: str,
    entries: list[Entry],
    grammar: list[Case] | None = None,
    labels: tuple[dict[str, str], dict[str, str]] = ({}, {}),
    history: History = ([], set()),
) -> str:
    """One family's file in case order, then its grammar ones; `labels`: declared, source."""
    sources: dict[str, str] = labels[1]
    standing: set[str] = set()
    for row in history[0]:
        first: str = str((row.get("cases") or [""])[0])
        if _rows_case(reference=first):
            standing.add(first)
    joins: dict[str, list[str]] = _rows_joins(entries=entries, sources=sources, standing=standing)
    joined: set[str] = set()
    for references in joins.values():
        joined.update(references)
    ordered: list[Entry] = sorted(
        (entry for entry in entries if entry[1] not in joined), key=lambda e: (e[0], e[1])
    )
    grammar = grammar or []
    committed, retired = history
    keys: list[tuple[str, str]] = [(form, reference) for form, reference, _, _ in ordered]
    keys += [
        (str(obligation["form"]), _grammar_identity(obligation=obligation))
        for obligation in grammar
    ]
    ids: dict[tuple[str, str], str] = stable_ids(
        keys=keys,
        kept=_kept_ids(committed=committed, entries=ordered, grammar=grammar, declared=labels[0]),
        reserved={str(row["id"]) for row in committed} | retired,
    )
    numbers: dict[str, str] = {
        reference: ids[(form, reference)].rsplit(".", 1)[1] for form, reference, _, _ in ordered
    }
    lines: list[str] = [HEADER.format(family=family).rstrip("\n")]
    for entry in ordered:
        form, reference, case, (kind, catches) = entry
        cited, note = _citation(
            entry=entry,
            entries=ordered,
            labels=labels,
            numbers=numbers,
            has_rows_case=reference in joins,
        )
        cited.extend(rows for rows in joins.get(reference, []) if rows not in cited)
        fields: list[tuple[str, str]] = [
            ("id", ids[(form, reference)]),
            ("form", form),
            ("kind", kind),
            ("target", _target(case=case)),
            ("note", note),
            ("catches", catches),
            ("reading", READINGS.get(kind, READING)),
        ]
        lines += ["", "[[obligation]]"]
        lines += [f"{key} = {json.dumps(value, ensure_ascii=False)}" for key, value in fields]
        quoted: str = ", ".join(json.dumps(item, ensure_ascii=False) for item in cited)
        lines += [f"cases = [{quoted}]", "required = true"]
    for obligation in grammar:
        grammar_id: str = ids[(str(obligation["form"]), _grammar_identity(obligation=obligation))]
        lines += ["", "[[obligation]]", f'id = "{grammar_id}"']
        lines += [
            f"{key} = {json.dumps(obligation[key], ensure_ascii=False)}" for key in GRAMMAR_FIELDS
        ]
        tagged: str = ", ".join(
            json.dumps(item, ensure_ascii=False) for item in obligation["cases"]
        )
        lines += [f"cases = [{tagged}]", f"required = {str(obligation['required']).lower()}"]
        lines += [
            f"{key} = {json.dumps(obligation[key], ensure_ascii=False)}"
            for key in ("held", "reason")
            if key in obligation
        ]
    return "\n".join(lines) + "\n"
