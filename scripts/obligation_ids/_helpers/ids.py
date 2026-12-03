"""Reading a family's committed ids and the retired list, and numbering its obligations."""

from __future__ import annotations

import tomllib
from collections import Counter
from pathlib import Path

from scripts.obligation_ids.types import History, Key, Row


def retired_ids(*, retired: Path) -> set[str]:
    """The obligation ids the retired list withdraws, which no new obligation takes."""
    if not retired.exists():
        return set()
    return {str(row["id"]) for row in tomllib.loads(retired.read_text()).get("retired", [])}


def committed_rows(*, path: Path) -> list[Row]:
    """The obligations a committed family file holds, or none."""
    return tomllib.loads(path.read_text()).get("obligation", []) if path.exists() else []


def _number(*, obligation_id: str) -> int:
    """The per-form number of an id such as `pg.functions.math.abs.t003`."""
    return int(obligation_id.rsplit(".", 1)[1].removeprefix("t"))


def stable_ids(*, keys: list[Key], kept: dict[Key, str], reserved: set[str]) -> dict[Key, str]:
    """Each obligation's committed id, else its form's next number after every reserved one."""
    last: Counter[str] = Counter()
    for obligation_id in reserved:
        form: str = obligation_id.rsplit(".", 1)[0]
        last[form] = max(last[form], _number(obligation_id=obligation_id))
    ids: dict[Key, str] = {}
    for key in keys:
        if key in kept:
            ids[key] = kept[key]
            continue
        last[key[0]] += 1
        ids[key] = f"{key[0]}.t{last[key[0]]:03d}"
    return ids


def case_ids(*, keys: list[Key], history: History) -> dict[Key, str]:
    """Ids for (form, cited case) keys: each committed one-case obligation's id, else a new one."""
    committed, retired = history
    kept: dict[Key, str] = {
        (str(row["form"]), str(row["cases"][0])): str(row["id"])
        for row in committed
        if len(row.get("cases", [])) == 1
    }
    reserved: set[str] = {str(row["id"]) for row in committed} | retired
    return stable_ids(keys=keys, kept=kept, reserved=reserved)
