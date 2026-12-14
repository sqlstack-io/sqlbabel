"""Reading the catalogue and cases, and writing one family's obligations."""

from __future__ import annotations

import hashlib
import json
import tomllib
from collections import defaultdict
from pathlib import Path
from typing import Any

from scripts.obligation_ids._helpers.ids import stable_ids
from scripts.obligation_ids.types import History
from scripts.translation_obligations_bigquery.constants import (
    CASES_PREFIX,
    DECLARED_SUBJECT,
    ERROR,
    HEADER,
    KINDS,
    LIVE_STATUS,
    NO_INPUT,
    READING,
    READINGS,
    ROWS,
    TRANSLATION_DIR,
    TYPE_COMBINATION,
)
from scripts.translation_obligations_bigquery.types import Case, Entry


def live_forms(*, catalogue: Path) -> set[str]:
    """The ids of the catalogue's forms still in their source."""
    forms: set[str] = set()
    for path in sorted(catalogue.glob("*.toml")):
        for form in tomllib.loads(path.read_text()).get("form", []):
            if form.get("status") == LIVE_STATUS:
                forms.add(str(form["id"]))
    return forms


def _declared_subject(*, group: dict[str, Any]) -> tuple[str, str]:
    """A [[declared]] group's sign-off subject and SHA-256, computed as the checker does."""
    text: str = "\n".join([group["divergence"], group["reason"], *group["statements"]])
    return f"{DECLARED_SUBJECT}{group['id']}", hashlib.sha256(text.encode()).hexdigest()


def set_aside_statements(*, declared: Path, review: Path) -> set[str]:
    """The statements signed [[declared]] groups set aside; signed [[refused]] ones stay cited."""
    if not declared.exists():
        return set()
    signoffs: set[tuple[str, str]] = {
        (str(row["subject"]), str(row["sha256"]))
        for row in tomllib.loads(review.read_text()).get("signoff", [])
    }
    groups: dict[str, Any] = tomllib.loads(declared.read_text())
    signed: list[dict[str, Any]] = [
        group for group in groups.get("declared", []) if _declared_subject(group=group) in signoffs
    ]
    statements: set[str] = set()
    for group in signed:
        statements.update(f"{CASES_PREFIX}/{statement}" for statement in group["statements"])
    return statements


def _kind(*, case: Case) -> tuple[str, str] | None:
    """The obligation kind and what it catches for the case's first measured tag."""
    kinds: list[tuple[str, str]] = [KINDS[tag] for tag in case["tags"] if tag in KINDS]
    return kinds[0] if kinds else None


def family_entries(*, cases: Path, live: set[str], set_aside: set[str]) -> dict[str, list[Entry]]:
    """Each family's measured cases of live forms, leaving out the statements set aside."""
    families: dict[str, list[Entry]] = defaultdict(list)
    for path in sorted((cases / TRANSLATION_DIR).glob("*/*.toml")):
        document: dict[str, Any] = tomllib.loads(path.read_text())
        form: str = str(document["construct"])
        if form not in live:
            continue
        reference: str = f"{CASES_PREFIX}/{path.relative_to(cases).as_posix()}"
        for case in document["case"]:
            kind: tuple[str, str] | None = _kind(case=case)
            cited: str = f"{reference}#{case['id']}"
            if kind is not None and cited not in set_aside:
                families[path.parent.name].append((form, cited, case, kind))
    return families


def family_text(
    *, family: str, entries: list[Entry], sources: dict[str, str], history: History
) -> str:
    """The obligations file of one family in case order, each id kept from `history` or new."""
    ordered: list[Entry] = sorted(entries, key=lambda e: (e[0], e[1]))
    committed, retired = history
    ids: dict[tuple[str, str], str] = stable_ids(
        keys=[(form, reference) for form, reference, _, _ in ordered],
        kept={(row["form"], row["cases"][0]): row["id"] for row in committed},
        reserved={row["id"] for row in committed} | retired,
    )
    lines: list[str] = [HEADER.format(family=family).rstrip("\n")]
    for form, reference, case, (kind, catches) in ordered:
        columns: list[dict[str, str]] = case.get("columns", [])
        target: str = ", ".join(column["type"] for column in columns) or NO_INPUT
        fields: list[tuple[str, str]] = [
            ("id", ids[(form, reference)]),
            ("form", form),
            ("kind", kind),
            ("target", target),
            ("note", str(case["description"])),
            ("catches", catches),
            ("reading", READINGS.get(kind, READING)),
        ]
        lines += ["", "[[obligation]]"]
        lines += [f"{key} = {json.dumps(value, ensure_ascii=False)}" for key, value in fields]
        cited: list[str] = [reference]
        if kind == TYPE_COMBINATION and sources.get(reference) == ERROR and case.get("query"):
            cited.extend(
                other
                for other_form, other, candidate, (other_kind, _) in ordered
                if (other_form, other_kind) == (form, kind)
                and sources.get(other) == ROWS
                and candidate.get("query") == case["query"]
                and candidate.get("columns") == columns
            )
        lines += [f"cases = {json.dumps(cited, ensure_ascii=False)}", "required = true"]
    return "\n".join(lines) + "\n"
