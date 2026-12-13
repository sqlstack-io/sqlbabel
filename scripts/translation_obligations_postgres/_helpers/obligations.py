"""Reading the catalogue and cases, and writing one family's obligations."""

from __future__ import annotations

import hashlib
import json
import re
import tomllib
from collections import defaultdict
from pathlib import Path
from typing import Any

from scripts.obligation_ids._helpers.ids import stable_ids
from scripts.obligation_ids.types import History, Key, Row
from scripts.translation_obligations_postgres.constants import (
    ACCEPTED,
    CASES_PREFIX,
    DECLARED_SUBJECT,
    ERROR_PARITY_TAG,
    HAND_WRITTEN_TAG,
    HEADER,
    KINDS,
    LIVE_STATUS,
    NO_INPUT,
    QUOTED_TOKEN,
    READING,
    READINGS,
    ROWS,
    ROWS_FILE,
    TRANSLATION_DIR,
    TYPE_COMBINATION,
)
from scripts.translation_obligations_postgres.types import Case, Entry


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


def _kind(*, case: Case, source: str | None) -> tuple[str, str] | None:
    """The first measured tag's kind; error parity the source accepted is a type combination."""
    kinds: list[tuple[str, str]] = [KINDS[tag] for tag in case["tags"] if tag in KINDS]
    kind: tuple[str, str] | None = kinds[0] if kinds else None
    if kind == KINDS[ERROR_PARITY_TAG] and HAND_WRITTEN_TAG not in case["tags"] and source == ROWS:
        return ACCEPTED
    return kind


def family_entries(
    *, cases: Path, live: set[str], set_aside: set[str], sources: dict[str, str]
) -> dict[str, list[Entry]]:
    """Each family's measured cases of live forms, leaving out the statements set aside."""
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
            if kind is not None and cited not in set_aside:
                families[path.parent.name].append((form, cited, case, kind))
    return families


def _target(*, case: Case) -> str:
    """The case's argument types, in order."""
    return ", ".join(column["type"] for column in case.get("columns", [])) or NO_INPUT


def _rows_case(*, reference: str) -> bool:
    """Whether `reference` is a hand-written rows case."""
    return re.search(ROWS_FILE, reference) is not None


def _spacing(*, text: str) -> str:
    """`text` outside quotes with no space around punctuation and single spaces elsewhere."""
    return re.sub(r" ?([(),]) ?", r"\1", re.sub(r"\s+", " ", text))


def _query(*, case: Case) -> str:
    """The case's query, its spacing normalised outside quoted literals and identifiers."""
    parts: list[str] = re.split(QUOTED_TOKEN, str(case.get("query", "")))
    return "".join(
        part if index % 2 else _spacing(text=part) for index, part in enumerate(parts)
    ).strip()


def _rows_joins(
    *, entries: list[Entry], sources: dict[str, str], standing: set[str]
) -> dict[str, list[str]]:
    """Each type's own case returning no rows, with its form's rows cases of its types and query."""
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
                and _query(case=other_case) == _query(case=case)
            ):
                joins[other].append(reference)
    return joins


def _kept_ids(*, committed: list[Row]) -> dict[Key, str]:
    """Each committed id by its form and its own case: the one it cites but its rows cases."""
    kept: dict[Key, str] = {}
    for row in committed:
        cases: list[str] = [str(case) for case in row.get("cases", [])]
        own: list[str] = [case for case in cases if not _rows_case(reference=case)] or cases
        if len(own) == 1:
            kept.setdefault((str(row["form"]), own[0]), str(row["id"]))
    return kept


def family_text(
    *,
    family: str,
    entries: list[Entry],
    sources: dict[str, str] | None = None,
    history: History = ([], set()),
) -> str:
    """The obligations file of one family in case order, each id kept from `history` or new."""
    committed, retired = history
    standing: set[str] = {
        str(row["cases"][0])
        for row in committed
        if row.get("cases") and _rows_case(reference=str(row["cases"][0]))
    }
    joins: dict[str, list[str]] = _rows_joins(
        entries=entries, sources=sources or {}, standing=standing
    )
    joined: set[str] = set()
    for references in joins.values():
        joined.update(references)
    ordered: list[Entry] = sorted(
        (entry for entry in entries if entry[1] not in joined), key=lambda e: (e[0], e[1])
    )
    ids: dict[Key, str] = stable_ids(
        keys=[(form, reference) for form, reference, _, _ in ordered],
        kept=_kept_ids(committed=committed),
        reserved={str(row["id"]) for row in committed} | retired,
    )
    lines: list[str] = [HEADER.format(family=family).rstrip("\n")]
    for form, reference, case, (kind, catches) in ordered:
        fields: list[tuple[str, str]] = [
            ("id", ids[(form, reference)]),
            ("form", form),
            ("kind", kind),
            ("target", _target(case=case)),
            ("note", str(case["description"])),
            ("catches", catches),
            ("reading", READINGS.get(kind, READING)),
        ]
        cited: str = ", ".join(
            json.dumps(item, ensure_ascii=False) for item in [reference, *joins.get(reference, [])]
        )
        lines += ["", "[[obligation]]"]
        lines += [f"{key} = {json.dumps(value, ensure_ascii=False)}" for key, value in fields]
        lines += [f"cases = [{cited}]", "required = true"]
    return "\n".join(lines) + "\n"
