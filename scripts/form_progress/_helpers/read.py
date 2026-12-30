"""Reading requirements and saved answers."""

from __future__ import annotations

import json
import tomllib
from pathlib import Path
from typing import Any

from scripts.form_progress.constants import (
    ANSWERS_DIRECTORY,
    BY_VALUE,
    REQUIREMENTS_DIRECTORY,
    UPPER_CASE_NAMES,
    WAREHOUSES,
)
from scripts.form_progress.exceptions import ConflictingAnswersError
from scripts.form_progress.models import AnswerFile, Requirement, SavedAnswers
from scripts.form_progress.types import Operand
from scripts.form_requirements.models import DecimalType


def read_requirements(*, root: Path) -> dict[str, tuple[Requirement, ...]]:
    """The requirements of every form that has a file, by the file's name."""
    return {
        path.stem: _requirements(tomllib.loads(path.read_text(encoding="utf-8")))
        for path in sorted((root / REQUIREMENTS_DIRECTORY).glob("*.toml"))
    }


def read_answers(*, root: Path, name: str) -> dict[str, AnswerFile]:
    """The saved answers of every warehouse for one form. A missing file holds none."""
    return {
        warehouse: _answers(path=root / ANSWERS_DIRECTORY / name / f"{warehouse}.json")
        for warehouse in WAREHOUSES
    }


def _requirements(document: dict[str, Any]) -> tuple[Requirement, ...]:
    found: list[Requirement] = []
    for entry in document["requirement"]:
        for types in entry["types"]:
            left, right = entry["operands"]
            upper: bool = entry["warehouse"] in UPPER_CASE_NAMES
            found.append(
                Requirement(
                    form=document["form"],
                    warehouse=entry["warehouse"],
                    features=tuple(entry["features"]),
                    sql=entry["sql"],
                    operands=(
                        _operand(value=left, upper=upper),
                        _operand(value=right, upper=upper),
                    ),
                    inner=_decimal(types.get("inner")),
                    columns={
                        _stored(name=name, upper=upper): DecimalType(*types[name])
                        for name in ("a", "b")
                        if name in types
                    },
                    constant_type=_decimal(entry.get("constant_type")),
                    result=_decimal(types["result"]),
                    answer_type=_decimal(types.get("answer_type", types["result"])),
                    rounding=entry["rounding"],
                    on_zero=entry["on_zero"],
                )
            )
    return tuple(found)


def _operand(*, value: Any, upper: bool) -> Operand:
    if isinstance(value, str):
        return _stored(name=value, upper=upper)
    left, right = value
    return _stored(name=left, upper=upper), _stored(name=right, upper=upper)


def _stored(*, name: str, upper: bool) -> str:
    """A column's name as the warehouse stores it when it is written without quotes."""
    return name.upper() if upper else name


def _decimal(value: Any) -> DecimalType | None:
    return None if value in (None, BY_VALUE) else DecimalType(*value)


def _answers(*, path: Path) -> AnswerFile:
    if not path.is_file():
        return AnswerFile(saved={})
    document: dict[str, Any] = json.loads(path.read_text(encoding="utf-8"))
    saved: dict[tuple[str, tuple[tuple[str, DecimalType], ...]], SavedAnswers] = {}
    for entry in document["expressions"]:
        columns: tuple[tuple[str, DecimalType], ...] = tuple(
            (name, DecimalType(*kind)) for name, kind in entry["columns"]
        )
        key: tuple[str, tuple[tuple[str, DecimalType], ...]] = (entry["sql"], columns)
        rows: list[tuple[str | None, ...]] = [
            tuple(row) for row in document["inputs"][entry["inputs"]]
        ]
        if key in saved or len(set(rows)) != len(rows):
            raise ConflictingAnswersError(f"{path}: two answers for {entry['sql']} on {columns}")
        saved[key] = SavedAnswers(
            answers=dict(zip(rows, entry["answers"], strict=True)),
            answer_type=_decimal(entry.get("answer_type")),
        )
    return AnswerFile(saved=saved)
