"""Reading the catalogue and cases, and writing one family's obligations."""

from __future__ import annotations

import hashlib
import json
import tomllib
from collections import Counter, defaultdict
from pathlib import Path
from typing import Any

from scripts.translation_obligations_postgres.constants import (
    CASES_PREFIX,
    DECLARED_SUBJECT,
    HEADER,
    KINDS,
    LIVE_STATUS,
    NO_INPUT,
    READING,
    READINGS,
    REFUSED_SUBJECT,
    TRANSLATION_DIR,
)
from scripts.translation_obligations_postgres.types import Case, Entry, History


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


def _refused_subject(*, group: dict[str, Any]) -> tuple[str, str]:
    """A [[refused]] group's sign-off subject and SHA-256, computed as the checker does."""
    text: str = f"convert-refusal:{group['refusal']}\n{group['construct']}\n{group['reason']}"
    text += "".join(f"\nreceipt {receipt}" for receipt in group["receipts"])
    text += "".join(f"\n{statement}" for statement in group["statements"])
    return f"{REFUSED_SUBJECT}{group['id']}", hashlib.sha256(text.encode()).hexdigest()


def set_aside_statements(*, declared: Path, review: Path) -> set[str]:
    """The statements the signed declared-refusal groups list, which they set aside."""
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
    signed += [
        group for group in groups.get("refused", []) if _refused_subject(group=group) in signoffs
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


def retired_ids(*, retired: Path) -> set[str]:
    """The obligation ids the retired list withdraws, which no new obligation takes."""
    if not retired.exists():
        return set()
    return {str(row["id"]) for row in tomllib.loads(retired.read_text()).get("retired", [])}


def committed_rows(*, path: Path) -> list[Case]:
    """The obligations a committed family file holds, or none."""
    return tomllib.loads(path.read_text()).get("obligation", []) if path.exists() else []


def _number(*, obligation_id: str) -> int:
    """The per-form number of an id such as `pg.functions.math.abs.t003`."""
    return int(obligation_id.rsplit(".", 1)[1].removeprefix("t"))


def _stable_ids(*, keys: list[tuple[str, str]], history: History) -> dict[tuple[str, str], str]:
    """Each case's committed id, else its form's next number past every committed or retired id."""
    committed, retired = history
    kept: dict[tuple[str, str], str] = {
        (str(row["form"]), str(row["cases"][0])): str(row["id"])
        for row in committed
        if len(row.get("cases", [])) == 1
    }
    last: Counter[str] = Counter()
    for obligation_id in {str(row["id"]) for row in committed} | retired:
        form: str = obligation_id.rsplit(".", 1)[0]
        last[form] = max(last[form], _number(obligation_id=obligation_id))
    ids: dict[tuple[str, str], str] = {}
    for key in keys:
        if key in kept:
            ids[key] = kept[key]
            continue
        last[key[0]] += 1
        ids[key] = f"{key[0]}.t{last[key[0]]:03d}"
    return ids


def family_text(*, family: str, entries: list[Entry], history: History = ([], set())) -> str:
    """The obligations file of one family in case order, each id kept from `history` or new."""
    ordered: list[Entry] = sorted(entries, key=lambda e: (e[0], e[1]))
    ids: dict[tuple[str, str], str] = _stable_ids(
        keys=[(form, reference) for form, reference, _, _ in ordered], history=history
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
        lines += [f"cases = [{json.dumps(reference, ensure_ascii=False)}]", "required = true"]
    return "\n".join(lines) + "\n"
