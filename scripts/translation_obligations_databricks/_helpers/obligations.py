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
    GRAMMAR_FIELDS,
    GRAMMAR_SUBJECT,
    GRAMMAR_TAG,
    HEADER,
    KINDS,
    LIVE_STATUS,
    NO_INPUT,
    READING,
    READINGS,
    TRANSLATION_DIR,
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


def family_text(*, family: str, entries: list[Entry], grammar: list[Case] | None = None) -> str:
    """One family's obligations file, numbered per form in case order, then its grammar ones."""
    numbers: Counter[str] = Counter()
    lines: list[str] = [HEADER.format(family=family).rstrip("\n")]
    for form, reference, case, (kind, catches) in sorted(entries, key=lambda e: (e[0], e[1])):
        numbers[form] += 1
        columns: list[dict[str, str]] = case.get("columns", [])
        target: str = ", ".join(column["type"] for column in columns) or NO_INPUT
        fields: list[tuple[str, str]] = [
            ("id", f"{form}.t{numbers[form]:03d}"),
            ("form", form),
            ("kind", kind),
            ("target", target),
            ("note", str(case["description"])),
            ("catches", catches),
            ("reading", READINGS.get(kind, READING)),
        ]
        lines += ["", "[[obligation]]"]
        lines += [f"{key} = {json.dumps(value, ensure_ascii=False)}" for key, value in fields]
        lines += [f"cases = [{json.dumps(reference, ensure_ascii=False)}]", "required = true"]
    for obligation in grammar or []:
        numbers[obligation["form"]] += 1
        lines += [
            "",
            "[[obligation]]",
            f'id = "{obligation["form"]}.t{numbers[obligation["form"]]:03d}"',
        ]
        lines += [
            f"{key} = {json.dumps(obligation[key], ensure_ascii=False)}" for key in GRAMMAR_FIELDS
        ]
        cited: str = ", ".join(json.dumps(case, ensure_ascii=False) for case in obligation["cases"])
        lines += [f"cases = [{cited}]", f"required = {str(obligation['required']).lower()}"]
        lines += [
            f"{key} = {json.dumps(obligation[key], ensure_ascii=False)}"
            for key in ("held", "reason")
            if key in obligation
        ]
    return "\n".join(lines) + "\n"
