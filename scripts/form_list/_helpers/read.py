"""Reading the form list and the feature catalogues it covers."""

from __future__ import annotations

import tomllib
from pathlib import Path
from typing import Any

from scripts.form_list.constants import (
    CATALOGUES,
    CURRENT_STATUS,
    FEATURES_DIRECTORY,
    FORM_LIST_DIRECTORY,
    FORMS_FILE,
    SPELLINGS_FILE,
)
from scripts.form_list.models import Form, FormList, Placement


def read_form_list(*, root: Path) -> FormList:
    """The form list under `root`, beside every feature its catalogues hold."""
    directory: Path = root / FORM_LIST_DIRECTORY
    document: dict[str, Any] = _toml(directory / FORMS_FILE)
    spellings: dict[str, Any] = _toml(directory / SPELLINGS_FILE)
    totals: dict[str, Any] = document["totals"]
    return FormList(
        forms=tuple(Form(**form) for form in document["form"]),
        groups={group["id"]: group["forms"] for group in document["group"]},
        refusals=frozenset(document["refusals"]),
        types_entry=document["types_entry"],
        total_forms=totals["forms"],
        totals={name: (totals[name]["listed"], totals[name]["refused"]) for name in CATALOGUES},
        spelled=tuple(spelling["form"] for spelling in spellings["spelling"]),
        placements={
            name: _placement(
                features=directory / FEATURES_DIRECTORY / f"{name}.toml",
                catalogue=root / catalogue,
            )
            for name, catalogue in CATALOGUES.items()
        },
    )


def _placement(*, features: Path, catalogue: Path) -> Placement:
    """One warehouse's placements, with the ids of every `[[form]]` in its catalogue."""
    document: dict[str, Any] = _toml(features)
    status: dict[str, str] = {}
    for family in sorted(catalogue.glob("*.toml")):
        status.update(
            (feature["id"], feature["status"]) for feature in _toml(family).get("form", [])
        )
    return Placement(
        catalogued=frozenset(status),
        current=frozenset(name for name in status if status[name] == CURRENT_STATUS),
        pages=frozenset(document.get("pages", {})),
        listed={feature: tuple(forms) for feature, forms in document["listed"].items()},
        refused=dict(document["refused"]),
        tested_on=dict(document.get("tested_on", {})),
        notes=frozenset(document.get("notes", {})),
    )


def _toml(path: Path) -> dict[str, Any]:
    return tomllib.loads(path.read_text(encoding="utf-8"))
