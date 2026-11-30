"""Reading the catalogue and cases, and writing one family's obligations."""

from __future__ import annotations

import hashlib
import json
import tomllib
from collections import Counter, defaultdict
from pathlib import Path
from typing import Any

from scripts.translation_obligations_databricks.constants import (
    CASES_PREFIX,
    DECLARED_SUBJECT,
    GRAMMAR_FIELDS,
    GRAMMAR_SUBJECT,
    GRAMMAR_TAG,
    HEADER,
    KINDS,
    LIVE_STATUS,
    LOUD,
    LOUD_NOTE,
    NO_INPUT,
    READING,
    READINGS,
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


def _kind(*, case: Case) -> tuple[str, str] | None:
    """The obligation kind and what it catches for the case's first measured tag."""
    kinds: list[tuple[str, str]] = [KINDS[tag] for tag in case["tags"] if tag in KINDS]
    return kinds[0] if kinds else None


def family_entries(*, cases: Path, live: set[str]) -> dict[str, list[Entry]]:
    """Each family's type-combination, NULL, error-parity and effect cases of live forms."""
    families: dict[str, list[Entry]] = defaultdict(list)
    for path in sorted((cases / TRANSLATION_DIR).glob("*/*.toml")):
        document: dict[str, Any] = tomllib.loads(path.read_text())
        form: str = str(document["construct"])
        if form not in live:
            continue
        reference: str = f"{CASES_PREFIX}/{path.relative_to(cases).as_posix()}"
        for case in document["case"]:
            kind: tuple[str, str] | None = _kind(case=case)
            if kind is not None:
                families[path.parent.name].append((form, f"{reference}#{case['id']}", case, kind))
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


def _citation(
    *, entry: Entry, entries: list[Entry], declared: dict[str, str], numbers: dict[str, str]
) -> tuple[list[str], str]:
    """The cases an obligation cites and its note: a set-aside type combination's loud stand-ins."""
    form, reference, case, (kind, _) = entry
    note: str = str(case["description"])
    if kind != TYPE_COMBINATION or reference not in declared:
        return [reference], note
    others: list[str] = [
        other
        for other_form, other, other_case, (other_kind, _) in entries
        if (other_form, other_kind) == (form, kind)
        and other not in declared
        and _target(case=other_case) == _target(case=case)
        and other_case.get("query") == case.get("query")
    ]
    if not others:
        return [reference], note
    if declared[reference] == LOUD:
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


def family_text(
    *,
    family: str,
    entries: list[Entry],
    grammar: list[Case] | None = None,
    declared: dict[str, str] | None = None,
) -> str:
    """One family's obligations file, numbered per form in case order, then its grammar ones."""
    ordered: list[Entry] = sorted(entries, key=lambda e: (e[0], e[1]))
    counts: Counter[str] = Counter()
    numbers: dict[str, str] = {}
    for form, reference, _, _ in ordered:
        counts[form] += 1
        numbers[reference] = f"t{counts[form]:03d}"
    lines: list[str] = [HEADER.format(family=family).rstrip("\n")]
    for entry in ordered:
        form, reference, case, (kind, catches) = entry
        cited, note = _citation(
            entry=entry, entries=ordered, declared=declared or {}, numbers=numbers
        )
        fields: list[tuple[str, str]] = [
            ("id", f"{form}.{numbers[reference]}"),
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
    for obligation in grammar or []:
        counts[obligation["form"]] += 1
        lines += [
            "",
            "[[obligation]]",
            f'id = "{obligation["form"]}.t{counts[obligation["form"]]:03d}"',
        ]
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
